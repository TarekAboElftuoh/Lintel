package online.ta13.lintel.saf

import java.text.Normalizer
import java.util.Locale

/** Makes names pass `RelPath::parse`: one refused name refuses the whole send. */
object SafNames {
    private val DEVICES = setOf("con", "prn", "aux", "nul", "conin$", "conout$") +
        "123456789¹²³".flatMap { listOf("com$it", "lpt$it") }

    fun clean(name: String): String {
        val mapped = Normalizer.normalize(name, Normalizer.Form.NFC).map {
            val bidi = it == '\u061C' || it == '\u200E' || it == '\u200F' ||
                it in '\u202A'..'\u202E' || it in '\u2066'..'\u2069'
            if (it.isISOControl() || bidi || it in "<>:\"|?*/\\") '_' else it
        }.joinToString("")
        var out = whole(mapped)
        // By code point: half an emoji would encode as '?', which is refused.
        while (out.toByteArray().size > 240) out = out.substring(0, out.offsetByCodePoints(out.length, -1))
        out = out.trimEnd('.', ' ')
        if (out.isEmpty() || out == "." || out == "..") return "file"
        return if (out.substringBefore('.').trim().lowercase() in DEVICES) "_$out" else out
    }

    /** Replaces unpaired surrogates, which have no UTF-8 form. */
    private fun whole(text: String): String {
        val out = StringBuilder(text.length)
        var i = 0
        while (i < text.length) {
            val point = text.codePointAt(i)
            if (point in 0xD800..0xDFFF) out.append('_') else out.appendCodePoint(point)
            i += Character.charCount(point)
        }
        return out.toString()
    }

    /** Close to the core's full case fold: `ß` and `ss` collide here too. */
    private fun fold(name: String) = name.uppercase(Locale.ROOT).lowercase(Locale.ROOT)

    /**
     * No two entries of one send may differ only by case, and no file may share a
     * folder's name: `a.txt`, `a (2).txt`. Folders keep their first spelling.
     */
    fun unique(files: List<SendFile>): List<SendFile> {
        val folders = HashMap<String, String>()
        val named = files.map { file ->
            val parts = file.name.split('/')
            var prefix = ""
            for (part in parts.dropLast(1)) {
                val next = if (prefix.isEmpty()) part else "$prefix/$part"
                prefix = folders.getOrPut(fold(next)) { next }
            }
            file to if (prefix.isEmpty()) parts.last() else "$prefix/${parts.last()}"
        }
        val used = HashSet(folders.keys)
        return named.map { (file, path) ->
            var name = path
            var n = 2
            while (!used.add(fold(name))) {
                val slash = path.lastIndexOf('/')
                val dot = path.lastIndexOf('.').takeIf { it > slash + 1 } ?: path.length
                name = "${path.substring(0, dot)} (${n++})${path.substring(dot)}"
            }
            file.copy(name = name)
        }
    }
}
