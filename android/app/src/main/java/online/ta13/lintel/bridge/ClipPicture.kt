package online.ta13.lintel.bridge

import android.content.ClipData
import android.content.ClipDescription
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer

/** Pictures on their way to and from the clipboard. Off the main thread. */
internal class ClipPicture(private val context: Context) {
    private val authority = "${context.packageName}.fileprovider"

    /** Put there by us: it came from the PC and does not go back. */
    fun isOurs(uri: Uri): Boolean = uri.authority == authority

    /** A copied picture as a PNG the PC takes: as it is, or made smaller until it fits. */
    fun read(uri: Uri): ByteArray? = try {
        context.contentResolver.openInputStream(uri)?.use { it.readBytes() }?.let { if (ClipGuard.isPicture(it)) it else png(it) }
    } catch (_: IOException) {
        null
    } catch (_: RuntimeException) {
        // The grant is gone, or the provider failed.
        null
    } catch (_: OutOfMemoryError) {
        null
    }

    private fun png(raw: ByteArray): ByteArray? {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(raw, 0, raw.size, size)
        val pixels = size.outWidth.toLong() * size.outHeight
        if (size.outWidth <= 0 || pixels <= 0) return null
        var sample = 1
        while (pixels / (sample * sample) > MAX_PIXELS) sample *= 2
        // A photo is many times larger as a PNG than as the JPEG it was.
        while (sample <= MAX_SAMPLE) {
            val picture = decode(raw, sample) ?: return null
            val out = ByteArrayOutputStream(raw.size)
            try {
                picture.compress(Bitmap.CompressFormat.PNG, 100, out)
            } finally {
                picture.recycle()
            }
            out.toByteArray().takeIf(ClipGuard::isPicture)?.let { return it }
            sample *= 2
        }
        return null
    }

    /** [ImageDecoder] also turns a photo the way it was taken. */
    private fun decode(raw: ByteArray, sample: Int): Bitmap? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(raw))) { decoder, _, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                decoder.setTargetSampleSize(sample)
            }
        } else {
            BitmapFactory.decodeByteArray(raw, 0, raw.size, BitmapFactory.Options().apply { inSampleSize = sample })
        }

    /**
     * Keeps [png] in the cache, in place of the one before it, and returns what goes on
     * the clipboard. Whoever pastes it gets read access from the system.
     */
    fun store(png: ByteArray): ClipData? = try {
        val dir = File(context.cacheDir, "clip").apply { mkdirs() }
        // A new name each time: apps remember a picture by its address.
        val file = File(dir, "clip_${System.currentTimeMillis()}.png")
        file.writeBytes(png)
        dir.listFiles()?.forEach { if (it != file) it.delete() }
        val uri = FileProvider.getUriForFile(context, authority, file)
        ClipData(ClipDescription(ClipboardSync.LABEL, arrayOf("image/png")), ClipData.Item(uri))
    } catch (_: IOException) {
        null
    }

    private companion object {
        /** As on the PC: a long scrolled screenshot is about 25 million. */
        const val MAX_PIXELS = 40_000_000L
        const val MAX_SAMPLE = 16
    }
}
