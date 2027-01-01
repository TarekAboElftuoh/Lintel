package online.ta13.lintel.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Devices to choose or to pair first; with none, the ways to connect. */
internal fun connectSheet(ui: LintelUiState) =
    ActiveSheet.Connect(nearby = stagePeers(ui).isNotEmpty() || unpairedPeers(ui).isNotEmpty())

/** The name at the start, the three places to go at the end. The rest is the fibres'. */
@Composable
internal fun TopBar(ui: LintelUiState, actions: LintelActions) {
    val more = morePeers(ui)
    fun text(key: String) = LintelStrings.get(ui.lang, key)
    val connect = if (more > 0) "${text("nav.connect")} \u2066+$more\u2069" else text("nav.connect")
    // Lit while a device that is not paired yet is near.
    val connectInk = if (unpairedPeers(ui).isEmpty()) LintelColors.TextDim else LintelColors.Main
    Row(
        modifier = Modifier.fillMaxWidth().padding(start = LintelSpace.L, end = LintelSpace.Xs, top = LintelSpace.Xs),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // The name is a Latin word: one fixed lockup, the same in both languages.
        LeftToRight {
            Row(horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
                LintelLogoMark(Modifier.size(22.dp))
                BasicText(text("app.name"), maxLines = 1, style = LintelType.numeric(20.sp, LintelColors.Text))
            }
        }
        Spacer(Modifier.weight(1f))
        NavIcon(LintelIcons.Connect, connect, connectInk) { actions.openSheet(connectSheet(ui)) }
        NavIcon(LintelIcons.History, text("nav.history")) { actions.openSheet(ActiveSheet.History) }
        NavIcon(LintelIcons.Settings, text("nav.settings")) { actions.openSheet(ActiveSheet.Settings) }
    }
}

/** An icon alone; [name] is what is spoken, and shown on a long press by the system. */
@Composable
private fun NavIcon(icon: String, name: String, tint: Color = LintelColors.TextDim, onClick: () -> Unit) {
    Box(
        Modifier
            .size(LintelSize.MinTarget)
            .semantics { contentDescription = name }
            .tap(to = LintelMotion.PRESS_SCALE_ICON, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { LintelIcon(icon, tint, size = 22.dp) }
}
