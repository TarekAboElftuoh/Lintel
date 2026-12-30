package online.ta13.lintel.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.fibre.RouteKind
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** One connected device: what it is linked by, and what can be done with it. */
@Composable
internal fun DeviceSheetBody(ui: LintelUiState, peerId: String, actions: LintelActions) {
    val peer = stagePeers(ui).firstOrNull { it.id == peerId }
    // It left while the sheet was open: nothing here is true any more.
    LaunchedEffect(peer == null) { if (peer == null) actions.closeSheet() }
    if (peer == null) return
    val lang = ui.lang
    Row(Modifier.fillMaxWidth().padding(bottom = LintelSpace.Xs)) {
        for (route in ui.routes) {
            val up = route.active || route.spare
            // Wi-Fi Direct is rare: it shows only when it is there.
            if (route.kind == RouteKind.DIRECT && !up) continue
            val name = LintelStrings.routeName(lang, route.kind)
            val state = LintelStrings.get(lang, if (up) "lane.up" else "lane.down")
            Column(
                Modifier.weight(1f).semantics(mergeDescendants = true) { contentDescription = "$name. $state" },
                verticalArrangement = Arrangement.spacedBy(4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                LintelIcon(LintelIcons.route(route.kind), if (up) LintelColors.Main else LintelColors.Edge, size = 24.dp)
                BasicText(name, style = LintelType.body(color = if (up) LintelColors.Text else LintelColors.Unlit, size = 12.sp))
            }
        }
    }
    val waiting = ui.tray.isNotEmpty()
    PrimaryButton(
        label = if (waiting) LintelStrings.get(lang, "dock.send", "size" to LintelFormat.bytes(ui.trayBytes)) else LintelStrings.get(lang, "device.send"),
        enabled = true,
        onClick = {
            actions.closeSheet()
            if (waiting) actions.sendTray() else actions.openUnifiedPicker()
        },
        modifier = Modifier.fillMaxWidth(),
        icon = LintelIcons.Send,
    )
    Column {
        ClipboardRow(lang, ui.receiveSettings, actions)
        Hairline()
        PeerRow(lang, peer.id, peer.authenticatedName.orEmpty(), actions, onUnpair = { actions.unpairPeer(peer.id) }.takeIf { canUnpair(ui, peer) })
    }
}
