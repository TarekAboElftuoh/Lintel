package online.ta13.lintel.ui.fibre

import androidx.compose.ui.graphics.toArgb
import online.ta13.lintel.ui.theme.LintelColors

/**
 * What colour strands have, and why: one flat ink for each state, the same as
 * `fibre/tone.rs` on Windows. Loose strands have their own; the two are mixed
 * along a strand by how far it is caught, so colour arrives with the grip.
 */
enum class FibreInk(argb: Int) {
    /** Unlit glass: nothing is connected. */
    LOOSE(LintelColors.Unlit.toArgb()),
    LINKED(LintelColors.Main.toArgb()),
    /** Needs an answer, or stands still until something changes. */
    WAITING(LintelColors.Warn.toArgb()),
    /** Bytes are moving: the brighter mint, white-hot where strands are near. */
    MOVING(LintelColors.MainHover.toArgb()),
    ARRIVED(LintelColors.Ok.toArgb()),
    /** A lost route, a failed or a cancelled transfer. */
    SEVERED(LintelColors.Danger.toArgb()),
    ;

    private val red = (argb shr 16 and 0xFF).toFloat()
    private val green = (argb shr 8 and 0xFF).toFloat()
    private val blue = (argb and 0xFF).toFloat()

    internal fun part(i: Int): Float = if (i == 0) red else if (i == 1) green else blue
}

/** An ink on its way to another one. */
class EasedInk(private var target: FibreInk) {
    private val now = FloatArray(3) { target.part(it) }

    val rgb: Int
        get() = (now[0].toInt() shl 16) or (now[1].toInt() shl 8) or now[2].toInt()

    /** One part of it, 0..1. */
    fun part(i: Int): Float = now[i] / 255f

    fun aim(ink: FibreInk) {
        target = ink
    }

    /** [go] eases one part; it knows the frame time and whether to jump. */
    fun step(ink: FibreInk = target, go: (Float, Float) -> Float) {
        for (i in now.indices) now[i] = go(now[i], ink.part(i))
    }
}
