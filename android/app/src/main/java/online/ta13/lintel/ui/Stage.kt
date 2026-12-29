package online.ta13.lintel.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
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
import androidx.compose.ui.unit.sp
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

/** Devices, words and the speed, laid over the fibres that join them. */
@Composable
internal fun Stage(
    ui: LintelUiState,
    fibre: FibreState,
    wide: Boolean,
    screenWidth: Dp,
    aimedPeer: PeerDevice?,
    held: Boolean,
    actions: LintelActions,
    onPeerBounds: (String, Rect) -> Unit,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val peers = stagePeers(ui)
    val looks = nodeLooks(ui, aimedPeer, held)
    var bounds by remember { mutableStateOf(Rect.Zero) }
    val spec = StageSpec(
        left = bounds.left,
        top = bounds.top,
        width = bounds.width,
        height = bounds.height,
        screenWidth = with(density) { screenWidth.toPx() },
        density = density.density,
        tall = !wide,
        rtl = ui.lang.isRtl,
        live = ui.gathered,
        places = looks.size,
    )
    val quiet = { zone: Int, margin: Dp, r: Rect ->
        fibre.quiet(zone, r.left, r.top, r.right, r.bottom, with(density) { margin.toPx() })
    }
    val onWords: (Rect) -> Unit = { quiet(WORDS_ZONE, 110.dp, it) }
    // The figure stands among the strands, so its zone is a narrow one.
    val figure = Modifier.onGloballyPositioned { quiet(SPEED_ZONE, 40.dp, it.boundsInRoot()) }
    if (!ui.live) SideEffect { quiet(SPEED_ZONE, 0.dp, Rect.Zero) }
    LaunchedEffect(spec) { fibre.place(spec) }

    BoxWithConstraints(
        modifier.onGloballyPositioned { bounds = it.boundsInRoot() },
        // Nodes place themselves in absolute pixels.
        contentAlignment = AbsoluteAlignment.TopLeft,
    ) {
        val stageWidth = maxWidth
        val stageHeight = maxHeight
        val column = (stageWidth * 0.2f).coerceIn(150.dp, 232.dp)
        for (slot in 0 until FibreTether.PLACES) {
            val look = looks.getOrNull(slot)
            val peer = peers.getOrNull(slot)
            DeviceNode(
                look = look,
                slot = slot,
                fibre = fibre,
                tall = !wide,
                rtl = ui.lang.isRtl,
                textRoom = if (wide) column - 54.dp else if (looks.size == 1) stageWidth * 0.8f else stageWidth * FibreTargets.fan(looks.size) - 8.dp,
                onClick = {
                    when {
                        peer == null -> Unit
                        peer.paired -> actions.selectPeer(peer.id)
                        else -> actions.startPairing(peer.id)
                    }
                },
                onBounds = peer?.let { { rect -> onPeerBounds(it.id, rect) } },
            )
        }

        if (wide) {
            val inset = (stageWidth * 0.04f).coerceIn(20.dp, 56.dp)
            val big = if (ui.live) stageWidth.value * 0.026f else stageWidth.value * 0.054f
            val headline = big.coerceIn(if (ui.live) 22f else 28f, if (ui.live) 36f else 76f).sp
            Box(Modifier.fillMaxSize().padding(horizontal = inset, vertical = 8.dp)) {
                val room = stageWidth - column - inset - 60.dp
                StageWords(ui, aimedPeer, held, headline, room, onWords, Modifier.align(Alignment.TopStart))
                if (ui.live) {
                    val digits = minOf(stageWidth.value * 0.17f, stageHeight.value * 0.42f).coerceIn(72f, 248f)
                    SpeedFigure(ui, digits, figure.align(Alignment.BottomEnd))
                }
            }
        } else {
            // The speed sits on the far side from the words, right above them.
            Column(
                Modifier.fillMaxSize().padding(start = 20.dp, end = 20.dp, bottom = 8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.Bottom),
            ) {
                if (ui.live) SpeedFigure(ui, (stageWidth.value * 0.252f).coerceIn(72f, 104f), figure.align(Alignment.End))
                StageWords(ui, aimedPeer, held, null, stageWidth, onWords)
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
