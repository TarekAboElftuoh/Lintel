package online.ta13.lintel.ui.theme

import java.util.Locale
import kotlin.math.max

/**
 * BiDi and numeric formatting helpers (`design/bidi.md`, blueprint §1.5).
 * Applied at display time only; never stored, logged, or sent over the wire.
 */
object LintelFormat {
    private const val LRI = "\u2066"
    private const val FSI = "\u2068"
    private const val PDI = "\u2069"

    /** Wraps numbers with units, IPs, fingerprints, SAS codes, and times in LRI/PDI. */
    fun ltr(value: String): String = "$LRI$value$PDI"

    /** Wraps file and device names in FSI/PDI so mixed scripts render cleanly. */
    fun own(name: String): String = "$FSI$name$PDI"

    /** Formats decimal byte counts (1 GB = 10^9) using Western digits, wrapped in LRI/PDI. */
    fun bytes(count: Long): String {
        val safe = max(0L, count)
        val raw = when {
            safe >= 1_000_000_000L -> String.format(Locale.US, "%.1f GB", safe / 1_000_000_000.0)
            safe >= 1_000_000L -> String.format(Locale.US, "%.0f MB", safe / 1_000_000.0)
            safe >= 1_000L -> String.format(Locale.US, "%.0f KB", safe / 1_000.0)
            else -> "$safe B"
        }
        return ltr(raw)
    }

    /** Returns numeric speed + unit in Western digits (decimal MB/s). */
    fun speedParts(mbps: Double): Pair<String, String> {
        val safe = mbps.coerceAtLeast(0.0)
        return when {
            safe >= 1000.0 -> String.format(Locale.US, "%.1f", safe / 1000.0) to "GB/s"
            safe >= 1.0 || safe < 0.05 -> String.format(Locale.US, "%.0f", safe) to "MB/s"
            else -> String.format(Locale.US, "%.1f", safe) to "MB/s"
        }
    }

    fun speedInline(mbps: Double): String {
        val (value, unit) = speedParts(mbps)
        return ltr("$value $unit")
    }

    /** "702 MB of 4.2 GB, 37 s left"; no guess while nothing moves. */
    fun progress(lang: LintelLang, done: Long, total: Long, etaSeconds: Int?): String {
        if (total <= 0L) return ""
        val moved = "done" to bytes(done)
        val all = "total" to bytes(total)
        if (etaSeconds == null || etaSeconds <= 0) return LintelStrings.get(lang, "dock.done.of", moved, all)
        val (key, n) = when {
            etaSeconds <= 90 -> "eta.secs" to etaSeconds
            etaSeconds <= 5400 -> "eta.mins" to (etaSeconds + 30) / 60
            else -> "eta.hours" to (etaSeconds + 1800) / 3600
        }
        val left = LintelStrings.get(lang, key, "n" to ltr(n.toString()))
        return LintelStrings.get(lang, "dock.done.left", moved, all, "left" to left)
    }

    /** One short unit: "5 min", "2 h". */
    fun ago(lang: LintelLang, at: Long, now: Long): String {
        val minutes = max(0L, now - at) / 60_000L
        val (key, n) = when {
            minutes < 1L -> return LintelStrings.get(lang, "ago.now")
            minutes < 60L -> "ago.mins" to minutes
            minutes < 1440L -> "ago.hours" to minutes / 60
            else -> "ago.days" to minutes / 1440
        }
        return LintelStrings.get(lang, key, "n" to ltr(n.toString()))
    }

    /** Formats countdown seconds as MM:SS wrapped in LRI/PDI. */
    fun countdown(seconds: Int): String {
        val clamped = max(0, seconds)
        val m = clamped / 60
        val s = clamped % 60
        return ltr(String.format(Locale.US, "%d:%02d", m, s))
    }

    /** Formats 6-digit SAS code as `XXX XXX` wrapped in LRI/PDI. */
    fun sas(rawDigits: String): String {
        val digits = rawDigits.filter { it.isDigit() }.take(6).padEnd(6, '0')
        return ltr("${digits.substring(0, 3)} ${digits.substring(3, 6)}")
    }

    /** Middle-ellipsizes long file names while preserving the extension. */
    fun ellipsizeMiddle(name: String, maxChars: Int = 28): String {
        if (name.length <= maxChars || maxChars < 8) return name
        val dot = name.lastIndexOf('.')
        val ext = if (dot > 0 && name.length - dot <= 8) name.substring(dot) else ""
        val keepRight = (ext.length + 4).coerceAtMost(maxChars / 2)
        val keepLeft = (maxChars - keepRight - 1).coerceAtLeast(3)
        return "${name.take(keepLeft)}…${name.takeLast(keepRight)}"
    }
}
