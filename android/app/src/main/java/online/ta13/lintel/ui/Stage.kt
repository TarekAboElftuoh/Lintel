package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.fibre.FibreTargets
import online.ta13.lintel.ui.fibre.FibreTether
import online.ta13.lintel.ui.fibre.StageSpec
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelType

/** Quiet zones of the fibres: the words, the speed, then one for each device's name. */
private const val WORDS_ZONE = 0
private const val SPEED_ZONE = 1
internal const val NAME_ZONE = 2

/**
 * One centre axis on every screen: the devices, the speed, then the words, laid
 * over fibres that come to a device from all sides.
 */
@Composable
internal fun Stage(
    ui: LintelUiState,
    fibre: FibreState,
    screenWidth: Dp,
    aimedPeer: PeerDevice?,
    actions: LintelActions,
    onPeerBounds: (String, Rect) -> Unit,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val peers = stagePeers(ui)
    val looks = nodeLooks(ui, aimedPeer)
    // No name shows while a matched code locks in, behind the sheet either.
    val namesHeld = codeLocksIn((ui.sheet as? ActiveSheet.Sas)?.session)
    // No speed before the first byte, nor after the last one.
    val fast = ui.live && ui.phase != TransferPhase.Waiting && ui.phase != TransferPhase.Verifying
    var bounds by remember { mutableStateOf(Rect.Zero) }
    var floor by remember { mutableFloatStateOf(0f) }
    val spec = StageSpec(
        left = bounds.left,
        top = bounds.top,
        width = bounds.width,
        height = bounds.height,
        screenWidth = with(density) { screenWidth.toPx() },
        floor = floor,
        density = density.density,
        rtl = ui.lang.isRtl,
        gathered = ui.gathered,
        places = looks.size,
    )
    val quiet = { zone: Int, margin: Dp, r: Rect ->
        fibre.quiet(zone, r.left, r.top, r.right, r.bottom, with(density) { margin.toPx() })
    }
    if (!fast) SideEffect { quiet(SPEED_ZONE, 0.dp, Rect.Zero) }
    LaunchedEffect(spec) { if (floor > 0f) fibre.place(spec) }

    BoxWithConstraints(
        modifier.onGloballyPositioned { bounds = it.boundsInRoot() },
        // Nodes place themselves in absolute pixels.
        contentAlignment = AbsoluteAlignment.TopLeft,
    ) {
        val stageWidth = maxWidth
        val stageHeight = maxHeight
        for (slot in 0 until FibreTether.PLACES) {
            val peer = peers.getOrNull(slot)
            DeviceNode(
                look = looks.getOrNull(slot),
                slot = slot,
                namesHeld = namesHeld,
                fibre = fibre,
                textRoom = if (looks.size < 2) stageWidth * 0.8f else FibreTargets.step(looks.size, stageWidth.value, 1f).dp - 8.dp,
                onClick = {
                    if (peer != null) {
                        actions.selectPeer(peer.id)
                        actions.openSheet(ActiveSheet.Device(peer.id))
                    }
                },
                onBounds = peer?.let { { rect -> onPeerBounds(it.id, rect) } },
            )
        }
        Column(
            Modifier.fillMaxSize().padding(start = 24.dp, end = 24.dp, bottom = 6.dp),
            verticalArrangement = Arrangement.Bottom,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(
                Modifier.onGloballyPositioned { floor = it.boundsInRoot().top },
                verticalArrangement = Arrangement.spacedBy(8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (fast) {
                    val digits = minOf(stageWidth.value * 0.21f, stageHeight.value * 0.24f).coerceIn(48f, 104f)
                    SpeedFigure(ui, digits, Modifier.onGloballyPositioned { quiet(SPEED_ZONE, 44.dp, it.boundsInRoot()) })
                }
                StageWords(ui, Modifier.onGloballyPositioned { quiet(WORDS_ZONE, 64.dp, it.boundsInRoot()) })
            }
        }
    }
}

/** What the finger carries: a flat chip of light, 30 dp above it. */
@Composable
internal fun DragGhost(item: TrayItem, at: Offset) {
    val lift = with(LocalDensity.current) { (LintelSize.GhostLift + 44.dp).toPx() }
    LeftToRight {
        Row(
            modifier = Modifier
                .offset { IntOffset((at.x - 80.dp.toPx()).roundToInt(), (at.y - lift).roundToInt()) }
                .background(LintelColors.Main, RoundedCornerShape(LintelRadius.Control))
                .padding(horizontal = 18.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LintelIcon(LintelIcons.item(item.name), LintelColors.OnMain)
            BasicText(
                text = LintelFormat.own(LintelFormat.ellipsizeMiddle(item.name, 20)),
                style = LintelType.body(color = LintelColors.OnMain, weight = LintelFonts.Label),
            )
        }
    }
}
