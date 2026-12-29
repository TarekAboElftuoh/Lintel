package online.ta13.lintel.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Devices in reach first; with none, the ways to connect. */
internal fun connectSheet(ui: LintelUiState) = ActiveSheet.Connect(nearby = stagePeers(ui).isNotEmpty())

/** Brand mark on the start edge; four actions on the far edge, all with a name in sight. */
@Composable
internal fun TopBar(ui: LintelUiState, width: Dp, actions: LintelActions) {
    // Larger text needs more room: the name gives way first, never the last action.
    val room = width / LocalDensity.current.fontScale.coerceAtLeast(1f)
    val full = room >= LintelSize.BarLabels
    val more = morePeers(ui)
    fun text(key: String) = LintelStrings.get(ui.lang, key)
    val connect = if (more > 0) "${text("nav.connect")} \u2066+$more\u2069" else text("nav.connect")
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = LintelSpace.L, vertical = LintelSpace.S),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.heightIn(min = LintelSize.MinTarget),
        ) {
            LintelLogoMark()
            // On the narrowest phones the mark stands for the name.
            if (room >= NAME_FROM) BasicText(text("app.name"), style = LintelType.numeric(17.sp, LintelColors.Text))
        }
        Spacer(Modifier.weight(1f))
        NavItem(connect, connect, LintelIcons.Connect, full) { actions.openSheet(connectSheet(ui)) }
        NavItem(text("nav.receive"), text("nav.receive"), LintelIcons.Receive, full) {
            actions.openSheet(ActiveSheet.Receive)
        }
        NavItem(text("nav.history"), text("nav.history"), LintelIcons.History, full) {
            actions.openSheet(ActiveSheet.History)
        }
        // A device that is not here yet: straight to the QR code.
        NavItem(text("nav.add"), text("nav.add.short"), LintelIcons.Plus, full, LintelColors.Main) {
            actions.openSheet(ActiveSheet.Connect())
        }
    }
}

/** Label beside the icon with room for it, else a short one below. [name] is what is spoken. */
@Composable
private fun NavItem(
    name: String,
    short: String,
    icon: String,
    full: Boolean,
    tint: Color = LintelColors.TextDim,
    onClick: () -> Unit,
) {
    val area = Modifier
        .heightIn(min = LintelSize.MinTarget)
        .clickable(onClick = onClick)
        .clearAndSetSemantics {
            contentDescription = name
            role = Role.Button
            onClick { onClick(); true }
        }
    if (full) {
        Row(
            modifier = area.padding(horizontal = LintelSpace.M),
            horizontalArrangement = Arrangement.spacedBy(LintelSpace.S),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LintelIcon(icon, tint)
            BasicText(name, maxLines = 1, style = LintelType.body(color = LintelColors.TextDim))
        }
    } else {
        // Four must fit side by side, so these grow with the font scale only so far.
        val fit = MAX_LABEL_SCALE / LocalDensity.current.fontScale.coerceAtLeast(MAX_LABEL_SCALE)
        Column(
            modifier = area.widthIn(min = 56.dp).padding(horizontal = 2.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            LintelIcon(icon, tint)
            BasicText(short, maxLines = 1, style = LintelType.body(color = LintelColors.TextDim, size = (12f * fit).sp))
        }
    }
}

private val NAME_FROM = 356.dp
private const val MAX_LABEL_SCALE = 1.2f
