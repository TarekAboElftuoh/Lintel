package online.ta13.lintel.qr

import java.net.InetAddress
import java.nio.ByteBuffer

/**
 * Decodes a QR image in **Byte Mode**: the result must be the raw byte segments
 * (ZXing `ResultMetadataType.BYTE_SEGMENTS`, concatenated), never `Result.text`
 * or `rawBytes`. Defaults to [ZxingQrDecoder] (pure-offline `com.google.zxing:core`).
 */
fun interface QrDecoder {
    fun decode(argb: IntArray, width: Int, height: Int): ByteArray?
}

object QrDecoders {
    var current: QrDecoder? = ZxingQrDecoder
}

/** Protocol §3 QR payload. Holds a one-time PSK: call [wipe] when done. */
class QrPayload private constructor(
    val pcStatic: ByteArray,
    val psk: ByteArray,
    val addresses: List<Pair<InetAddress, Int>>,
    /** Name and passphrase of a network that this phone should open; the PC joins it. */
    val network: Pair<String, String>?,
) {
    fun wipe() {
        psk.fill(0)
        pcStatic.fill(0)
    }

    companion object {
        /** Strict: null for anything outside §3. */
        fun parse(bytes: ByteArray): QrPayload? = try {
            read(ByteBuffer.wrap(bytes))
        } catch (_: RuntimeException) {
            null
        }

        private fun read(b: ByteBuffer): QrPayload? {
            if (b.get().toInt() != 1) return null
            val pcStatic = ByteArray(32).also { b.get(it) }
            val psk = ByteArray(32).also { b.get(it) }
            var ok = false
            try {
                if (pcStatic.all { it == 0.toByte() } || psk.all { it == 0.toByte() }) return null
                if ((b.get().toInt() and 0xff) > 1) return null
                val count = b.get().toInt() and 0xff
                if (count !in 1..16) return null
                val addresses = ArrayList<Pair<InetAddress, Int>>(count)
                repeat(count) {
                    val size = when (b.get().toInt()) {
                        4 -> 4
                        6 -> 16
                        else -> return null
                    }
                    val address = InetAddress.getByAddress(ByteArray(size).also { b.get(it) })
                    val port = b.short.toInt() and 0xffff
                    if (port == 0 || !isLocal(address)) return null
                    addresses += address to port
                }
                val ssid = b.get().toInt() and 0xff
                if (ssid > 32) return null
                val name = String(ByteArray(ssid).also { b.get(it) }, Charsets.UTF_8)
                val pass = b.get().toInt() and 0xff
                if (pass != 0 && pass !in 16..63) return null
                val secret = ByteArray(pass).also { b.get(it) }
                if (secret.any { it.toInt() !in 0x20..0x7e }) return null
                if ((ssid == 0) != (pass == 0) || b.hasRemaining()) return null
                ok = true
                val network = (name to String(secret, Charsets.US_ASCII)).takeIf { ssid > 0 }
                secret.fill(0)
                return QrPayload(pcStatic, psk, addresses, network)
            } finally {
                if (!ok) {
                    psk.fill(0)
                    pcStatic.fill(0)
                }
            }
        }

        /** §10: RFC1918, 169.254/16, fe80::/10 or ULA; never loopback, multicast or Tailscale. */
        fun isLocal(a: InetAddress): Boolean {
            if (a.isLoopbackAddress || a.isAnyLocalAddress || a.isMulticastAddress) return false
            val o = a.address
            val first = o[0].toInt() and 0xff
            if (o.size == 4) {
                val second = o[1].toInt() and 0xff
                val last = o[3].toInt() and 0xff
                if (last == 0xff) return false
                return first == 10 || (first == 172 && second in 16..31) ||
                    (first == 192 && second == 168) || (first == 169 && second == 254)
            }
            val tailscale = o.copyOf(6).contentEquals(
                byteArrayOf(0xfd.toByte(), 0x7a, 0x11, 0x5c, 0xa1.toByte(), 0xe0.toByte()),
            )
            return a.isLinkLocalAddress || (first and 0xfe == 0xfc && !tailscale)
        }
    }
}
