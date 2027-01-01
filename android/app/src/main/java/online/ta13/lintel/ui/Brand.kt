package online.ta13.lintel.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import online.ta13.lintel.ui.theme.LintelBrand
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelType

private const val NAME = "Tarek AboElftouh"
/** With animations off the mark stands, then fades: 1420 ms in all. */
private const val STILL_MS = 920L
private const val STILL_FADE_MS = 500

/**
 * The company mark (TA13 Brand Kit, section 6), as in `ui/brand.slint`: a stone doorway
 * whose light falls as a T. [size] is a multiple of 14 dp. Never mirrored.
 */
@Composable
internal fun Doorway(size: Dp, modifier: Modifier = Modifier, across: () -> Float = { 1f }, fall: () -> Float = { 1f }) {
    Canvas(modifier.size(size)) {
        val u = this.size.width / 14f
        val down = 14f * u * fall()
        for (x in intArrayOf(0, 11)) {
            drawRect(LintelBrand.Day, Offset(x * u, 0f), Size(3 * u, 14 * u))
            // Daylight leaves the jambs on the same line as the falling light.
            drawRect(LintelBrand.Shade, Offset(x * u, 0f), Size(3 * u, down))
        }
        drawRect(LintelBrand.Light, Offset(5 * u, 0f), Size(4 * u, down))
        val lintel = Path().apply {
            lineTo(14 * u, 0f)
            lineTo(11 * u, 3 * u)
            lineTo(3 * u, 3 * u)
            close()
        }
        drawPath(lintel, LintelBrand.Shade)
        // From the middle of the lintel until it lies flush with the bevel.
        val half = 7 * u * across()
        clipRect(left = 7 * u - half, right = 7 * u + half) { drawPath(lintel, LintelBrand.Light) }
    }
}

/**
 * Shown once per launch over everything: the mark alone, large, its light drawn slowly
 * across the lintel and down to the threshold, then a moment of rest. A tap ends it.
 */
@Composable
internal fun Splash(onDone: () -> Unit) {
    val still = rememberStill()
    val start = if (still) 1f else 0f
    val stone = remember { Animatable(start) }
    val across = remember { Animatable(start) }
    val fall = remember { Animatable(start) }
    val veil = remember { Animatable(1f) }
    LaunchedEffect(Unit) {
        if (!still) {
            launch { stone.animateTo(1f, tween(700, 0, LintelMotion.Ease)) }
            launch { across.animateTo(1f, tween(760, 380, CubicBezierEasing(0.5f, 0f, 0.75f, 0.85f))) }
            launch { fall.animateTo(1f, tween(1_300, 980, CubicBezierEasing(0.25f, 0.2f, 0.4f, 1f))) }
        }
        if (still) {
            // A tween lands at once when animations are off, so the fade counts frames itself.
            delay(STILL_MS)
            val from = withFrameNanos { it }
            while (veil.value > 0f) {
                val gone = withFrameNanos { it - from } / (STILL_FADE_MS * 1_000_000f)
                veil.snapTo((1f - gone).coerceAtLeast(0f))
            }
        } else {
            delay(2_700L)
            veil.animateTo(0f, tween(500))
        }
        onDone()
    }
    Box(
        Modifier
            .fillMaxSize()
            .graphicsLayer { alpha = veil.value }
            .background(LintelBrand.Obsidian)
            .pointerInput(Unit) { awaitPointerEventScope { awaitPointerEvent(); onDone() } },
        contentAlignment = Alignment.Center,
    ) {
        Doorway(168.dp, Modifier.graphicsLayer { alpha = stone.value }, across = { across.value }, fall = { fall.value })
    }
}

/** Who made it. The name or the mark opens the site, in the browser. */
@Composable
internal fun Signature() {
    val context = LocalContext.current
    val open = {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://ta13.online")))
        } catch (_: ActivityNotFoundException) {
            // No browser on this phone.
        }
    }
    LeftToRight {
        Row(
            Modifier.tap("ta13.online", onClick = open).heightIn(min = LintelSize.MinTarget),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Doorway(14.dp)
            BasicText(NAME, style = LintelType.numeric(14.sp, LintelColors.TextDim))
        }
    }
}
