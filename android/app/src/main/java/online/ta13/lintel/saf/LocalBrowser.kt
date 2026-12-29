package online.ta13.lintel.saf

import android.content.Context
import online.ta13.lintel.share.ShareIntent
import java.io.File

/** One row in the in-window unified file+folder browser. */
data class BrowserEntry(
    val file: File,
    val name: String,
    val isDir: Boolean,
    val size: Long,
)

/** Local shared-storage listing and recursive collection for the unified picker. */
object LocalBrowser {
    private const val MAX_DEPTH = 60

    data class Shortcut(val label: String, val dir: File)

    fun root(): File = StorageAccess.storageRoot()

    fun shortcuts(): List<Shortcut> {
        val base = root()
        return listOf(
            Shortcut("Download", File(base, "Download")),
            Shortcut("DCIM", File(base, "DCIM")),
            Shortcut("Documents", File(base, "Documents")),
            Shortcut("Lintel", File(base, StorageAccess.FOLDER_NAME)),
        )
    }

    /** Lists non-hidden, non-symlink, non-private entries: folders first, then files. */
    fun list(context: Context, dir: File): List<BrowserEntry> {
        val children = try {
            dir.listFiles()?.toList().orEmpty()
        } catch (_: SecurityException) {
            emptyList()
        }
        return children.asSequence()
            .filter { !it.name.startsWith('.') }
            .filter { !StorageAccess.isSymlink(it) }
            .filter { !isPrivateFile(context, it) }
            .mapNotNull { entry ->
                val isDir = entry.isDirectory
                if (!isDir && !entry.isFile) return@mapNotNull null
                BrowserEntry(
                    file = entry,
                    name = entry.name,
                    isDir = isDir,
                    size = if (isDir) 0L else entry.length().coerceAtLeast(0L),
                )
            }
            .sortedWith(compareBy<BrowserEntry> { !it.isDir }.thenBy { it.name.lowercase() })
            .toList()
    }

    /**
     * Walks a mixed selection of files and folders into validated [SendFile]s.
     * Skips symlinks, internal spool dirs, and private app directories. Stops after [limit] files.
     */
    fun collect(context: Context, selected: List<File>, limit: Int): List<SendFile> =
        collectFiltered(selected, limit) { StorageAccess.isSymlink(it) || isPrivateFile(context, it) }

    internal fun collectFiltered(
        selected: List<File>,
        limit: Int,
        skip: (File) -> Boolean,
    ): List<SendFile> {
        val out = ArrayList<SendFile>()
        fun walk(dir: File, prefix: String, depth: Int) {
            if (depth > MAX_DEPTH || out.size >= limit) return
            val children = try {
                dir.listFiles()?.sortedBy { it.name.lowercase() }.orEmpty()
            } catch (_: SecurityException) {
                emptyList()
            }
            for (child in children) {
                if (out.size >= limit) break
                if (isSpoolName(child.name) || skip(child)) continue
                val cleanName = SafNames.clean(child.name)
                val rel = "$prefix/$cleanName"
                if (child.isDirectory) {
                    walk(child, rel, depth + 1)
                } else if (child.isFile) {
                    out += SendFile(rel, child.length().coerceAtLeast(0L), localFile = child)
                }
            }
        }
        for (item in selected) {
            if (out.size >= limit) break
            if (isSpoolName(item.name) || skip(item)) continue
            val clean = SafNames.clean(item.name)
            if (item.isDirectory) {
                walk(item, clean, 1)
            } else if (item.isFile) {
                out += SendFile(clean, item.length().coerceAtLeast(0L), localFile = item)
            }
        }
        return out
    }

    internal fun isSpoolName(name: String): Boolean =
        name.equals(StorageAccess.SPOOL_NAME, ignoreCase = true)

    private fun isPrivateFile(context: Context, file: File): Boolean = try {
        ShareIntent.isPrivate(context, file.absolutePath) || ShareIntent.isPrivate(context, file.canonicalPath)
    } catch (_: Exception) {
        true
    }
}
