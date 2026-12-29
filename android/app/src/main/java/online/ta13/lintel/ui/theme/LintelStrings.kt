package online.ta13.lintel.ui.theme

import online.ta13.lintel.ui.fibre.RouteKind

enum class LintelLang(val isRtl: Boolean) {
    AR(true),
    EN(false),
}

/** Lookup helpers for the bilingual string catalog. */
object LintelStrings {
    fun get(lang: LintelLang, key: String, vararg args: Pair<String, String>): String {
        val table = if (lang == LintelLang.AR) LintelStringsAr else LintelStringsEn
        var text = table[key] ?: key
        for ((k, v) in args) {
            text = text.replace("{$k}", v)
        }
        return text
    }

    fun routeName(lang: LintelLang, kind: RouteKind): String = get(
        lang,
        when (kind) {
            RouteKind.WIFI -> "route.wifi"
            RouteKind.USB -> "route.usb"
            RouteKind.DIRECT -> "route.direct"
            RouteKind.BLUETOOTH -> "route.bluetooth"
        },
    )

    fun errorMessage(lang: LintelLang, code: Int, localSide: Boolean = true): String {
        val side = get(lang, if (localSide) "side.this" else "side.other")
        val key = when (code) {
            3, 4, 5, 6, 7, 8, 9, 13, 14 -> "error.$code"
            else -> "error.unknown"
        }
        return get(lang, key, "side" to side)
    }
}
