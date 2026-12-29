package online.ta13.lintel.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelType

/** Headline and the line under it; strands dim around them. */
@Composable
internal fun StageWords(
    ui: LintelUiState,
    aimedPeer: PeerDevice?,
    held: Boolean,
    headline: TextUnit?,
    maxWidth: Dp,
    onCalmRect: (Rect) -> Unit,
    modifier: Modifier = Modifier,
) {
    val sub = stageSubline(ui, held)
    Column(
        modifier = modifier
            .widthIn(max = maxWidth)
            .onGloballyPositioned { onCalmRect(it.boundsInRoot()) }
            .semantics { liveRegion = LiveRegionMode.Polite },
        // Compose keeps room for Cairo's tall marks around each text; take it back.
        verticalArrangement = Arrangement.spacedBy((-6).dp),
    ) {
        val style = LintelType.headline(live = ui.live)
        BasicText(
            text = stageHeadline(ui, aimedPeer, held),
            style = headline?.let { style.copy(fontSize = it, lineHeight = it * 1.24f) } ?: style,
        )
        if (sub.isNotBlank()) {
            BasicText(text = sub, style = LintelType.body(color = LintelColors.TextDim).copy(lineBreak = LineBreak.Heading), modifier = Modifier.widthIn(max = 340.dp))
        }
    }
}

/** The number, the percent on its baseline, and the unit under that. Always left to right. */
@Composable
internal fun SpeedFigure(ui: LintelUiState, size: Float, modifier: Modifier = Modifier) {
    val (value, unit) = LintelFormat.speedParts(if (ui.paused) 0.0 else ui.totalSpeedMbps)
    val percent = "${(ui.progressFraction * 100).toInt()}%"
    // A display figure: it already fills the width, so font scale must not push it off.
    val fit = 1f / LocalDensity.current.fontScale.coerceAtLeast(1f)
    val side = (size * 0.17f).coerceIn(18f, 28f)
    Box(modifier.semantics(mergeDescendants = true) { contentDescription = "$value $unit, $percent" }) {
        LeftToRight {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                BasicText(value, Modifier.alignByBaseline(), style = LintelType.speed((size * fit).sp))
                Column(Modifier.alignByBaseline()) {
                    BasicText(percent, style = LintelType.numeric((side * 1.5f * fit).sp, LintelColors.Text))
                    BasicText(unit, style = LintelType.numeric((side * fit).sp, LintelColors.Main))
                }
            }
        }
    }
}
