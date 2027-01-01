package online.ta13.lintel.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import online.ta13.lintel.net.OwnNetwork
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Three devices, or an icon with two lines and a button. */
private val TOP_HEIGHT = 200.dp

private class Way(val key: String, val icon: String)

private val Ways = listOf(
    Way("connect.nearby", LintelIcons.Nearby),
    Way("connect.qr", LintelIcons.Qr),
    Way("connect.code", LintelIcons.Code),
    Way("connect.usb", LintelIcons.Usb),
    Way("connect.norouter", LintelIcons.Direct),
    Way("connect.browser", LintelIcons.Browser),
)

/** The chosen way on top, ready to use; the six ways under it. */
@Composable
internal fun ConnectSheetBody(ui: LintelUiState, sheet: ActiveSheet.Connect, actions: LintelActions) {
    val lang = ui.lang
    var chosen by remember { mutableIntStateOf(if (sheet.nearby) 0 else 1) }
    val listed = when (Ways[chosen].key) {
        "connect.nearby" -> stagePeers(ui) + unpairedPeers(ui)
        "connect.code" -> unpairedPeers(ui)
        else -> emptyList()
    }
    // Always as tall: devices come and go, and a way must not move from under a finger.
    Column(
        modifier = Modifier.fillMaxWidth().height(TOP_HEIGHT).verticalScroll(rememberScrollState()).heightIn(min = TOP_HEIGHT),
        verticalArrangement = Arrangement.spacedBy(LintelSpace.M, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        val way = Ways[chosen]
        val context = LocalContext.current
        val cable = rememberCable()
        if (listed.isEmpty()) LintelIcon(way.icon, LintelColors.Main, size = 48.dp)
        // With a device already listed, the row itself says what to do.
        if (way.key != "connect.nearby" || listed.isEmpty()) {
            val how = when {
                way.key == "connect.usb" -> "connect.usb.${cable.name.lowercase()}"
                sheet.unread && (way.key == "connect.qr" || way.key == "connect.norouter") -> "qr.unread"
                else -> "${way.key}.how"
            }
            BasicText(
                text = LintelStrings.get(lang, how),
                style = LintelType.body(color = if (how == "qr.unread") LintelColors.Warn else LintelColors.TextDim).copy(textAlign = TextAlign.Center),
            )
        }
        when (way.key) {
            "connect.qr" -> PrimaryButton(LintelStrings.get(lang, "qr.scan"), true, actions::scanQr)
            "connect.usb" -> if (cable == Cable.Idle) {
                PrimaryButton(LintelStrings.get(lang, "connect.usb.open"), true, { openTethering(context) })
            }
            "connect.norouter" -> {
                // Asked where it is needed. A no still scans: the code has addresses too.
                val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { actions.scanQr() }
                PrimaryButton(LintelStrings.get(lang, "qr.scan"), true, {
                    if (OwnNetwork.permitted(context)) actions.scanQr() else ask.launch(OwnNetwork.PERMISSION)
                })
            }
            "connect.nearby", "connect.code" -> listed.forEachIndexed { index, peer ->
                // Two that look the same are told apart by their number.
                val twins = listed.count { !it.paired && it.transport == peer.transport } > 1 && !peer.paired
                SecondaryButton(
                    label = peer.displayName(lang) + if (twins) " " + LintelFormat.ltr("${index + 1}") else "",
                    modifier = Modifier.fillMaxWidth(),
                    icon = LintelIcons.device(peer.paired),
                ) {
                    if (peer.paired) {
                        actions.selectPeer(peer.id)
                        actions.closeSheet()
                    } else {
                        actions.startPairing(peer.id)
                    }
                }
            }
        }
    }
    Column {
        Ways.forEachIndexed { index, way ->
            val on = index == chosen
            val shape = RoundedCornerShape(LintelRadius.Control)
            val touch = remember { MutableInteractionSource() }
            Row(
                modifier = Modifier
                    .gives(pressScale(touch))
                    .fillMaxWidth()
                    .heightIn(min = LintelSize.MinTarget)
                    .clip(shape)
                    .background(if (on) LintelColors.Pick else LintelColors.Canvas)
                    .selectable(selected = on, interactionSource = touch, indication = null, role = Role.RadioButton) { chosen = index }
                    .padding(horizontal = LintelSpace.M),
                horizontalArrangement = Arrangement.spacedBy(LintelSpace.M),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LintelIcon(way.icon, if (on) LintelColors.Main else LintelColors.TextDim)
                BasicText(
                    text = LintelStrings.get(lang, way.key),
                    style = LintelType.body(color = if (on) LintelColors.Text else LintelColors.TextDim, weight = if (on) LintelFonts.Label else FontWeight.Normal),
                )
            }
        }
    }
    if (sheet.showCheck) {
        BasicText(text = LintelStrings.get(lang, "check.title"), style = LintelType.body(color = LintelColors.Warn))
        listOf("check.guest", "check.firewall", "check.vpn", "check.permission").forEach { key ->
            BasicText(text = LintelStrings.get(lang, key), style = LintelType.small(weight = FontWeight.Normal))
        }
    }
}

/** Share Sheet explicit-send review: never preselects a peer, never auto-sends (blueprint §3.3). */
@Composable
internal fun ShareReviewBody(
    lang: LintelLang,
    peers: List<PeerDevice>,
    review: ShareReview,
    actions: LintelActions,
) {
    val summary = "${LintelStrings.get(lang, "share.count", "count" to review.count.toString())} · ${
        LintelFormat.bytes(review.totalBytes)
    }"
    BasicText(text = summary, style = LintelType.body(color = LintelColors.TextDim))
    review.previewNames.take(3).forEach { name ->
        BasicText(
            text = LintelFormat.own(LintelFormat.ellipsizeMiddle(name)),
            style = LintelType.small(color = LintelColors.Text),
        )
    }

    val pairedPeers = peers.filter { it.paired }
    if (pairedPeers.isEmpty()) {
        BasicText(text = LintelStrings.get(lang, "connect.nearby.how"), style = LintelType.small())
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
            pairedPeers.forEach { peer ->
                val selected = peer.id == review.selectedPeerId
                SecondaryButton(
                    label = peer.displayName(lang),
                    modifier = Modifier.fillMaxWidth(),
                    borderColor = if (selected) LintelColors.Main else LintelColors.EdgeQuiet,
                    fillColor = if (selected) LintelColors.Pick else LintelColors.Well,
                    onClick = { actions.shareSelectPeer(peer.id) },
                )
            }
        }
    }

    val chosen = pairedPeers.firstOrNull { it.id == review.selectedPeerId }
    val sendLabel = if (chosen != null) {
        LintelStrings.get(lang, "dock.send.to", "name" to chosen.displayName(lang))
    } else {
        LintelStrings.get(lang, "share.pick")
    }
    PrimaryButton(
        label = sendLabel,
        enabled = chosen != null && !review.confirmed,
        onClick = { chosen?.let { actions.shareConfirm(it.id) } },
        modifier = Modifier.fillMaxWidth(),
    )
    SecondaryButton(
        label = LintelStrings.get(lang, "share.discard"),
        modifier = Modifier.fillMaxWidth(),
        onClick = actions::shareDiscard,
    )
}
