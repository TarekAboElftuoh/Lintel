package online.ta13.lintel.bridge

import android.content.ContentUris
import android.database.ContentObserver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build
import android.os.SystemClock
import android.provider.MediaStore
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.util.concurrent.Executors

/**
 * A screenshot taken here goes to the paired PC's clipboard, ready for Ctrl+V. Only with
 * the user's consent, only pictures newer than it, and from the screenshots alone. Nothing
 * is kept: the latest one waits as its address, for a link that comes soon.
 */
internal class ScreenshotSync(private val engine: EngineController) {
    private val resolver = engine.context.contentResolver
    private val worker by lazy { Executors.newSingleThreadExecutor { Thread(it, "lintel-shots") } }
    private val look = Runnable { search() }
    private val observer = object : ContentObserver(engine.main) {
        // Several calls per picture: while it is made, written and finished.
        override fun onChange(selfChange: Boolean) {
            engine.main.removeCallbacks(look)
            engine.main.postDelayed(look, SETTLE_MS)
        }
    }

    /** Hears of a picture seconds before the media store does; needs access to files. */
    private val folders = ScreenshotFolders { engine.main.post { observer.onChange(false) } }

    /** When the user said yes, or null while it is off. Main thread, as all below but [newest]. */
    private var since: Long? = null
    /** Both ways lead to the same picture: its name tells. */
    private var last: String? = null
    private var waiting: Shot? = null
    private var waitsFrom = 0L

    fun setEnabled(at: Long?) {
        if ((at != null) != (since != null)) {
            if (at != null) {
                resolver.registerContentObserver(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true, observer)
                folders.watch()
            } else {
                resolver.unregisterContentObserver(observer)
                folders.stop()
            }
        }
        since = at
        if (at == null) waiting = null
    }

    private fun search() {
        val from = since ?: return
        worker.execute {
            val oldest = maxOf(from, System.currentTimeMillis() - RECENT_MS)
            val found = folders.newest(oldest) ?: newest(oldest) ?: return@execute
            engine.main.post {
                if (since == null || found.name == last) return@post
                last = found.name
                waiting = found
                waitsFrom = SystemClock.elapsedRealtime()
                offer()
            }
        }
    }

    /** Sends what waits, once a device is connected. */
    fun offer() {
        val shot = waiting ?: return
        if (SystemClock.elapsedRealtime() - waitsFrom > RECENT_MS) {
            waiting = null
            return
        }
        // Bluetooth alone would be busy with it for half a minute.
        if (engine.paired?.clipboard != true || !engine.links.hasIpLink()) return
        waiting = null
        worker.execute {
            val png = png(shot) ?: return@execute
            engine.main.post {
                // `command` wipes its own copy. The consent may have ended meanwhile.
                if (since != null) engine.paired?.takeIf { it.clipboard }?.command(JniCodec.clip(PNG, png))
                png.fill(0)
            }
        }
    }

    /** The last finished screenshot that the media store lists, made after [from]. */
    private fun newest(from: Long): Shot? = try {
        val images = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val place = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) MediaStore.MediaColumns.RELATIVE_PATH else DATA
        val done = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) " AND ${MediaStore.MediaColumns.IS_PENDING} = 0" else ""
        val columns = arrayOf(MediaStore.MediaColumns._ID, place, MediaStore.MediaColumns.DISPLAY_NAME)
        val order = "${MediaStore.MediaColumns._ID} DESC"
        resolver.query(images, columns, "${MediaStore.MediaColumns.DATE_ADDED} >= ?$done", arrayOf("${from / 1000}"), order)?.use { rows ->
            var found: Shot? = null
            while (found == null && rows.moveToNext()) {
                if (!isScreenshot(rows.getString(1))) continue
                val uri = ContentUris.withAppendedId(images, rows.getLong(0))
                found = Shot(rows.getString(2)) { resolver.openInputStream(uri)?.use { it.readBytes() } }
            }
            found
        }
    } catch (_: RuntimeException) {
        // No access to pictures, or the media store is busy with itself.
        null
    }

    /** As it is if it is a PNG already; else made into one without loss. */
    private fun png(shot: Shot): ByteArray? = try {
        val bytes = shot.read() ?: return null
        when {
            bytes.size <= MAX_BYTES && isPng(bytes) -> bytes
            else -> BitmapFactory.Options().run {
                inJustDecodeBounds = true
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, this)
                if (outWidth.toLong() * outHeight !in 1..MAX_PIXELS) return null
                val picture = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
                val out = ByteArrayOutputStream(bytes.size * 4)
                picture.compress(Bitmap.CompressFormat.PNG, 100, out)
                picture.recycle()
                out.toByteArray().takeIf { it.size <= MAX_BYTES }
            }
        }
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    } catch (_: OutOfMemoryError) {
        null
    }

    companion object {
        private const val PNG = 2
        /** `MAX_PICTURE` of the core. */
        private const val MAX_BYTES = 16 shl 20
        /** As on the PC: a long scrolled screenshot is about 25 million. */
        private const val MAX_PIXELS = 40_000_000L
        private const val SETTLE_MS = 250L
        private const val RECENT_MS = 2 * 60_000L
        @Suppress("DEPRECATION")
        private const val DATA = MediaStore.MediaColumns.DATA
        private val MAGIC = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)

        fun isPng(bytes: ByteArray): Boolean = bytes.size > MAGIC.size && MAGIC.indices.all { bytes[it] == MAGIC[it] }

        /** Every maker keeps them in a folder of that name, in one place or another. */
        fun isScreenshot(path: String?): Boolean =
            path != null && path.substringBeforeLast('/').split('/').any { it.replace(" ", "").contains("screenshot", ignoreCase = true) }
    }
}
