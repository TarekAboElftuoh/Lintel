package online.ta13.lintel.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import online.ta13.lintel.ui.theme.LintelMotion

/** 1 at rest, [to] under a finger. Read it in a draw or layer block only. */
@Composable
internal fun pressScale(source: InteractionSource, to: Float = LintelMotion.PRESS_SCALE): State<Float> {
    val pressed by source.collectIsPressedAsState()
    return animateFloatAsState(
        targetValue = if (pressed) to else 1f,
        animationSpec = tween(LintelMotion.PRESS_MS, easing = LintelMotion.Ease),
        label = "press",
    )
}

/** A tap target without a surface of its own: it gives a little under the finger. */
@Composable
internal fun Modifier.tap(
    label: String? = null,
    to: Float = LintelMotion.PRESS_SCALE,
    onClick: () -> Unit,
): Modifier {
    val source = remember { MutableInteractionSource() }
    val scale = pressScale(source, to)
    return clickable(source, indication = null, role = Role.Button, onClickLabel = label, onClick = onClick)
        .gives(scale)
}

/** Takes the size of [scale] in the layer alone: nothing is laid out again. */
internal fun Modifier.gives(scale: State<Float>): Modifier = graphicsLayer {
    scaleX = scale.value
    scaleY = scale.value
}
