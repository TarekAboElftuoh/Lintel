package online.ta13.lintel.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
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
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelType

private val Obsidian = Color(0xFF030607)
private val Day = Color(0xFFA3B6B4)
private val Shade = Color(0xFF5F7175)
private val Light = Color(0xFF7FFFD4)
private val NameInk = Color(0xFFECF4F2)
private const val NAME = "Tarek AboElftouh"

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
            drawRect(Day, Offset(x * u, 0f), Size(3 * u, 14 * u))
            // Daylight leaves the jambs on the same line as the falling light.
            drawRect(Shade, Offset(x * u, 0f), Size(3 * u, down))
        }
        drawRect(Light, Offset(5 * u, 0f), Size(4 * u, down))
        val lintel = Path().apply {
            lineTo(14 * u, 0f)
            lineTo(11 * u, 3 * u)
            lineTo(3 * u, 3 * u)
            close()
        }
        drawPath(lintel, Shade)
        // From the middle of the lintel until it lies flush with the bevel.
        val half = 7 * u * across()
        clipRect(left = 7 * u - half, right = 7 * u + half) { drawPath(lintel, Light) }
    }
}

/** Shown once per launch over everything, for about two seconds: the kit's motion, then a moment to read it. A tap ends it. */
@Composable
internal fun Splash(onDone: () -> Unit) {
    val resolver = LocalContext.current.contentResolver
    val still = remember { Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
    val start = if (still) 1f else 0f
    val across = remember { Animatable(start) }
    val fall = remember { Animatable(start) }
    val named = remember { Animatable(start) }
    val veil = remember { Animatable(1f) }
    LaunchedEffect(Unit) {
        if (!still) {
            launch { across.animateTo(1f, tween(440, 120, CubicBezierEasing(0.5f, 0f, 0.75f, 0.85f))) }
            launch { fall.animateTo(1f, tween(960, 470, CubicBezierEasing(0.25f, 0.2f, 0.4f, 1f))) }
            launch { named.animateTo(1f, tween(560, 900, LintelMotion.Ease)) }
        }
        delay(if (still) 900L else 1_860L)
        // Without animations this lands at once, and the app is simply there.
        veil.animateTo(0f, tween(340))
        onDone()
    }
    Box(
        Modifier
            .fillMaxSize()
            .graphicsLayer { alpha = veil.value }
            .background(Obsidian)
            .pointerInput(Unit) { awaitPointerEventScope { awaitPointerEvent(); onDone() } },
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Doorway(84.dp, across = { across.value }, fall = { fall.value })
            BasicText(
                NAME,
                Modifier.graphicsLayer {
                    alpha = named.value
                    translationY = (1f - named.value) * 8.dp.toPx()
                },
                style = LintelType.numeric(18.sp, NameInk),
            )
        }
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
