package online.ta13.lintel.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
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
    BackHandler(enabled = open) {
        if (ui.sheet is ActiveSheet.Share) actions.shareDiscard() else actions.closeSheet()
    }

    AnimatedVisibility(
        visible = open,
        enter = fadeIn(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)),
        exit = fadeOut(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)),
        modifier = modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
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
            val title = sheetTitle(ui.lang, ui.sheet)
            val shape = RoundedCornerShape(LintelRadius.Sheet)
            AnimatedVisibility(
                visible = open,
                enter = slideInVertically(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)) { it / 40 },
                exit = slideOutVertically(tween(LintelMotion.SHEET_MS, easing = LintelMotion.Ease)) { it / 40 },
            ) {
                val isPicker = ui.sheet is ActiveSheet.UnifiedPicker
                val scrollMod = if (isPicker) Modifier.fillMaxHeight(0.86f) else Modifier.verticalScroll(rememberScrollState())
                Column(
                    modifier = Modifier
                        .safeDrawingPadding()
                        .padding(horizontal = LintelSpace.L, vertical = LintelSpace.Xl)
                        .widthIn(max = 560.dp)
                        .fillMaxWidth()
                        .then(scrollMod)
                        .clip(shape)
                        .background(LintelColors.Canvas)
                        .border(LintelSize.EdgeWidth, LintelColors.Hairline, shape)
                        .drawWithContent {
                            drawContent()
                            drawRect(LitEdge, size = Size(size.width, 1.dp.toPx()))
                        }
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
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        BasicText(text = title, style = LintelType.sheetTitle(), modifier = Modifier.weight(1f))
                        IconButton(
                            icon = LintelIcons.Close,
                            contentDesc = LintelStrings.get(ui.lang, "close"),
                            onClick = {
                                if (ui.sheet is ActiveSheet.Share) actions.shareDiscard() else actions.closeSheet()
                            },
                        )
                    }

                    when (val sheet = ui.sheet) {
                        ActiveSheet.None -> Unit
                        is ActiveSheet.Connect -> ConnectSheetBody(ui, sheet, actions)
                        is ActiveSheet.Sas -> SasSheetBody(ui.lang, sheet.session, ui.receiveSettings, actions)
                        is ActiveSheet.Share -> ShareReviewBody(ui.lang, ui.peers, sheet.review, actions)
                        is ActiveSheet.Offer -> OfferSheetBody(ui.lang, sheet.offer, actions)
                        ActiveSheet.Receive -> ReceiveSheetBody(ui.lang, ui.receiveSettings, actions)
                        ActiveSheet.History -> HistorySheetBody(ui.lang, ui.historySummary)
                        ActiveSheet.StorageAccess -> StorageAccessSheetBody(ui.lang, actions)
                        ActiveSheet.UnifiedPicker -> UnifiedPickerSheetBody(ui.lang, ui.hasAllFilesAccess, actions, Modifier.weight(1f))
                        ActiveSheet.IdentityReset -> IdentityResetSheetBody(ui.lang, actions)
                    }
                }
            }
        }
    }
}

/**
 * SAS card (blueprint §1.6, decision U3):
 * Pre-Match: `XXX XXX` + transport ONLY (no peer name).
 * Post-Match: authenticated `HELLO.name` + Rename/Unpair; NEVER auto-sends held files.
 */
@Composable
private fun SasSheetBody(lang: LintelLang, session: SasSession, settings: ReceiveSettings, actions: LintelActions) {
    if (session.rejected) {
        BasicText(text = LintelStrings.get(lang, "sas.rejected"), style = LintelType.body(color = LintelColors.Danger))
        PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        return
    }
    if (session.mutualMatched && !session.authenticatedName.isNullOrBlank()) {
        BasicText(
            text = LintelFormat.own(session.authenticatedName),
            style = LintelType.headline(live = true, color = LintelColors.Ok),
        )
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
            SecondaryButton(LintelStrings.get(lang, "peer.rename"), Modifier.weight(1f)) {}
            SecondaryButton(
                LintelStrings.get(lang, "peer.unpair"),
                Modifier.weight(1f),
                borderColor = LintelColors.Danger,
                textColor = LintelColors.Danger,
            ) { actions.sasNoMatch() }
        }
        // Offered here too, and still off until it is accepted.
        ClipboardRow(lang, settings, actions)
        PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        return
    }

    val via = LintelStrings.get(lang, "route.via", "route" to LintelStrings.routeName(lang, session.transport))
    val expires = LintelStrings.get(lang, "sas.expires", "time" to LintelFormat.countdown(session.secondsLeft))
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = LintelSpace.M),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        BasicText(text = LintelFormat.sas(session.code), style = LintelType.sas(), maxLines = 1)
        BasicText(text = via, style = LintelType.body(color = LintelColors.TextDim))
        BasicText(text = expires, style = LintelType.small())
    }

    if (session.localMatched) {
        BasicText(text = LintelStrings.get(lang, "sas.waiting"), style = LintelType.body(color = LintelColors.Main))
    } else {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
            SecondaryButton(
                label = LintelStrings.get(lang, "sas.nomatch"),
                modifier = Modifier.weight(1f),
                onClick = actions::sasNoMatch,
            )
            SecondaryButton(
                label = LintelStrings.get(lang, "sas.match"),
                modifier = Modifier.weight(1f),
                borderColor = LintelColors.Main,
                textColor = LintelColors.OnMain,
                fillColor = LintelColors.Main,
                onClick = actions::sasMatch,
            )
        }
    }
}

/** The one lit line of the prototype's sheets, along their top edge. */
private val LitEdge = Brush.horizontalGradient(
    0.04f to Color.Transparent,
    0.30f to LintelColors.Main.copy(alpha = 0.2f),
    0.62f to Color(0xFFE0FFF6),
    0.96f to Color.Transparent,
)

private fun sheetTitle(lang: LintelLang, sheet: ActiveSheet): String = when (sheet) {
    ActiveSheet.None -> ""
    is ActiveSheet.Connect -> LintelStrings.get(lang, "connect.title")
    is ActiveSheet.Sas -> LintelStrings.get(lang, "sas.title")
    is ActiveSheet.Offer -> LintelStrings.get(lang, "offer.title", "name" to LintelFormat.own(sheet.offer.peerName))
    ActiveSheet.Receive -> LintelStrings.get(lang, "receive.title")
    ActiveSheet.History -> LintelStrings.get(lang, "history.title")
    ActiveSheet.StorageAccess -> LintelStrings.get(lang, "storage.title")
    ActiveSheet.UnifiedPicker -> LintelStrings.get(lang, "picker.title")
    ActiveSheet.IdentityReset -> LintelStrings.get(lang, "identity.title")
    is ActiveSheet.Share -> LintelStrings.get(lang, "share.review")
}
