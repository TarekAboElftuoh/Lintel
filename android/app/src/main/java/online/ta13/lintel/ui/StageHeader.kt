package online.ta13.lintel.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelType

/** Headline and the line under it, on the centre axis; strands dim around them. */
@Composable
internal fun StageWords(ui: LintelUiState, modifier: Modifier = Modifier) {
    val sub = stageSubline(ui)
    Column(
        modifier = modifier.widthIn(max = LintelSize.Column).semantics { liveRegion = LiveRegionMode.Polite },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        BasicText(stageHeadline(ui), style = LintelType.headline().copy(textAlign = TextAlign.Center))
        if (sub.isNotBlank()) {
            val style = LintelType.body(color = LintelColors.TextDim, size = 14.sp)
            BasicText(sub, style = style.copy(textAlign = TextAlign.Center, lineBreak = LineBreak.Heading))
        }
    }
}

/** The number, then its unit and the percent on one line. Always left to right. */
@Composable
internal fun SpeedFigure(ui: LintelUiState, size: Float, modifier: Modifier = Modifier) {
    val (value, unit) = LintelFormat.speedParts(if (ui.paused) 0.0 else ui.totalSpeedMbps)
    val percent = "${(ui.progressFraction * 100).toInt()}%"
    // Paused, the number is amber with its unit. The fibres keep their own way of coming to rest.
    val figure = animateColorAsState(if (ui.paused) LintelColors.Warn else LintelColors.Text, tween(LintelMotion.FADE_MS), label = "figure")
    val unitInk = animateColorAsState(if (ui.paused) LintelColors.Warn else LintelColors.Main, tween(LintelMotion.FADE_MS), label = "unit")
    // A display figure: font scale must not push it off the stage.
    val fit = 1f / LocalDensity.current.fontScale.coerceAtLeast(1f)
    Column(
        modifier.semantics(mergeDescendants = true) { contentDescription = "$value $unit, $percent" },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        LeftToRight {
            // Digits are .7 of their size: the rest of the line is air.
            // Tight tracking leaves its gap behind the last digit: take it back.
            BasicText(value, Modifier.offset(x = (-0.026f * size * fit * LocalDensity.current.fontScale).dp), style = LintelType.speed((size * fit).sp).copy(lineHeight = (size * fit * 0.86f).sp), color = { figure.value })
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                BasicText(unit, style = LintelType.numeric((15f * fit).sp), color = { unitInk.value })
                Box(Modifier.size(3.dp).background(LintelColors.Unlit, CircleShape))
                BasicText(percent, style = LintelType.numeric((15f * fit).sp, LintelColors.Text))
            }
        }
    }
}
