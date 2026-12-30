package online.ta13.lintel.qr

/** The PC's code as text: `lintel://` and the payload in base32, as in `qr/text.rs`. */
object PairingLink {
    const val SCHEME = "lintel://"
    private const val ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
    /** Far more than any code holds. */
    private const val MOST = 1_000

    fun isOne(text: CharSequence): Boolean = text.length in SCHEME.length + 1..MOST && text.startsWith(SCHEME, ignoreCase = true)

    /** The payload for [QrPayload], or null. Browsers may add a slash and change the case. */
    fun payload(text: CharSequence): ByteArray? {
        if (!isOne(text)) return null
        val code = text.substring(SCHEME.length).trimEnd('/')
        val out = ByteArray(code.length * 5 / 8)
        var held = 0
        var bits = 0
        var at = 0
        for (letter in code) {
            val value = ALPHABET.indexOf(letter.uppercaseChar())
            if (value < 0) return null.also { out.fill(0) }
            held = (held shl 5 or value) and 0xFFF
            bits += 5
            if (bits >= 8) {
                bits -= 8
                out[at++] = (held shr bits).toByte()
            }
        }
        // What is left over is filled with zeros, and shorter than a letter.
        return out.takeIf { at == out.size && bits < 5 && held and ((1 shl bits) - 1) == 0 }
    }
}
