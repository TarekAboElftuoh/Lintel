package online.ta13.lintel.service

import android.content.Context

/** Standard edition omits AccessibilityService so browser sideloading is never blocked. */
object CopyWatch {
    const val supported = false
    const val on = false
    fun isAllowed(@Suppress("UNUSED_PARAMETER") context: Context): Boolean = false
}
