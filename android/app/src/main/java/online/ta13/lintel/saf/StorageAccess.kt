package online.ta13.lintel.saf

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.system.Os
import android.system.OsConstants
import androidx.core.content.ContextCompat
import online.ta13.lintel.share.ShareIntent
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

/** All Files Access (API 30+) and legacy storage (API 24-29) helpers for the dedicated `Lintel/` folder. */
object StorageAccess {
    const val FOLDER_NAME = "Lintel"
    /** Files still arriving; never browsed or sent. */
    const val SPOOL_NAME = ".incoming"
    private const val PREFS = "lintel_storage"
    private const val KEY_PROMPTED = "all_files_prompted"

    val LEGACY_PERMISSIONS = arrayOf(
        Manifest.permission.READ_EXTERNAL_STORAGE,
        Manifest.permission.WRITE_EXTERNAL_STORAGE,
    )

    fun hasAllFilesAccess(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            LEGACY_PERMISSIONS.all {
                ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED
            }
        }

    fun wasPrompted(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_PROMPTED, false)

    fun markPrompted(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_PROMPTED, true)
            .apply()
    }

    /** Direct intent to this package's All Files Access toggle (API 30+). */
    fun appAllFilesIntent(context: Context): Intent =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION).apply {
                data = Uri.parse("package:${context.packageName}")
            }
        } else {
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                data = Uri.parse("package:${context.packageName}")
            }
        }

    /** Fallback when a device vendor omits the per-app All Files Access screen. */
    fun fallbackAllFilesIntent(): Intent =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
        } else {
            Intent(Settings.ACTION_SETTINGS)
        }

    fun storageRoot(): File = Environment.getExternalStorageDirectory()

    fun lintelDir(): File = File(storageRoot(), FOLDER_NAME)

    /** Creates and validates `/storage/emulated/0/Lintel`, rejecting symlinks and private app dirs. */
    fun ensureLintelDir(context: Context): File? {
        if (!hasAllFilesAccess(context)) return null
        val dir = lintelDir()
        return try {
            if (!dir.exists() && !dir.mkdirs() && !dir.isDirectory) return null
            if (isSymlink(dir)) return null
            val canon = dir.canonicalFile
            if (!canon.isDirectory || !canon.canWrite()) return null
            if (ShareIntent.isPrivate(context, dir.absolutePath) || ShareIntent.isPrivate(context, canon.path)) {
                return null
            }
            canon
        } catch (_: Exception) {
            null
        }
    }

    /**
     * Where received files wait until saved: inside `Lintel/` when we may write
     * there, so that saving is a rename and not a second copy.
     */
    fun inboxDir(context: Context): File {
        val beside = ensureLintelDir(context)?.let { File(it, SPOOL_NAME) }
            ?.takeIf { (it.mkdir() || it.isDirectory) && !isSymlink(it) }
        return beside ?: File(context.filesDir, "inbox").apply { mkdirs() }
    }

    private val oldSpoolsDropped = AtomicBoolean(false)
    private val SPOOL_DIR_RE = Regex("""^\.spool-[0-9a-fA-F]{16}-[0-9a-fA-F]{16}$""")

    /**
     * Removes leftover `.spool-<16hex>-<16hex>` dirs in app-private `inbox/` off the UI thread,
     * never following symlinks.
     */
    fun dropOldSpools(context: Context) {
        if (!oldSpoolsDropped.compareAndSet(false, true)) return
        File(context.filesDir, "inbox").listFiles()?.forEach { entry ->
            if (SPOOL_DIR_RE.matches(entry.name) && !isSymlink(entry) && entry.isDirectory) {
                deleteNoFollow(entry)
            }
        }
    }

    private fun deleteNoFollow(file: File) {
        if (isSymlink(file)) return
        if (file.isDirectory) {
            file.listFiles()?.forEach(::deleteNoFollow)
        }
        runCatching { file.delete() }
    }

    fun isSymlink(file: File): Boolean = try {
        val st = Os.lstat(file.path)
        OsConstants.S_ISLNK(st.st_mode)
    } catch (_: Exception) {
        false
    }
}
