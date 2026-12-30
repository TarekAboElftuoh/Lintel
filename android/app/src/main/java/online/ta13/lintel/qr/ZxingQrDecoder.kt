package online.ta13.lintel.qr

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import androidx.core.content.FileProvider
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.InvertedLuminanceSource
import com.google.zxing.LuminanceSource
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.Result
import com.google.zxing.ResultMetadataType
import com.google.zxing.common.GlobalHistogramBinarizer
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/**
 * Pure-offline ZXing QR decoder (Apache-2.0) that extracts **raw Byte-Mode segments**
 * (`ResultMetadataType.BYTE_SEGMENTS`), never `Result.text` or `rawBytes`.
 */
object ZxingQrDecoder : QrDecoder {
    private const val MAX_PAYLOAD_BYTES = 4096
    private const val MAX_IMAGE_DIM = 2048
    private const val SMALLEST_CUT = 400

    private val hints: Map<DecodeHintType, Any> = mapOf(
        DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
        DecodeHintType.CHARACTER_SET to "ISO-8859-1",
        DecodeHintType.TRY_HARDER to true,
    )

    override fun decode(argb: IntArray, width: Int, height: Int): ByteArray? {
        if (width <= 0 || height <= 0 || argb.size.toLong() < width.toLong() * height.toLong()) {
            return null
        }
        val source = RGBLuminanceSource(width, height, argb)
        val result = looks(source).firstNotNullOfOrNull(::tryDecode) ?: tryDecode(InvertedLuminanceSource(source)) ?: return null
        return extractAndWipe(result)
    }

    /**
     * A photo as it is, its middle, and at half size. From afar the code is small among much
     * else; from near, noise and the grid of the screen show, which half the size evens out.
     */
    private fun looks(whole: LuminanceSource): Sequence<LuminanceSource> = sequence {
        yield(whole)
        if (minOf(whole.width, whole.height) < SMALLEST_CUT) return@sequence
        yield(whole.crop(whole.width / 4, whole.height / 4, whole.width / 2, whole.height / 2))
        yield(HalfSource(whole))
    }

    /** Each pixel is the mean of four. */
    private class HalfSource(from: LuminanceSource) : LuminanceSource(from.width / 2, from.height / 2) {
        private val light = from.matrix.let { full ->
            ByteArray(width * height) { i ->
                val at = (i / width * from.width + i % width) * 2
                fun lit(j: Int) = full[j].toInt() and 0xff
                ((lit(at) + lit(at + 1) + lit(at + from.width) + lit(at + from.width + 1)) / 4).toByte()
            }
        }

        override fun getMatrix(): ByteArray = light
        override fun getRow(y: Int, row: ByteArray?): ByteArray =
            (row?.takeIf { it.size >= width } ?: ByteArray(width)).also { light.copyInto(it, 0, y * width, (y + 1) * width) }
    }

    /** Decodes a picked or captured QR image off-main and deletes [tempFile] on [Dispatchers.IO]. */
    suspend fun decodeUri(
        context: Context,
        uri: Uri,
        decoder: QrDecoder = QrDecoders.current ?: this,
        tempFile: File? = null,
    ): ByteArray? = withContext(Dispatchers.Default) {
        try {
            val bitmap = loadArgbBitmap(context, uri) ?: return@withContext null
            var pixels: IntArray? = null
            try {
                val w = bitmap.width
                val h = bitmap.height
                if (!isValidBitmapSize(w, h)) return@withContext null
                val buf = IntArray(w * h)
                pixels = buf
                bitmap.getPixels(buf, 0, w, 0, 0, w, h)
                decoder.decode(buf, w, h)
            } finally {
                pixels?.fill(0)
                bitmap.recycle()
            }
        } finally {
            tempFile?.let { file -> withContext(NonCancellable + Dispatchers.IO) { file.delete() } }
        }
    }

    /** Returns whether [width]×[height] fits within `MAX_IMAGE_DIM²` without `Int` overflow. */
    internal fun isValidBitmapSize(width: Int, height: Int): Boolean =
        width > 0 && height > 0 &&
            width.toLong() * height.toLong() <= MAX_IMAGE_DIM.toLong() * MAX_IMAGE_DIM.toLong()

    /** Deletes stale capture files in `cache/qr/`, preserving [keepPath] if non-null. Call on IO. */
    fun sweepCaptureCache(cacheDir: File, keepPath: String? = null) {
        val dir = File(cacheDir, "qr")
        dir.listFiles()?.forEach { file ->
            if (keepPath == null || file.absolutePath != keepPath) file.delete()
        }
    }

    /** Rebuilds the [FileProvider] URI for a capture file path saved across recreation. */
    fun captureUriFor(context: Context, file: File): Uri? = try {
        FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    } catch (_: IllegalArgumentException) {
        null
    }

    /** Sweeps stale captures, then creates a private cache file and [FileProvider] URI. Call on IO. */
    fun createCaptureTarget(context: Context): Pair<File, Uri>? = try {
        sweepCaptureCache(context.cacheDir)
        val dir = File(context.cacheDir, "qr").apply { mkdirs() }
        val file = File.createTempFile("capture_", ".jpg", dir)
        val uri = captureUriFor(context, file) ?: run {
            file.delete()
            return null
        }
        file to uri
    } catch (_: IOException) {
        null
    }

    private fun tryDecode(source: LuminanceSource): Result? {
        val reader = QRCodeReader()
        val binarizers = arrayOf(HybridBinarizer(source), GlobalHistogramBinarizer(source))
        for (binarizer in binarizers) {
            try {
                return reader.decode(BinaryBitmap(binarizer), hints)
            } catch (_: ReaderException) {
                reader.reset()
            }
        }
        return null
    }

    private fun extractAndWipe(result: Result): ByteArray? {
        // A link is text throughout, and only a part of it is written as bytes.
        result.text?.takeIf(PairingLink::isOne)?.let { return it.toByteArray(Charsets.US_ASCII) }
        val segments = result.resultMetadata?.get(ResultMetadataType.BYTE_SEGMENTS) as? List<*>
        var out: ByteArray? = null
        var ok = false
        try {
            if (segments.isNullOrEmpty()) return null
            var total = 0
            for (seg in segments) {
                if (seg !is ByteArray) return null
                total += seg.size
                if (total > MAX_PAYLOAD_BYTES) return null
            }
            if (total <= 0) return null
            val combined = ByteArray(total)
            out = combined
            var offset = 0
            for (seg in segments) {
                val bytes = seg as ByteArray
                bytes.copyInto(combined, offset)
                offset += bytes.size
            }
            ok = true
            return combined
        } finally {
            result.rawBytes?.fill(0)
            segments?.forEach { (it as? ByteArray)?.fill(0) }
            if (!ok) out?.fill(0)
        }
    }

    private fun loadArgbBitmap(context: Context, uri: Uri): Bitmap? = try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val decoded = ImageDecoder.decodeBitmap(
                ImageDecoder.createSource(context.contentResolver, uri),
            ) { decoder, info, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val largest = maxOf(info.size.width, info.size.height)
                if (largest > MAX_IMAGE_DIM) decoder.setTargetSampleSize((largest + MAX_IMAGE_DIM - 1) / MAX_IMAGE_DIM)
            }
            if (decoded.config == Bitmap.Config.ARGB_8888) {
                decoded
            } else {
                decoded.copy(Bitmap.Config.ARGB_8888, false).also { decoded.recycle() }
            }
        } else {
            loadLegacyBitmap(context, uri)
        }
    } catch (_: IOException) {
        null
    } catch (_: RuntimeException) {
        null
    }

    private fun loadLegacyBitmap(context: Context, uri: Uri): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(uri)?.use {
            BitmapFactory.decodeStream(it, null, bounds)
        } ?: return null
        val largest = maxOf(bounds.outWidth, bounds.outHeight)
        if (largest <= 0) return null
        var sample = 1
        while (largest / sample > MAX_IMAGE_DIM) sample *= 2
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return context.contentResolver.openInputStream(uri)?.use {
            BitmapFactory.decodeStream(it, null, opts)
        }
    }
}
