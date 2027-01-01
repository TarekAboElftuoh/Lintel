package online.ta13.lintel.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * Dock for the ready, live and end states: no surface of its own, the controls
 * sit on the stage's black, centred in one column. Scrolls at 200% font scale so
 * that no control is cut off.
 */
@Composable
fun DockPanel(ui: LintelUiState, actions: LintelActions, drag: TrayDrag, modifier: Modifier = Modifier) {
    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = LintelSpace.L)
            .padding(top = LintelSpace.M, bottom = LintelSpace.L),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            Modifier.widthIn(max = LintelSize.Column),
            verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            when {
                ui.live -> {
                    Rail(ui)
                    LiveDock(ui, actions)
                }
                ui.ended -> {
                    Rail(ui)
                    EndDock(ui, actions)
                }
                else -> {
                    if (ui.tray.isNotEmpty()) TrayStrip(ui, actions, drag)
                    ReadyRow(ui, actions)
                }
            }
        }
    }
}

/** Progress, 2 dp, growing from the start edge. */
@Composable
private fun Rail(ui: LintelUiState) {
    val label = LintelStrings.get(ui.lang, "dock.progress")
    val ink by animateColorAsState(stateInk(ui), tween(LintelMotion.FADE_MS), label = "ink")
    // Eased between two reports; a new transfer starts at its start.
    val done = remember { Animatable(ui.progressFraction) }
    LaunchedEffect(ui.progressFraction) {
        if (ui.progressFraction < done.value) done.snapTo(ui.progressFraction)
        done.animateTo(ui.progressFraction, tween(RAIL_MS, easing = LinearEasing))
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(2.dp)
            .drawBehind {
                val round = CornerRadius(size.height / 2f)
                drawRoundRect(LintelColors.Hairline, cornerRadius = round)
                val wide = size.width * done.value
                val from = if (layoutDirection == LayoutDirection.Rtl) size.width - wide else 0f
                drawRoundRect(ink, Offset(from, 0f), Size(wide, size.height), round)
            }
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(ui.progressFraction, 0f..1f)
            },
    )
}

private const val RAIL_MS = 260
/** Pause and Cancel are of one width, so the pair stands on the axis. */
private val PairWidth = 136.dp
private val SendMinWidth = 120.dp

/** Send picks files and folders, then sends what is waiting. Connect stands beside it, as on the web. */
@Composable
private fun ReadyRow(ui: LintelUiState, actions: LintelActions) {
    val waiting = ui.tray.isNotEmpty()
    val connect = LintelStrings.get(ui.lang, "nav.connect")
    val more = morePeers(ui)
    Row(
        horizontalArrangement = Arrangement.spacedBy(LintelSpace.S, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PrimaryButton(
            label = if (waiting) {
                LintelStrings.get(ui.lang, "dock.send", "size" to LintelFormat.bytes(ui.trayBytes))
            } else {
                LintelStrings.get(ui.lang, "dock.send.primary")
            },
            enabled = true,
            onClick = {
                when {
                    !waiting -> actions.openUnifiedPicker()
                    ui.selectedPeer?.paired == true -> actions.sendTray()
                    // With no device to send to, ask for one, as on the PC.
                    else -> actions.openSheet(connectSheet(ui))
                }
            },
            // Connect is measured first, so a long size never squeezes it.
            modifier = Modifier.weight(1f, fill = false).widthIn(min = SendMinWidth),
            icon = LintelIcons.Send,
            // Narrower sides, so both fit a 320 dp screen.
            side = LintelSpace.L,
        )
        SecondaryButton(
            label = connect,
            // Devices the stage has no room for are spoken with it.
            modifier = if (more > 0) Modifier.semantics { contentDescription = "$connect \u2066+$more\u2069" } else Modifier,
            icon = LintelIcons.Connect,
        ) { actions.openSheet(connectSheet(ui)) }
    }
}

@Composable
private fun LiveDock(ui: LintelUiState, actions: LintelActions) {
    val line = Arrangement.spacedBy(LintelSpace.S, Alignment.CenterHorizontally)
    // Only routes that are there, or were lost in this transfer.
    ui.routes.filter { it.active || it.spare || it.severed }.chunked(2).forEach { pair ->
        Row(Modifier.fillMaxWidth(), horizontalArrangement = line) {
            pair.forEach { RouteCell(ui.lang, it, ui.paused, Modifier.weight(1f)) }
        }
    }
    Row(horizontalArrangement = line) {
        val pauseKey = if (ui.paused) "dock.resume" else "dock.pause"
        SecondaryButton(
            label = LintelStrings.get(ui.lang, pauseKey),
            modifier = Modifier.widthIn(min = PairWidth),
            borderColor = if (ui.paused) LintelColors.Warn else LintelColors.EdgeQuiet,
            textColor = if (ui.paused) LintelColors.Warn else LintelColors.Text,
            onClick = actions::togglePause,
        )
        ArmButton(
            LintelStrings.get(ui.lang, "dock.cancel"),
            LintelStrings.get(ui.lang, "dock.cancel.sure"),
            Modifier.widthIn(min = PairWidth),
            onConfirm = actions::cancelTransfer,
        )
    }
}

@Composable
private fun EndDock(ui: LintelUiState, actions: LintelActions) {
    val lang = ui.lang
    if (ui.phase == TransferPhase.Done && ui.totalBytes > 0 && ui.skippedCount == 0) {
        val note = LintelStrings.get(lang, "dock.end", "size" to LintelFormat.bytes(ui.totalBytes))
        BasicText(note, style = LintelType.small(weight = FontWeight.Normal).copy(textAlign = TextAlign.Center))
    }
    if (ui.phase == TransferPhase.Failed && ui.errorCode == 5) {
        PrimaryButton(LintelStrings.get(lang, "error.5.button"), true, actions::grantStorageAccess)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
        PrimaryButton(LintelStrings.get(lang, "dock.again"), true, { actions.resetToIdle(); actions.openUnifiedPicker() })
        SecondaryButton(LintelStrings.get(lang, "nav.history")) { actions.openSheet(ActiveSheet.History) }
    }
}
