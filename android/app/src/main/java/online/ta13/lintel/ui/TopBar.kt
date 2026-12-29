package online.ta13.lintel.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Devices to choose or to pair first; with none, the ways to connect. */
internal fun connectSheet(ui: LintelUiState) =
    ActiveSheet.Connect(nearby = stagePeers(ui).isNotEmpty() || unpairedPeers(ui).isNotEmpty())

/**
 * Five cells of one width: the mark in the middle, two actions on each side. The
 * mark is not a control.
 */
@Composable
internal fun TopBar(ui: LintelUiState, actions: LintelActions) {
    val more = morePeers(ui)
    fun text(key: String) = LintelStrings.get(ui.lang, key)
    val connect = if (more > 0) "${text("nav.connect")} \u2066+$more\u2069" else text("nav.connect")
    // Lit while a device that is not paired yet is on this network.
    val connectInk = if (unpairedPeers(ui).isEmpty()) LintelColors.TextDim else LintelColors.Main
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Row(
            modifier = Modifier.widthIn(max = LintelSize.Column).padding(horizontal = LintelSpace.S, vertical = LintelSpace.Xs),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val cell = Modifier.weight(1f)
            NavItem(connect, connect, LintelIcons.Connect, cell, connectInk) { actions.openSheet(connectSheet(ui)) }
            NavItem(text("nav.receive"), text("nav.receive"), LintelIcons.Receive, cell) {
                actions.openSheet(ActiveSheet.Receive)
            }
            // The name is a Latin word: one fixed lockup, the same in both languages.
            Column(
                cell.heightIn(min = LintelSize.MinTarget),
                Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
                Alignment.CenterHorizontally,
            ) {
                LintelLogoMark(Modifier.size(24.dp))
                BasicText(text("app.name"), maxLines = 1, style = LintelType.numeric(12.sp, LintelColors.Text))
            }
            NavItem(text("nav.history"), text("nav.history"), LintelIcons.History, cell) {
                actions.openSheet(ActiveSheet.History)
            }
            // A device that is not here yet: straight to the QR code.
            NavItem(text("nav.add"), text("nav.add"), LintelIcons.Plus, cell) {
                actions.openSheet(ActiveSheet.Connect())
            }
        }
    }
}

/** An icon and its short label. [name] is what is spoken. */
@Composable
private fun NavItem(
    name: String,
    short: String,
    icon: String,
    modifier: Modifier,
    tint: Color = LintelColors.TextDim,
    onClick: () -> Unit,
) {
    val area = modifier
        .clickable(interactionSource = null, indication = null, onClick = onClick)
        .clearAndSetSemantics {
            contentDescription = name
            role = Role.Button
            onClick { onClick(); true }
        }
    Cell(area, short, LintelColors.TextDim) { LintelIcon(icon, tint) }
}

@Composable
private fun Cell(modifier: Modifier, label: String, ink: Color, mark: @Composable () -> Unit) {
    // Five must fit side by side, so labels grow with the font scale only so far.
    val fit = MAX_LABEL_SCALE / LocalDensity.current.fontScale.coerceAtLeast(MAX_LABEL_SCALE)
    Column(
        modifier = modifier.heightIn(min = LintelSize.MinTarget),
        verticalArrangement = Arrangement.spacedBy(1.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.height(26.dp), contentAlignment = Alignment.Center) { mark() }
        BasicText(label, maxLines = 1, style = LintelType.body(color = ink, size = (11f * fit).sp))
    }
}

private const val MAX_LABEL_SCALE = 1.2f
