package online.ta13.lintel.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** Devices actively connected or discovered right now; offline stored peers stay off the stage. */
internal fun stagePeers(ui: LintelUiState): List<PeerDevice> {
    val active = ui.peers.filter { it.online || !it.paired }
    val chosen = active.indexOfFirst { it.id == ui.selectedPeerId }
    val first = active.take(MAX_VISIBLE_PEERS)
    return if (chosen >= MAX_VISIBLE_PEERS) first.dropLast(1) + active[chosen] else first
}

/** Everything one node shows. */
internal class NodeLook(
    val title: String,
    val hint: String,
    val icon: String,
    val chosen: Boolean,
    val aimed: Boolean = false,
    val held: Boolean = false,
    val visible: Boolean = true,
    val clickable: Boolean = true,
)

/**
 * One place on the stage: a 52 dp circle that a fibre bundle ends in. On a
 * phone the name sits above it, on a wide screen beside it. It is placed from
 * [FibreState] in the placement phase, so it moves with its strands.
 */
@Composable
internal fun DeviceNode(
    look: NodeLook,
    slot: Int,
    fibre: FibreState,
    tall: Boolean,
    rtl: Boolean,
    textRoom: Dp,
    onClick: () -> Unit,
    onBounds: ((Rect) -> Unit)? = null,
) {
    val alpha by animateFloatAsState(if (look.visible) 1f else 0f, tween(LintelMotion.FADE_MS), label = "node")
    val place = Modifier
        .layout { measurable, constraints ->
            val item = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
            layout(item.width, item.height) {
                fibre.frame
                val spec = fibre.spec ?: return@layout
                val x = fibre.endX[slot] - spec.left
                val y = fibre.endY[slot] - spec.top
                val reach = 36.dp.toPx()
                val left = if (tall) x - item.width / 2f else if (rtl) x - item.width + reach else x - reach
                item.place(left.roundToInt(), (if (tall) y - item.height else y - item.height / 2f).roundToInt())
            }
        }
        .graphicsLayer { this.alpha = alpha }
        .onGloballyPositioned { if (look.visible) onBounds?.invoke(it.boundsInRoot()) }
        .semantics(mergeDescendants = true) {
            selected = look.chosen
            contentDescription = "${look.title}, ${look.hint}"
            if (!look.visible) hideFromAccessibility()
        }
        .clickable(enabled = look.visible && look.clickable, role = Role.Button, onClick = onClick)

    if (tall) {
        Column(
            place.width(88.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val name = LintelType.body(weight = LintelFonts.Label, size = 14.sp)
            NodeText(look.title, name.copy(textAlign = TextAlign.Center))
            NodeCircle(look)
        }
    } else {
        Row(
            place.padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            NodeCircle(look)
            Column(Modifier.widthIn(max = textRoom)) {
                NodeText(look.title, LintelType.body(weight = LintelFonts.Label))
                NodeText(look.hint, LintelType.small(weight = FontWeight.Normal))
            }
        }
    }
}

@Composable
private fun NodeText(text: String, style: TextStyle) {
    BasicText(text = text, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)
}

@Composable
private fun NodeCircle(look: NodeLook) {
    val filled = look.aimed || (look.chosen && !look.held)
    val spec = tween<Color>(LintelMotion.AIM_MS, easing = LintelMotion.Ease)
    val fill by animateColorAsState(if (filled) LintelColors.Main else LintelColors.Canvas, spec, label = "fill")
    val edge by animateColorAsState(if (filled || look.held) LintelColors.Main else LintelColors.Edge, spec, label = "edge")
    val scale by animateFloatAsState(
        targetValue = if (look.aimed) LintelMotion.AIM_SCALE else 1f,
        animationSpec = tween(LintelMotion.AIM_MS, easing = LintelMotion.Ease),
        label = "aimScale",
    )
    Box(
        modifier = Modifier
            .size(LintelSize.Node)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .background(fill, CircleShape)
            .border(LintelSize.EdgeWidth, edge, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        val tint = if (filled) LintelColors.OnMain else if (look.held) LintelColors.Main else LintelColors.TextDim
        LintelIcon(look.icon, tint, size = 24.dp)
    }
}

/** What each of the four places shows right now. */
internal fun nodeLooks(ui: LintelUiState, aimed: PeerDevice?, held: Boolean): List<NodeLook> {
    val peers = stagePeers(ui)
    val gathered = ui.gathered
    val peerSlot = peers.indexOfFirst { it.id == ui.selectedPeerId }
    // The transfer's device is not the chosen one: show its own name alone,
    // never another device's.
    val chosenName = ui.selectedPeer?.authenticatedName
    if (gathered && (peerSlot < 0 || (ui.activePeerName != null && ui.activePeerName != chosenName))) {
        val name = ui.activePeerName?.let(LintelFormat::own).orEmpty()
        return listOf(NodeLook(name, "", LintelIcons.Nearby, chosen = true, clickable = false))
    }
    val looks = peers.mapIndexed { slot, peer ->
        val route = "route" to LintelStrings.routeName(ui.lang, peer.transport)
        val running = gathered && slot == peerSlot
        val name = ui.activePeerName?.takeIf { running }?.let(LintelFormat::own) ?: peer.displayName(ui.lang)
        NodeLook(
            title = name,
            hint = LintelStrings.get(ui.lang, if (peer.paired) "device.trusted" else "device.first", route),
            icon = LintelIcons.device(peer.paired),
            chosen = running || (!gathered && peer.online && peer.id == ui.selectedPeerId),
            aimed = peer.id == aimed?.id,
            held = held,
            visible = !gathered || running,
            clickable = !gathered,
        )
    }
    val more = ui.peers.size - MAX_VISIBLE_PEERS
    val add = NodeLook(
        title = LintelStrings.get(ui.lang, if (more > 0) "device.rest" else "device.new"),
        hint = if (more > 0) "\u2066+$more\u2069" else LintelStrings.get(ui.lang, "device.new.hint"),
        icon = LintelIcons.Plus,
        chosen = false,
        held = held,
        visible = !gathered,
        clickable = !gathered,
    )
    return looks + add
}

private const val MAX_VISIBLE_PEERS = 3
