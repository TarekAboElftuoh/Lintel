package online.ta13.lintel.qr

import android.content.Context
import android.content.Intent

/**
 * The scanner behind "QR code scanner" in Quick Settings: Google's newest, and the fastest
 * on the phone. It gives nothing back to who opened it, but it opens links, and the PC's
 * code is one: that is how the code comes to Lintel.
 */
object SystemScanner {
    fun intent(context: Context): Intent? =
        Intent("com.google.android.gms.mlkit_barcode_ui.SCAN_QR_CODE").setPackage("com.google.android.gms")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .takeIf { it.resolveActivity(context.packageManager) != null }
}
