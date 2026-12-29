package online.ta13.lintel.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelType

/**
 * One place on the stage: a 52 dp circle that fibres end in, [look] null while
 * it is empty. On a phone the name sits above it, on a wide screen beside it. It
 * is placed from [FibreState] in the placement phase, so it moves with its strands.
 *
 * A device that arrives grows out of a point, one ring runs out from it, and its
 * words follow. Leaving is the same way back, but quick.
 */
@Composable
internal fun DeviceNode(
    look: NodeLook?,
    slot: Int,
    fibre: FibreState,
    tall: Boolean,
    rtl: Boolean,
    textRoom: Dp,
    onClick: () -> Unit,
    onBounds: ((Rect) -> Unit)? = null,
) {
    val here = look?.visible == true
    val to = if (here) 1f else 0f
    fun <T> pace(ms: Int, wait: Int = 0) =
        if (here) tween<T>(ms, wait, LintelMotion.Ease) else tween(LintelMotion.FADE_MS, easing = LintelMotion.Ease)
    val birth = animateFloatAsState(to, pace(LintelMotion.EMERGE_MS), label = "birth")
    val told = animateFloatAsState(to, pace(LintelMotion.EMERGE_MS * 3 / 5, LintelMotion.EMERGE_MS * 2 / 5), label = "told")
    val ring = animateFloatAsState(to, if (here) pace(LintelMotion.EMERGE_MS * 3 / 2) else snap(), label = "ring")
    // What it last showed stays while it shrinks away.
    val last = remember { mutableStateOf<NodeLook?>(null) }
    SideEffect { if (look != null) last.value = look }
    val shown = look ?: last.value
    val gone by remember { derivedStateOf { birth.value == 0f } }
    if (shown == null || (gone && !here)) {
        SideEffect { fibre.quiet(NAME_ZONE + slot, 0f, 0f, 0f, 0f, 0f) }
        return
    }

    val place = Modifier
        .layout { measurable, constraints ->
            val item = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
            layout(item.width, item.height) {
                fibre.nodeFrame
                val spec = fibre.spec ?: return@layout
                val x = fibre.nodeX[slot]
                val y = fibre.nodeY[slot]
                val reach = 36.dp.toPx()
                val left = if (tall) x - item.width / 2f else if (rtl) x - item.width + reach else x - reach
                val top = if (tall) y - item.height else y - item.height / 2f
                // Strands dim behind the name, not behind the circle.
                val margin = 28.dp.toPx()
                if (tall) {
                    fibre.quiet(NAME_ZONE + slot, left, top, left + item.width, y - LintelSize.Node.toPx(), margin)
                } else {
                    val from = if (rtl) left else x + reach
                    fibre.quiet(NAME_ZONE + slot, from, top, from + item.width - 2 * reach, top + item.height, margin)
                }
                item.place((left - spec.left).roundToInt(), (top - spec.top).roundToInt())
            }
        }
        .onGloballyPositioned { if (here) onBounds?.invoke(it.boundsInRoot()) }
        .semantics(mergeDescendants = true) {
            selected = shown.chosen
            contentDescription = "${shown.title}, ${shown.hint}"
            if (!here) hideFromAccessibility()
        }
        .clickable(
            interactionSource = null,
            indication = null,
            enabled = here && shown.clickable,
            role = Role.Button,
            onClick = onClick,
        )
    val words = Modifier.graphicsLayer { alpha = told.value }
    val circle = Modifier
        .drawBehind {
            if (ring.value > 0f && ring.value < 1f) {
                val radius = size.minDimension / 2f * (1f + 1.5f * ring.value)
                val ink = LintelColors.Main.copy(alpha = 0.7f * (1f - ring.value))
                drawCircle(ink, radius, style = Stroke(LintelSize.EdgeWidth.toPx()))
            }
        }
        .graphicsLayer {
            scaleX = birth.value
            scaleY = birth.value
            alpha = (birth.value * 3f).coerceAtMost(1f)
        }

    if (tall) {
        Column(
            place.widthIn(min = LintelSize.Node, max = textRoom),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(words, horizontalAlignment = Alignment.CenterHorizontally) {
                NodeText(shown.title, LintelType.body(weight = LintelFonts.Label, size = 14.sp))
                if (shown.hint.isNotEmpty()) NodeText(shown.hint, LintelType.small(weight = FontWeight.Normal))
            }
            NodeCircle(shown, circle)
        }
    } else {
        Row(
            place.padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            NodeCircle(shown, circle)
            Column(words.widthIn(max = textRoom)) {
                NodeText(shown.title, LintelType.body(weight = LintelFonts.Label))
                NodeText(shown.hint, LintelType.small(weight = FontWeight.Normal))
            }
        }
    }
}

@Composable
private fun NodeText(text: String, style: TextStyle) {
    BasicText(text = text, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)
}

@Composable
private fun NodeCircle(look: NodeLook, modifier: Modifier) {
    val filled = look.aimed || (look.chosen && !look.held)
    val spec = tween<Color>(LintelMotion.AIM_MS, easing = LintelMotion.Ease)
    val fill by animateColorAsState(if (filled) LintelColors.Main else LintelColors.Canvas, spec, label = "fill")
    val edge by animateColorAsState(if (filled || look.held) LintelColors.Main else LintelColors.Edge, spec, label = "edge")
    val scale by animateFloatAsState(
        targetValue = if (look.aimed) LintelMotion.AIM_SCALE else 1f,
        animationSpec = tween(LintelMotion.AIM_MS, easing = LintelMotion.Ease),
        label = "aimScale",
    )
    Box(
        modifier = modifier
            .size(LintelSize.Node)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .background(fill, CircleShape)
            .border(LintelSize.EdgeWidth, edge, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        val tint = if (filled) LintelColors.OnMain else if (look.held) LintelColors.Main else LintelColors.TextDim
        LintelIcon(look.icon, tint, size = 24.dp)
    }
}
