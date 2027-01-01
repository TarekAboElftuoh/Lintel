package online.ta13.lintel.ui.theme

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import online.ta13.lintel.R

/**
 * TA13 AMOLED Optical Fibers tokens (`design/tokens.json`, blueprint §1).
 * Flat fills + 1px edges only; no blur, shadow, glass, or gradient fills.
 */
object LintelColors {
    val Canvas = Color(0xFF000000)
    val Well = Color(0xFF050A0A)
    val Main = Color(0xFF7FFFD4)
    val MainHover = Color(0xFFA5FFE1)
    val OnMain = Color(0xFF02110F)
    val Text = Color(0xFFFFFFFF)
    val TextDim = Color(0xFF94B8B2)
    val Unlit = Color(0xFF6B8587)
    val Edge = Color(0xFF4A6468)
    /** Edge of labelled buttons only: their text and icon identify them. */
    val EdgeQuiet = Color(0xFF204036)
    val Hairline = Color(0xFF1C2B2D)
    val Pick = Color(0xFF04100E)
    val Track = Color(0xFF17262A)
    val Knob = Color(0xFFA3B6B4)
    val Aim = Color(0xFF0B2420)
    val Ok = Color(0xFF4ADE80)
    val Warn = Color(0xFFFBBF24)
    val Danger = Color(0xFFFB7185)
    /** Fill of a destroying control while it is armed. */
    val DangerWell = Color(0xFF1A080C)
    /** The brightest point of the lit line along a sheet's top edge. */
    val Glint = Color(0xFFE0FFF6)
}

/** The stone of the company mark and the light in it (TA13 Brand Kit, section 6). */
object LintelBrand {
    val Obsidian = Color(0xFF030607)
    val Day = Color(0xFFA3B6B4)
    val Shade = Color(0xFF5F7175)
    val Light = Color(0xFF7FFFD4)
}

object LintelRadius {
    val Control = 12.dp
    val Chip = 10.dp
    val Sheet = 18.dp
}

object LintelSpace {
    val Xs = 4.dp
    val S = 8.dp
    val M = 12.dp
    val L = 16.dp
    val Xl = 24.dp
    val Xxl = 32.dp
    val Huge = 56.dp
}

object LintelSize {
    val MinTarget = 48.dp
    val PrimaryHeight = 48.dp
    val Node = 48.dp
    val EdgeWidth = 1.dp
    val FocusWidth = 2.dp
    val FocusOffset = 3.dp
    val WideBreakpoint = 600.dp
    /** The dock and the words above it are one centred column, never wider than this. */
    val Column = 640.dp
    val DropExpand = 18.dp
    val GhostLift = 30.dp
}

object LintelMotion {
    const val PRESS_MS = 140
    const val PRESS_SCALE = 0.97f
    /** For a control that is an icon alone. */
    const val PRESS_SCALE_ICON = 0.92f
    /** A sheet comes up by one travel and leaves, quicker, by a shorter one. */
    const val SHEET_MS = 190
    const val SHEET_EXIT_MS = 140
    val SheetTravel = 12.dp
    val SheetExitTravel = 8.dp
    const val FADE_MS = 220
    const val EMERGE_MS = 620
    const val AIM_MS = 180
    /** A destroying control: how long it stays armed, and how soon it counts. */
    const val ARM_MS = 3_000L
    const val ARM_SETTLE_MS = 400L
    /** The code after both sides matched: one digit's colour, the step to the next, the rest at the end. */
    const val LOCK_MS = 220
    const val LOCK_STEP_MS = 40
    const val LOCK_HOLD_MS = 320
    const val AIM_SCALE = 1.28f
    val Ease = CubicBezierEasing(0.23f, 1f, 0.32f, 1f)
}

object LintelFonts {
    /** Cairo has two weights: labels are bold, hints are regular. */
    val Label = FontWeight.Bold

    val Cairo = FontFamily(
        Font(R.font.cairo_regular, FontWeight.Normal),
        Font(R.font.cairo_bold, FontWeight.Bold),
    )
    val Archivo = FontFamily(
        Font(R.font.archivo_medium, FontWeight.Medium),
    )
}

/** Lines take exactly their line height; Cairo's own is far taller. */
private val ExactLines = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

/** Sizes are 12, 13, 14, 15, 20 and 40. Only the speed has a range of its own. */
object LintelType {
    private const val TNUM = "tnum"

    fun headline(color: Color = LintelColors.Text): TextStyle = TextStyle(
        fontFamily = LintelFonts.Cairo,
        fontWeight = FontWeight.Bold,
        fontSize = 20.sp,
        lineBreak = LineBreak.Heading,
        lineHeight = 26.sp,
        lineHeightStyle = ExactLines,
        color = color,
    )

    fun sheetTitle(color: Color = LintelColors.Text): TextStyle = TextStyle(
        fontFamily = LintelFonts.Cairo,
        fontWeight = FontWeight.Bold,
        fontSize = 20.sp,
        lineHeight = 26.sp,
        lineHeightStyle = ExactLines,
        color = color,
    )

    fun body(
        color: Color = LintelColors.Text,
        weight: FontWeight = FontWeight.Normal,
        size: TextUnit = 15.sp,
    ): TextStyle = TextStyle(
        fontFamily = LintelFonts.Cairo,
        fontWeight = weight,
        fontSize = size,
        lineHeight = (size.value * 1.4f).sp,
        lineHeightStyle = ExactLines,
        color = color,
    )

    fun small(
        color: Color = LintelColors.TextDim,
        weight: FontWeight = FontWeight.Normal,
        size: TextUnit = 13.sp,
    ): TextStyle = TextStyle(
        fontFamily = LintelFonts.Cairo,
        fontWeight = weight,
        fontSize = size,
        lineHeight = (size.value * 1.4f).sp,
        lineHeightStyle = ExactLines,
        color = color,
    )

    fun speed(size: TextUnit = 76.sp, color: Color = LintelColors.Text): TextStyle = TextStyle(
        fontFamily = LintelFonts.Archivo,
        fontWeight = FontWeight.Medium,
        fontSize = size,
        lineHeight = size,
        lineHeightStyle = ExactLines,
        letterSpacing = (-0.045f).em,
        fontFeatureSettings = TNUM,
        color = color,
    )

    fun sas(color: Color = LintelColors.Text): TextStyle = TextStyle(
        fontFamily = LintelFonts.Archivo,
        fontWeight = FontWeight.Medium,
        fontSize = 40.sp,
        lineHeight = 46.sp,
        lineHeightStyle = ExactLines,
        letterSpacing = 3.sp,
        fontFeatureSettings = TNUM,
        color = color,
    )

    fun numeric(
        size: TextUnit = 14.sp,
        color: Color = LintelColors.TextDim,
    ): TextStyle = TextStyle(
        fontFamily = LintelFonts.Archivo,
        fontWeight = FontWeight.Medium,
        fontSize = size,
        lineHeight = (size.value * 1.3f).sp,
        lineHeightStyle = ExactLines,
        fontFeatureSettings = TNUM,
        color = color,
    )
}
