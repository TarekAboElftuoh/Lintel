package online.ta13.lintel.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * In-window overlay sheet host (blueprint §3.1).
 * NEVER uses `Dialog` or `Popup` so `window.decorView.filterTouchesWhenObscured` stays active.
 */
@Composable
fun InWindowSheetHost(
    ui: LintelUiState,
    actions: LintelActions,
    modifier: Modifier = Modifier,
) {
    val open = ui.sheet != ActiveSheet.None
    val lockingNow = codeLocksIn((ui.sheet as? ActiveSheet.Sas)?.session)
    BackHandler(enabled = open) {
        // The code locks in first: there is no way out of it on any platform.
        if (lockingNow) return@BackHandler
        if (ui.sheet is ActiveSheet.Share) actions.shareDiscard() else actions.closeSheet()
    }

    // A sheet that closes keeps what it showed while it fades, and takes no more taps.
    val last = remember { mutableStateOf(ui.sheet) }
    SideEffect { if (open) last.value = ui.sheet }
    val shown = if (open) ui.sheet else last.value

    AnimatedVisibility(
        visible = open,
        enter = fadeIn(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)),
        exit = fadeOut(tween(LintelMotion.SHEET_EXIT_MS, easing = LintelMotion.Ease)),
        modifier = modifier.fillMaxSize(),
    ) {
        // Nothing of it, a code least of all, outlives the fade.
        DisposableEffect(Unit) { onDispose { last.value = ActiveSheet.None } }
        Box(
            modifier = Modifier
                .fillMaxSize()
                .then(if (open) Modifier else Modifier.pointerInput(Unit) { swallowTouches() })
                .background(LintelColors.Canvas.copy(alpha = 0.72f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {
                        if (ui.sheet !is ActiveSheet.Sas && ui.sheet !is ActiveSheet.Share) {
                            actions.closeSheet()
                        }
                    },
                ),
            contentAlignment = Alignment.Center,
        ) {
            val sas = (shown as? ActiveSheet.Sas)?.session
            val locking = codeLocksIn(sas)
            val title = sheetTitle(ui, shown)
            val shape = RoundedCornerShape(LintelRadius.Sheet)
            val isPicker = shown is ActiveSheet.UnifiedPicker
            val scrollMod = if (isPicker) Modifier.fillMaxHeight(0.86f) else Modifier
            val (rise, sink) = with(LocalDensity.current) { LintelMotion.SheetTravel.roundToPx() to LintelMotion.SheetExitTravel.roundToPx() }
            // One sheet after another: the dimming stays, and the new one comes up as the first did.
            key(shown::class) {
                val follows = remember { transition.currentState == EnterExitState.Visible }
                Column(
                    modifier = Modifier
                        .animateEnterExit(
                            enter = slideInVertically(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)) { rise },
                            exit = slideOutVertically(tween(LintelMotion.SHEET_EXIT_MS, easing = LintelMotion.Ease)) { sink },
                        )
                        .appears(wanted = follows, LintelMotion.SHEET_MS, LintelMotion.SheetTravel)
                        .safeDrawingPadding()
                        .padding(horizontal = LintelSpace.L, vertical = LintelSpace.Xl)
                        .widthIn(max = 560.dp)
                        .fillMaxWidth()
                        .then(scrollMod)
                        .clip(shape)
                        .background(LintelColors.Canvas)
                        // Outside the border, which would paint over the line.
                        .drawWithContent {
                            drawContent()
                            drawRect(LitEdge, size = Size(size.width, 1.dp.toPx()))
                        }
                        .border(LintelSize.EdgeWidth, LintelColors.Hairline, shape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        )
                        .semantics { paneTitle = title }
                        .padding(LintelSpace.L),
                    verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth().heightIn(min = LintelSize.MinTarget),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        BasicText(text = title, style = LintelType.sheetTitle(), modifier = Modifier.weight(1f))
                        // Here, above the list: it is reached without scrolling to the end.
                        if (shown == ActiveSheet.History && ui.history.isNotEmpty()) {
                            ArmButton(LintelStrings.get(ui.lang, "history.clear"), LintelStrings.get(ui.lang, "sure"), onConfirm = actions::clearHistory)
                        }
                        // The cross, not its target, lines up with the edge below it. A code has two answers only.
                        if (!locking && sas?.comparing != true) Box(Modifier.offset(x = 14.dp)) {
                            IconButton(
                                icon = LintelIcons.Close,
                                contentDesc = LintelStrings.get(ui.lang, "close"),
                                onClick = {
                                    if (ui.sheet is ActiveSheet.Share) actions.shareDiscard() else actions.closeSheet()
                                },
                            )
                        }
                    }

                    // The title and the way out stay while what is under them scrolls.
                    val body = if (isPicker) Modifier.weight(1f) else Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())
                    Column(body, verticalArrangement = Arrangement.spacedBy(LintelSpace.M)) { when (val sheet = shown) {
                        ActiveSheet.None -> Unit
                        is ActiveSheet.Connect -> ConnectSheetBody(ui, sheet, actions)
                        is ActiveSheet.Sas -> SasSheetBody(ui.lang, sheet.session, locking, ui.receiveSettings, actions)
                        is ActiveSheet.Share -> ShareReviewBody(ui.lang, ui.peers, sheet.review, actions)
                        is ActiveSheet.Offer -> OfferSheetBody(ui.lang, sheet.offer, actions)
                        ActiveSheet.Settings -> SettingsSheetBody(ui, actions)
                        is ActiveSheet.Device -> DeviceSheetBody(ui, sheet.peerId, actions)
                        ActiveSheet.History -> HistorySheetBody(ui.lang, ui.history, actions)
                        ActiveSheet.StorageAccess -> StorageAccessSheetBody(ui.lang, actions)
                        ActiveSheet.UnifiedPicker -> UnifiedPickerSheetBody(ui.lang, ui.hasAllFilesAccess, actions, Modifier.weight(1f))
                        ActiveSheet.IdentityReset -> IdentityResetSheetBody(ui.lang, actions)
                        ActiveSheet.PairAsk -> PairAskSheetBody(ui.lang, actions)
                    } }
                }
            }
        }
    }
}

/** Eats every touch before a control sees it. */
private suspend fun PointerInputScope.swallowTouches() = awaitPointerEventScope {
    while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
}

/** The one lit line of the prototype's sheets, along their top edge. */
private val LitEdge = Brush.horizontalGradient(
    0.04f to Color.Transparent,
    0.30f to LintelColors.Main.copy(alpha = 0.2f),
    0.62f to LintelColors.Glint,
    0.96f to Color.Transparent,
)

private fun sheetTitle(ui: LintelUiState, sheet: ActiveSheet, lang: LintelLang = ui.lang): String = when (sheet) {
    ActiveSheet.None -> ""
    is ActiveSheet.Connect -> LintelStrings.get(lang, "connect.title")
    is ActiveSheet.Sas -> LintelStrings.get(lang, if (sheet.session.mutualMatched) "sas.done" else "sas.title")
    is ActiveSheet.Offer -> LintelStrings.get(lang, "offer.title", "name" to LintelFormat.own(sheet.offer.peerName))
    ActiveSheet.Settings -> LintelStrings.get(lang, "settings.title")
    is ActiveSheet.Device -> ui.peers.firstOrNull { it.id == sheet.peerId }?.displayName(lang).orEmpty()
    ActiveSheet.History -> LintelStrings.get(lang, "history.title")
    ActiveSheet.StorageAccess -> LintelStrings.get(lang, "storage.title")
    ActiveSheet.UnifiedPicker -> LintelStrings.get(lang, "picker.title")
    ActiveSheet.IdentityReset -> LintelStrings.get(lang, "identity.title")
    ActiveSheet.PairAsk -> LintelStrings.get(lang, "pair.ask")
    is ActiveSheet.Share -> LintelStrings.get(lang, "share.review")
}
