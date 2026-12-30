package online.ta13.lintel.qr

import java.net.InetAddress

/**
 * The PC's code for browsers, scanned with Lintel: also a way in, so it opens in the
 * browser instead of being refused. Only an address on the local network, never a name.
 */
fun portalLink(bytes: ByteArray): String? {
    if (bytes.size > 200) return null
    val text = bytes.toString(Charsets.US_ASCII)
    val host = Regex("""https://(\d{1,3}(?:\.\d{1,3}){3}):\d{1,5}/(?:#[0-9A-Za-z]{1,64})?""").matchEntire(text)?.groupValues?.get(1)
    val address = host?.split('.')?.map(String::toInt)?.takeIf { parts -> parts.all { it <= 255 } } ?: return null
    return text.takeIf { QrPayload.isLocal(InetAddress.getByAddress(ByteArray(4) { address[it].toByte() })) }
}
