package online.ta13.lintel.ui

import androidx.compose.foundation.background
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
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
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
                    ReadyButton(ui, actions)
                }
            }
        }
    }
}

/** Progress, 2 dp, growing from the start edge. */
@Composable
private fun Rail(ui: LintelUiState) {
    val label = LintelStrings.get(ui.lang, "dock.progress")
    val ink = when (ui.phase) {
        TransferPhase.Done -> LintelColors.Ok
        TransferPhase.Failed -> LintelColors.Danger
        else -> LintelColors.Main
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(2.dp)
            .background(LintelColors.Hairline)
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(ui.progressFraction, 0f..1f)
            },
    ) {
        Box(Modifier.fillMaxWidth(ui.progressFraction).height(2.dp).background(ink))
    }
}

/** One button: it picks files and folders, then sends what is waiting. */
@Composable
private fun ReadyButton(ui: LintelUiState, actions: LintelActions) {
    val waiting = ui.tray.isNotEmpty()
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
        modifier = Modifier.widthIn(min = 200.dp),
        icon = LintelIcons.Send,
    )
}

@Composable
private fun LiveDock(ui: LintelUiState, actions: LintelActions) {
    val line = Arrangement.spacedBy(LintelSpace.S, Alignment.CenterHorizontally)
    // Only routes that are there, or were lost in this transfer.
    ui.routes.filter { it.active || it.spare || it.severed }.chunked(2).forEach { pair ->
        Row(Modifier.fillMaxWidth(), horizontalArrangement = line) {
            pair.forEach { RouteCell(ui.lang, it, Modifier.weight(1f)) }
        }
    }
    Row(horizontalArrangement = line) {
        val pauseKey = if (ui.paused) "dock.resume" else "dock.pause"
        SecondaryButton(LintelStrings.get(ui.lang, pauseKey), onClick = actions::togglePause)
        ArmButton(
            LintelStrings.get(ui.lang, "dock.cancel"),
            LintelStrings.get(ui.lang, "dock.cancel.sure"),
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
        PrimaryButton(LintelStrings.get(lang, "dock.again"), true, actions::resetToIdle)
        SecondaryButton(LintelStrings.get(lang, "nav.history")) { actions.openSheet(ActiveSheet.History) }
    }
}
