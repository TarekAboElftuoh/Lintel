package online.ta13.lintel.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Items on one line, scrolling sideways. A long press lifts one towards a device. */
@Composable
internal fun TrayStrip(ui: LintelUiState, actions: LintelActions, drag: TrayDrag, modifier: Modifier = Modifier) {
    Row(modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(LintelSpace.L)) {
        ui.tray.forEach { item -> TrayChip(ui, item, actions, drag) }
    }
}

@Composable
private fun TrayChip(ui: LintelUiState, item: TrayItem, actions: LintelActions, drag: TrayDrag) {
    val lang = ui.lang
    val haptics = LocalHapticFeedback.current
    val current by rememberUpdatedState(drag)
    var origin by remember { mutableStateOf(Offset.Zero) }
    val name = LintelFormat.own(LintelFormat.ellipsizeMiddle(item.name))
    val sendTo = ui.peers.filter { it.paired }.map { peer ->
        CustomAccessibilityAction(
            label = LintelStrings.get(lang, "dock.send.to", "name" to peer.displayName(lang)),
            action = { actions.sendToPeer(peer.id); true },
        )
    }
    Row(
        modifier = Modifier
            .onGloballyPositioned { origin = it.positionInRoot() }
            .semantics { customActions = sendTo }
            .pointerInput(item.id) {
                detectDragGesturesAfterLongPress(
                    onDragStart = { offset ->
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        // Devices are hit-tested in root pixels, so lift from there.
                        current.start(item, origin + offset)
                    },
                    onDrag = { change, amount -> change.consume(); current.move(amount) },
                    onDragEnd = { current.end() },
                    onDragCancel = { current.cancel() },
                )
            },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(2.dp).height(32.dp).background(LintelColors.Main))
        LintelIcon(LintelIcons.item(item.name), LintelColors.Main, size = 18.dp)
        Column(Modifier.widthIn(max = 150.dp)) {
            BasicText(
                text = name,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = LintelType.body(weight = LintelFonts.Label, size = 14.sp),
            )
            BasicText(LintelFormat.bytes(item.sizeBytes), style = LintelType.small(weight = FontWeight.Normal, size = 12.sp))
        }
        IconButton(LintelIcons.Close, LintelStrings.get(lang, "tray.remove", "name" to name)) {
            actions.removeTrayItem(item.id)
        }
    }
}

/** One route: what it is, how it is doing, and its share of the bytes moving now. Paused, its name alone. */
@Composable
internal fun RouteCell(lang: LintelLang, route: RouteTelemetry, paused: Boolean, modifier: Modifier = Modifier) {
    val ink = when {
        route.severed -> LintelColors.Danger
        paused -> LintelColors.TextDim
        route.active -> LintelColors.Main
        else -> LintelColors.TextDim
    }
    // State is words as well as colour.
    val status = when {
        route.severed -> LintelStrings.get(lang, "route.severed")
        paused -> ""
        route.active -> LintelFormat.speedInline(route.speedMbps)
        route.spare -> LintelStrings.get(lang, "route.spare")
        else -> ""
    }
    val statusInk = if (route.active && !route.severed) LintelColors.Text else ink
    val share = if (route.active && !route.severed && !paused) (route.sharePermille / 1000f).coerceIn(0f, 1f) else 0f
    Column(
        modifier.padding(horizontal = 8.dp).semantics(mergeDescendants = true) {},
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            LintelIcon(LintelIcons.routes[route.kind.index], ink, size = 16.dp)
            BasicText(
                text = LintelStrings.routeName(lang, route.kind),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = LintelType.body(color = ink, weight = LintelFonts.Label, size = 13.sp),
            )
        }
        BasicText(status, maxLines = 1, style = LintelType.body(color = statusInk, size = 12.sp))
        val wide by animateFloatAsState(share, tween(LintelMotion.FADE_MS * 3 / 2, easing = LintelMotion.Ease), label = "share")
        Box(
            Modifier.padding(top = 4.dp).fillMaxWidth().height(2.dp).drawBehind {
                val long = size.width * wide
                drawRoundRect(LintelColors.Main, Offset((size.width - long) / 2f, 0f), Size(long, size.height), CornerRadius(size.height / 2f))
            },
        )
    }
}
