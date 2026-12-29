package online.ta13.lintel.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * Dock for the ready, live and end states: no surface of its own, the controls
 * sit on the stage's black. With [row] everything is on one line, as on the PC.
 * Scrolls at 200% font scale so no controls are clipped.
 */
@Composable
fun DockPanel(
    ui: LintelUiState,
    actions: LintelActions,
    drag: TrayDrag,
    dimmed: Boolean,
    row: Boolean,
    modifier: Modifier = Modifier,
) {
    // While something is carried, the stage is the target, not the buttons.
    val shade by animateFloatAsState(if (dimmed) 0.35f else 1f, tween(LintelMotion.PRESS_MS), label = "dock")
    Column(
        modifier = modifier
            .alpha(shade)
            .verticalScroll(rememberScrollState())
            .padding(horizontal = LintelSpace.L)
            .padding(top = 14.dp, bottom = LintelSpace.L),
        verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
    ) {
        when {
            ui.live -> {
                Rail(ui)
                LiveDock(ui, actions, row)
            }
            ui.gathered -> {
                Rail(ui)
                EndDock(ui, actions, row)
            }
            row -> Row(
                horizontalArrangement = Arrangement.spacedBy(LintelSpace.L),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TrayStrip(ui, actions, drag, Modifier.weight(1f))
                ReadyButtons(ui, actions)
            }
            else -> {
                if (ui.tray.isNotEmpty()) TrayStrip(ui, actions, drag, Modifier.fillMaxWidth())
                ReadyButtons(ui, actions, Modifier.fillMaxWidth())
            }
        }
    }
}

/** Progress, 3 dp, growing from the start edge. */
@Composable
private fun Rail(ui: LintelUiState) {
    val label = LintelStrings.get(ui.lang, "dock.progress")
    Box(
        Modifier
            .fillMaxWidth()
            .height(3.dp)
            .background(LintelColors.Hairline)
            .semantics {
                contentDescription = label
                progressBarRangeInfo = ProgressBarRangeInfo(ui.progressFraction, 0f..1f)
            },
    ) {
        Box(Modifier.fillMaxWidth(ui.progressFraction).height(3.dp).background(LintelColors.Main))
    }
}

@Composable
private fun ReadyButtons(ui: LintelUiState, actions: LintelActions, modifier: Modifier = Modifier) {
    val fill = modifier != Modifier
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(LintelSpace.S), verticalAlignment = Alignment.CenterVertically) {
        val primaryMod = if (fill) Modifier.weight(1f) else Modifier
        if (ui.tray.isEmpty()) {
            PrimaryButton(
                label = LintelStrings.get(ui.lang, "dock.send.primary"),
                enabled = true,
                onClick = actions::openUnifiedPicker,
                modifier = primaryMod,
                icon = LintelIcons.Send,
            )
        } else {
            PrimaryButton(
                label = LintelStrings.get(ui.lang, "dock.send", "size" to LintelFormat.bytes(ui.trayBytes)),
                enabled = true,
                // With no device to send to, ask for one, as on the PC.
                onClick = {
                    if (ui.selectedPeer?.paired == true) actions.sendTray() else actions.openSheet(connectSheet(ui))
                },
                modifier = primaryMod,
                icon = LintelIcons.Send,
            )
        }
        SecondaryButton(
            label = LintelStrings.get(ui.lang, "dock.text"),
            icon = LintelIcons.Text,
            onClick = { actions.openSheet(ActiveSheet.TextInput) },
        )
    }
}

@Composable
private fun LiveDock(ui: LintelUiState, actions: LintelActions, row: Boolean) {
    val controls: @Composable (Modifier) -> Unit = { words ->
        BasicText(
            text = LintelFormat.progress(ui.lang, ui.ackedBytes, ui.totalBytes, ui.etaSeconds.takeUnless { ui.paused }),
            style = LintelType.body(color = LintelColors.TextDim, size = 14.sp),
            modifier = words,
        )
        val pauseKey = if (ui.paused) "dock.resume" else "dock.pause"
        SecondaryButton(LintelStrings.get(ui.lang, pauseKey), onClick = actions::togglePause)
        SecondaryButton(LintelStrings.get(ui.lang, "dock.cancel"), onClick = actions::cancelTransfer)
    }
    val line = Arrangement.spacedBy(LintelSpace.S)
    if (row) {
        Row(horizontalArrangement = line, verticalAlignment = Alignment.CenterVertically) {
            ui.routes.forEach { RouteCell(ui.lang, it, Modifier.weight(1f)) }
            controls(Modifier)
        }
        return
    }
    ui.routes.chunked(2).forEach { pair ->
        Row(horizontalArrangement = line) {
            pair.forEach { RouteCell(ui.lang, it, Modifier.weight(1f)) }
        }
    }
    Row(horizontalArrangement = line, verticalAlignment = Alignment.CenterVertically) {
        controls(Modifier.weight(1f))
    }
}

@Composable
private fun EndDock(ui: LintelUiState, actions: LintelActions, row: Boolean) {
    val lang = ui.lang
    val note = if (ui.phase == TransferPhase.Done && ui.totalBytes > 0 && ui.skippedCount == 0) {
        LintelStrings.get(lang, "dock.end", "size" to LintelFormat.bytes(ui.totalBytes))
    } else {
        ""
    }
    if (ui.phase == TransferPhase.Failed && ui.errorCode == 5) {
        PrimaryButton(LintelStrings.get(lang, "error.5.button"), true, actions::grantStorageAccess, Modifier.fillMaxWidth())
    }
    val history: @Composable () -> Unit = {
        SecondaryButton(LintelStrings.get(lang, "nav.history")) { actions.openSheet(ActiveSheet.History) }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(LintelSpace.S), verticalAlignment = Alignment.CenterVertically) {
        BasicText(note, Modifier.weight(1f), style = LintelType.body(color = LintelColors.TextDim))
        history()
        if (row) PrimaryButton(LintelStrings.get(lang, "dock.again"), true, actions::resetToIdle)
    }
    if (!row) PrimaryButton(LintelStrings.get(lang, "dock.again"), true, actions::resetToIdle, Modifier.fillMaxWidth())
}
