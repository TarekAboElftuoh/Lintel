package online.ta13.lintel.qr

import android.app.Activity
import android.content.Context
import android.content.Intent
import java.nio.BufferUnderflowException
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Google Code Scanner: a live camera view inside Play Services, which needs no camera
 * permission here. Asked by the same intent as Google's `play-services-code-scanner`
 * library sends, without the library: it would add an uploader of usage data, and Lintel
 * sends nothing anywhere. Whatever is not as expected leads to the camera instead.
 */
object GoogleScanner {
    sealed interface Result {
        class Code(val bytes: ByteArray) : Result
        /** The user went back: no other scanner opens by itself. */
        data object Cancelled : Result
        data object Unavailable : Result
    }

    /** Null where the scanner is not installed, or not yet downloaded by Play Services. */
    fun intent(context: Context): Intent? {
        val intent = Intent("com.google.android.gms.mlkit.ACTION_SCAN_BARCODE")
            .setPackage("com.google.android.gms")
            .putExtra("extra_calling_app_name", context.applicationInfo.loadLabel(context.packageManager).toString())
            .putExtra("extra_supported_formats", FORMAT_QR)
            .putExtra("extra_allow_manual_input", false)
            .putExtra("extra_enable_auto_zoom", true)
        return intent.takeIf { it.resolveActivity(context.packageManager) != null }
    }

    fun read(resultCode: Int, data: Intent?): Result {
        if (resultCode != Activity.RESULT_OK) {
            val why = data?.getIntExtra("extra_error_code", CANCELLED) ?: CANCELLED
            return if (why == CANCELLED) Result.Cancelled else Result.Unavailable
        }
        return data?.getByteArrayExtra("extra_barcode_result")?.let(::rawBytes)?.let(Result::Code) ?: Result.Unavailable
    }

    /**
     * Field 4 of the result: what the code holds, byte for byte. A `SafeParcel` is a list
     * of `id u16 | size u16` (or `0xFFFF` and a `u32`) and as many bytes, little endian.
     */
    fun rawBytes(parcel: ByteArray): ByteArray? = try {
        val all = ByteBuffer.wrap(parcel).order(ByteOrder.LITTLE_ENDIAN)
        val (whole, length) = field(all)
        var found: ByteArray? = null
        if (whole == OBJECT && length <= all.remaining()) {
            val end = all.position() + length
            while (found == null && all.position() < end) {
                val (id, size) = field(all)
                val next = all.position() + size
                if (size < 0 || next > end) break
                if (id == RAW_BYTES) {
                    val count = all.getInt()
                    if (count in 1..size - 4) found = ByteArray(count).also(all::get) else break
                }
                all.position(next)
            }
        }
        found
    } catch (_: BufferUnderflowException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    }

    private fun field(from: ByteBuffer): Pair<Int, Int> {
        val head = from.getInt()
        val size = head ushr 16
        return (head and 0xFFFF) to if (size == 0xFFFF) from.getInt() else size
    }

    private const val FORMAT_QR = 256
    private const val CANCELLED = 201
    private const val OBJECT = 20293
    private const val RAW_BYTES = 4
}
