package online.ta13.lintel.saf

import android.content.Context
import android.media.MediaScannerConnection
import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import online.ta13.lintel.bridge.isValidRelPath
import online.ta13.lintel.share.ShareIntent
import online.ta13.lintel.ui.ConflictPolicy
import java.io.File
import java.util.UUID

/** Common target handle for both direct `Lintel/` writes and SAF fallback writes. */
interface ReceiveTarget {
    /** A new path the received bytes may be renamed to, instead of copied. */
    val movePath: String? get() = null
}

/** Common writer interface used by `Incoming` for received files. */
interface ReceiveWriter {
    fun create(path: String): ReceiveTarget?
    fun open(target: ReceiveTarget): ParcelFileDescriptor?
    fun finish(target: ReceiveTarget, ok: Boolean)
}

internal class LocalTarget(
    val tempFile: File,
    val finalFile: File,
    val replaceExisting: Boolean,
) : ReceiveTarget {
    override val movePath: String get() = tempFile.absolutePath
}

/**
 * Writes received files directly into `/storage/emulated/0/Lintel` (preserving relative
 * subpaths, rejecting symlinks/traversal/private dirs, and scanning completed files).
 */
class LintelFileWriter(
    private val context: Context,
    private val root: File,
    private val policy: ConflictPolicy,
) : ReceiveWriter {
    private val rootCanon: File = root.canonicalFile
    private val rootPrefix: String = rootCanon.path.trimEnd(File.separatorChar) + File.separator

    init {
        require(rootCanon.isDirectory && !StorageAccess.isSymlink(root)) { "invalid root" }
        require(!ShareIntent.isPrivate(context, rootCanon.path)) { "private root" }
    }

    override fun create(path: String): ReceiveTarget? {
        val parts = validateReceiveParts(path)

        var parent = rootCanon
        for (dirName in parts.dropLast(1)) {
            val next = File(parent, dirName)
            if (next.exists()) {
                require(!StorageAccess.isSymlink(next) && next.isDirectory) { "symlink or non-dir" }
            } else {
                require(next.mkdir() || next.isDirectory) { "mkdir failed" }
            }
            val canon = next.canonicalFile
            require(isInsideRoot(canon)) { "traversal" }
            parent = canon
        }

        val rawName = parts.last()
        val desired = File(parent, rawName)
        if (desired.exists()) {
            require(!StorageAccess.isSymlink(desired) && !desired.isDirectory) { "symlink or dir" }
            if (policy == ConflictPolicy.Skip) return null
        }

        val finalFile = when {
            !desired.exists() -> desired
            policy == ConflictPolicy.Replace -> desired
            else -> uniqueSibling(parent, rawName)
        }
        require(isInsideRoot(finalFile.canonicalFile)) { "traversal" }
        require(!StorageAccess.isSymlink(finalFile)) { "symlink target" }

        val tempName = ".lintel-${UUID.randomUUID().toString().take(12)}.part"
        val tempFile = File(parent, tempName)
        require(isInsideRoot(tempFile.canonicalFile)) { "traversal" }
        return LocalTarget(
            tempFile = tempFile,
            finalFile = finalFile,
            replaceExisting = policy == ConflictPolicy.Replace && desired.exists(),
        )
    }

    override fun open(target: ReceiveTarget): ParcelFileDescriptor? {
        val local = target as? LocalTarget ?: return null
        if (StorageAccess.isSymlink(local.tempFile)) return null
        val flags = ParcelFileDescriptor.MODE_CREATE or
            ParcelFileDescriptor.MODE_WRITE_ONLY or
            ParcelFileDescriptor.MODE_TRUNCATE
        val pfd = ParcelFileDescriptor.open(local.tempFile, flags)
        val ok = try {
            val st = Os.fstat(pfd.fileDescriptor)
            OsConstants.S_ISREG(st.st_mode) && isInsideRoot(local.tempFile.canonicalFile)
        } catch (_: Exception) {
            false
        }
        if (!ok) {
            runCatching { pfd.close() }
            runCatching { local.tempFile.delete() }
            return null
        }
        return pfd
    }

    override fun finish(target: ReceiveTarget, ok: Boolean) {
        val local = target as? LocalTarget ?: return
        try {
            if (!ok) {
                local.tempFile.delete()
                return
            }
            if (local.replaceExisting && local.finalFile.exists()) {
                local.finalFile.delete()
            }
            val destination = if (local.tempFile.renameTo(local.finalFile)) {
                local.finalFile
            } else {
                // Fallback if rename fails on an unusual filesystem.
                local.tempFile
            }
            MediaScannerConnection.scanFile(context, arrayOf(destination.absolutePath), null, null)
        } catch (_: Exception) {
            if (!ok) runCatching { local.tempFile.delete() }
        }
    }

    private fun uniqueSibling(parent: File, name: String): File {
        val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
        val base = name.substring(0, dot)
        val ext = name.substring(dot)
        var n = 2
        while (true) {
            val candidate = File(parent, "$base (${n++})$ext")
            if (!candidate.exists()) return candidate
        }
    }

    private fun isInsideRoot(canon: File): Boolean =
        canon.path.startsWith(rootPrefix) && !ShareIntent.isPrivate(context, canon.path)
}

internal fun validateReceiveParts(path: String): List<String> {
    require(isValidRelPath(path)) { "bad path" }
    val parts = path.split('/').map(SafNames::clean)
    require(parts.none { it.isEmpty() || it == "." || it == ".." }) { "bad path" }
    require(!parts.first().equals(StorageAccess.SPOOL_NAME, ignoreCase = true)) { "reserved path" }
    return parts
}
