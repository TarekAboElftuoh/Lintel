package online.ta13.lintel.bridge

import android.os.Environment
import android.os.FileObserver
import java.io.File
import java.io.RandomAccessFile

/** One screenshot, by the name it has or will have, and how to read it. */
internal class Shot(val name: String, val read: () -> ByteArray?)

/**
 * The folders themselves. ColorOS writes a screenshot within half a second and then keeps
 * it from the media store, as `.pending-<time>-<name>`, while its preview is on screen:
 * five more seconds. The file is whole by then, and stays the same.
 */
internal class ScreenshotFolders(private val onWritten: () -> Unit) {
    private var watchers = emptyList<FileObserver>()

    @Suppress("DEPRECATION") // The one for a `File` came with Android 10.
    fun watch() {
        stop()
        watchers = folders().map { folder ->
            object : FileObserver(folder.path, CLOSE_WRITE or MOVED_TO) {
                override fun onEvent(event: Int, path: String?) = onWritten()
            }.apply { startWatching() }
        }
    }

    fun stop() {
        watchers.forEach { it.stopWatching() }
        watchers = emptyList()
    }

    /** The newest whole picture, written after [from]; null too without access to files. */
    fun newest(from: Long): Shot? {
        val file = folders().flatMap { it.listFiles().orEmpty().toList() }
            .filter { it.lastModified() >= from && isPicture(it.name) }
            .maxByOrNull { it.lastModified() }?.takeIf(::isWhole) ?: return null
        val name = finalName(file.name)
        // The preview may have closed meanwhile.
        return Shot(name) { listOf(file, File(file.parentFile, name)).firstOrNull { it.isFile }?.readBytes() }
    }

    companion object {
        private val PENDING = Regex("""^\.pending-\d+-""")

        fun finalName(name: String): String = name.replaceFirst(PENDING, "")

        fun isPicture(name: String): Boolean =
            finalName(name).let { !it.startsWith(".") && it.substringAfterLast('.').lowercase() in setOf("png", "jpg", "jpeg") }

        /** Ends as a PNG or a JPEG does: a half-written one does not. */
        fun isWhole(file: File): Boolean = try {
            RandomAccessFile(file, "r").use { from ->
                val end = ByteArray(8)
                if (from.length() < end.size) return false
                from.seek(from.length() - end.size)
                from.readFully(end)
                val jpeg = end[6] == 0xFF.toByte() && end[7] == 0xD9.toByte()
                jpeg || end.copyOf(4).decodeToString() == "IEND"
            }
        } catch (_: java.io.IOException) {
            false
        }

        private fun folders(): List<File> = listOf(Environment.DIRECTORY_PICTURES, Environment.DIRECTORY_DCIM)
            .map { File(Environment.getExternalStoragePublicDirectory(it), "Screenshots") }.filter { it.isDirectory }
    }
}
