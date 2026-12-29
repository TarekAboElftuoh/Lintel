package online.ta13.lintel.update

import android.app.PendingIntent
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.IntentCompat
import androidx.core.content.pm.PackageInfoCompat
import java.io.File
import java.io.IOException

/** Hands a verified APK to the system, which always asks the user and checks it again. */
internal object Installer {
    /** Before Android 8 one system setting covers all apps, and the installer asks for it. */
    fun allowed(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || context.packageManager.canRequestPackageInstalls()

    fun askPermission(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val own = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
        try {
            context.startActivity(own.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: ActivityNotFoundException) {
            // Some vendors have only the list of all apps.
            runCatching { context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        }
    }

    fun installedBuild(context: Context): Long =
        PackageInfoCompat.getLongVersionCode(context.packageManager.getPackageInfo(context.packageName, 0))

    /** The system would refuse these too, but only after the user agreed, and without a reason. */
    private fun inspect(context: Context, apk: File, release: Release) {
        val packages = context.packageManager
        val found = packages.getPackageArchiveInfo(apk.path, signerFlag) ?: throw UpdateException(Fault.Damaged)
        if (found.packageName != context.packageName || PackageInfoCompat.getLongVersionCode(found) != release.build) {
            throw UpdateException(Fault.WrongTarget)
        }
        val theirs = signers(found)
        // Not every version can read them from a file: then the system alone decides.
        if (theirs.isNotEmpty() && theirs != signers(packages.getPackageInfo(context.packageName, signerFlag))) {
            throw UpdateException(Fault.OtherSigner)
        }
    }

    @Suppress("DEPRECATION")
    private val signerFlag =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES

    @Suppress("DEPRECATION")
    private fun signers(info: PackageInfo): Set<String> {
        val all = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) info.signingInfo?.apkContentsSigners else info.signatures
        return all.orEmpty().filterNotNull().map { it.toCharsString() }.toSet()
    }

    /**
     * The bytes are hashed once more on their way into the session, so what the system gets is
     * what was signed. @throws UpdateException if anything is not as signed.
     */
    fun install(context: Context, apk: File, release: Release) {
        inspect(context, apk, release)
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(release.size)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) setInstallReason(PackageManager.INSTALL_REASON_USER)
        }
        try {
            val id = installer.createSession(params)
            try {
                installer.openSession(id).use { session ->
                    session.openWrite("lintel.apk", 0, release.size).use { out ->
                        apk.inputStream().use { UpdateVerifier.copy(release, it, out) }
                        session.fsync(out)
                    }
                    session.commit(report(context, id).intentSender)
                }
            } catch (failed: Exception) {
                runCatching { installer.abandonSession(id) }
                throw failed
            }
        } catch (_: IOException) {
            throw UpdateException(Fault.Disk)
        } catch (_: SecurityException) {
            throw UpdateException(Fault.Refused)
        } catch (_: IllegalStateException) {
            throw UpdateException(Fault.Refused)
        }
    }

    /** Mutable, because the system adds the result; explicit, so only our receiver gets it. */
    private fun report(context: Context, session: Int): PendingIntent {
        val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val intent = Intent(context, InstallReceiver::class.java)
        return PendingIntent.getBroadcast(context, session, intent, PendingIntent.FLAG_UPDATE_CURRENT or mutable)
    }
}

/** What the system installer says. Not exported: only the sender made above reaches it. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val updater = Updater.get(context)
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val ask = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
                val shown = ask != null &&
                    runCatching { context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess
                if (!shown) updater.fail(Fault.Refused)
            }
            PackageInstaller.STATUS_SUCCESS -> Unit
            // The user said no: the file stays ready.
            PackageInstaller.STATUS_FAILURE_ABORTED -> Unit
            PackageInstaller.STATUS_FAILURE_CONFLICT -> updater.fail(Fault.OtherSigner)
            PackageInstaller.STATUS_FAILURE_STORAGE -> updater.fail(Fault.Disk)
            else -> updater.fail(Fault.Refused)
        }
    }
}
