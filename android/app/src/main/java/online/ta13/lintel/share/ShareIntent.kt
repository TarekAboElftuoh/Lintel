package online.ta13.lintel.share

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.os.Process
import android.system.Os
import android.system.OsConstants
import androidx.core.content.IntentCompat
import java.io.File
import java.io.IOException

/**
 * Share Sheet input comes from any app and is untrusted. Only `content://` URIs of
 * other apps are accepted: `file://` or our own provider would let a caller make us
 * send our own keys and journals.
 */
object ShareIntent {
    private const val MAX_ITEMS = 10_000

    fun isShare(intent: Intent): Boolean =
        intent.action == Intent.ACTION_SEND || intent.action == Intent.ACTION_SEND_MULTIPLE

    fun acceptedUris(context: Context, intent: Intent): List<Uri> {
        val uris: List<Uri?> = try {
            when (intent.action) {
                Intent.ACTION_SEND -> listOf(
                    IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java),
                )
                Intent.ACTION_SEND_MULTIPLE -> IntentCompat
                    .getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                    .orEmpty()
                else -> emptyList()
            }
        } catch (_: RuntimeException) {
            // Malformed or hostile extras.
            emptyList()
        }
        return uris.asSequence()
            .take(MAX_ITEMS)
            .filterNotNull()
            .filter { isForeignContent(context, it) }
            .toList()
    }

    private fun isForeignContent(context: Context, uri: Uri): Boolean {
        if (uri.scheme != "content") return false
        // Drop a `user@` prefix, which would otherwise disguise our own authority.
        val authority = uri.encodedAuthority?.let(Uri::decode)?.substringAfterLast('@')
        if (authority.isNullOrEmpty()) return false
        val own = context.packageName
        if (authority == own || authority.startsWith("$own.")) return false
        return context.packageManager.resolveContentProvider(authority, 0)?.packageName != own
    }

    /**
     * The only way to open a shared item: accepts regular files only, and refuses a
     * descriptor that reaches this app's private storage. Returns null if refused or
     * unreadable. The caller owns the returned descriptor.
     */
    fun open(context: Context, uri: Uri): ParcelFileDescriptor? {
        var descriptor: ParcelFileDescriptor? = null
        var accepted = false
        try {
            if (!isForeignContent(context, uri)) return null
            val opened = context.contentResolver.openFileDescriptor(uri, "r") ?: return null
            descriptor = opened
            accepted = isSendable(context, opened)
            return if (accepted) opened else null
        } catch (_: Exception) {
            // Provider failures, SecurityException, ErrnoException: all refuse.
            return null
        } finally {
            if (!accepted) descriptor?.let(::closeQuietly)
        }
    }

    /**
     * Opens a local regular file picked from shared storage, rejecting symlinks,
     * non-regular files, and any path reaching this app's private storage.
     */
    fun openLocalFile(context: Context, file: File): ParcelFileDescriptor? {
        var descriptor: ParcelFileDescriptor? = null
        var accepted = false
        try {
            val lstat = Os.lstat(file.path)
            if (OsConstants.S_ISLNK(lstat.st_mode) || !OsConstants.S_ISREG(lstat.st_mode)) return null
            if (isPrivate(context, file.absolutePath) || isPrivate(context, file.canonicalPath)) return null
            val opened = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
            descriptor = opened
            accepted = isSendable(context, opened)
            return if (accepted) opened else null
        } catch (_: Exception) {
            return null
        } finally {
            if (!accepted) descriptor?.let(::closeQuietly)
        }
    }

    private fun closeQuietly(descriptor: ParcelFileDescriptor) {
        try {
            descriptor.close()
        } catch (_: IOException) {
            // Nothing left to release.
        }
    }

    private fun isSendable(context: Context, descriptor: ParcelFileDescriptor): Boolean {
        val stat = Os.fstat(descriptor.fileDescriptor)
        // Devices such as /dev/zero, pipes, sockets and directories never end or never read.
        if (!OsConstants.S_ISREG(stat.st_mode)) return false
        // Our own files on internal storage, by whatever path they were reached.
        if (stat.st_uid == Process.myUid() && stat.st_dev in internalDevices(context)) return false
        val link = Os.readlink("/proc/self/fd/${descriptor.fd}")
        // Both forms: canonicalising does not undo bind mounts or FUSE views.
        return !isPrivate(context, link) && !isPrivate(context, File(link).canonicalPath)
    }

    private fun internalDevices(context: Context): Set<Long> =
        dataDirs(context).map { Os.stat(it.path).st_dev }.toSet()

    private fun dataDirs(context: Context): List<File> =
        listOf(context.dataDir, context.createDeviceProtectedStorageContext().dataDir)

    // The literal is one of the deny-list roots, not a location we write to.
    @Suppress("SdCardPath")
    internal fun isPrivate(context: Context, path: String): Boolean {
        val own = context.packageName
        // External entries are `Android/data/<pkg>/files`; the parent covers its siblings.
        val external = (context.getExternalFilesDirs(null) + context.externalCacheDirs)
            .mapNotNull { it?.parentFile }
        val dirs = dataDirs(context) + external + context.obbDirs.filterNotNull()
        val roots = dirs.flatMap { listOf(it.absolutePath, it.canonicalPath) } + "/data/data/$own"
        if (roots.any { path == it || path.startsWith("$it/") }) return true
        // Other views of shared storage (/data/media, /mnt/pass_through), which ignores case.
        val slashed = "$path/"
        return listOf("/Android/data/$own/", "/Android/obb/$own/")
            .any { slashed.contains(it, ignoreCase = true) }
    }
}
