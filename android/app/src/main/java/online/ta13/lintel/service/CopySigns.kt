package online.ta13.lintel.service

/** What says that something was copied. There are two signs, so that losing one costs nothing. */
internal enum class CopySign { CARD, BUTTON }

internal object CopySigns {
    private const val SYSTEM = "com.android.systemui"
    /** A button says a few words; anything longer is a message that begins with one of these. */
    private const val MAX_LABEL = 32
    private val WORDS = listOf("copy", "cut", "نسخ", "انسخ", "قص")

    /**
     * The system's "copied" card, or a tap on a button named "Copy" in any app, by [ours],
     * the names that Android itself gives it in the language of this phone. A wrong guess
     * is harmless: what was not copied just now is never sent.
     */
    fun of(from: String?, tapped: Boolean, labels: List<String>, ours: List<String> = emptyList()): CopySign? = when {
        !tapped -> CopySign.CARD.takeIf { from == SYSTEM }
        labels.any { label -> isCopy(label.trim(), ours) } -> CopySign.BUTTON
        else -> null
    }

    private fun isCopy(label: String, ours: List<String>): Boolean =
        label.length <= MAX_LABEL && (ours + WORDS).any { word ->
            word.isNotEmpty() && label.startsWith(word, ignoreCase = true) && label.getOrNull(word.length)?.isLetter() != true
        }
}
