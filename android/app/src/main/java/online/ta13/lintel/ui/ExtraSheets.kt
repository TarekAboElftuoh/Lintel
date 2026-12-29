package online.ta13.lintel.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

@Composable
internal fun OfferSheetBody(lang: LintelLang, offer: IncomingOffer, actions: LintelActions) {
    var policy by remember(offer) { mutableStateOf(offer.policy) }
    val summary = LintelStrings.get(
        lang,
        "offer.summary",
        "title" to LintelFormat.own(LintelFormat.ellipsizeMiddle(offer.title)),
        "count" to offer.fileCount.toString(),
        "size" to LintelFormat.bytes(offer.totalBytes),
    )
    BasicText(text = summary, style = LintelType.body(color = LintelColors.TextDim))

    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
        listOf(
            ConflictPolicy.KeepBoth to "offer.keepboth",
            ConflictPolicy.Skip to "offer.skip",
            ConflictPolicy.Replace to "offer.replace",
        ).forEach { (item, key) ->
            val selected = policy == item
            SecondaryButton(
                label = LintelStrings.get(lang, key),
                modifier = Modifier.weight(1f),
                borderColor = if (selected) LintelColors.Main else LintelColors.EdgeQuiet,
                fillColor = if (selected) LintelColors.Pick else LintelColors.Canvas,
                onClick = { policy = item },
            )
        }
    }

    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
        SecondaryButton(
            label = LintelStrings.get(lang, "offer.decline"),
            modifier = Modifier.weight(1f),
            onClick = actions::offerDecline,
        )
        SecondaryButton(
            label = LintelStrings.get(lang, "offer.accept"),
            modifier = Modifier.weight(1f),
            borderColor = LintelColors.Main,
            textColor = LintelColors.OnMain,
            fillColor = LintelColors.Main,
            onClick = { actions.offerAccept(policy) },
        )
    }
}

@Composable
internal fun ReceiveSheetBody(lang: LintelLang, settings: ReceiveSettings, actions: LintelActions) {
    ToggleRow(lang, "receive.trusted", LintelIcons.Shield, settings.autoTrusted) {
        actions.updateReceiveSettings(settings.copy(autoTrusted = !settings.autoTrusted))
    }
    ToggleRow(lang, "receive.background", LintelIcons.Bell, settings.background) {
        actions.updateReceiveSettings(settings.copy(background = !settings.background))
    }
    ToggleRow(lang, "receive.clipboard", LintelIcons.Clipboard, settings.clipboard) {
        actions.updateReceiveSettings(settings.copy(clipboard = !settings.clipboard))
    }
    ToggleRow(lang, "receive.skip", LintelIcons.CopyCheck, settings.skipExisting) {
        actions.updateReceiveSettings(settings.copy(skipExisting = !settings.skipExisting))
    }
    SheetRow(LintelIcons.Language, LintelStrings.get(lang, "lang.title"), hint = LintelStrings.get(lang, "lang.name")) {
        SecondaryButton(LintelStrings.get(lang, "lang.switch"), onClick = actions::toggleLang)
    }
}

@Composable
internal fun HistorySheetBody(lang: LintelLang, entries: List<String>) {
    if (entries.isEmpty()) {
        BasicText(text = LintelStrings.get(lang, "history.empty"), style = LintelType.body(color = LintelColors.TextDim))
    } else {
        entries.forEach { entry -> SheetRow(LintelIcons.Done, entry) }
    }
}

@Composable
internal fun TextInputSheetBody(lang: LintelLang, actions: LintelActions) {
    var draft by remember { mutableStateOf("") }
    val shape = RoundedCornerShape(LintelRadius.Control)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 140.dp)
            .clip(shape)
            .background(LintelColors.Well)
            .border(LintelSize.EdgeWidth, LintelColors.EdgeQuiet, shape)
            .padding(LintelSpace.L),
    ) {
        if (draft.isEmpty()) {
            BasicText(text = LintelStrings.get(lang, "text.placeholder"), style = LintelType.body(color = LintelColors.Unlit))
        }
        BasicTextField(
            value = draft,
            onValueChange = { draft = it },
            textStyle = LintelType.body(color = LintelColors.Text),
            cursorBrush = SolidColor(LintelColors.Main),
            modifier = Modifier.fillMaxWidth(),
        )
    }
    PrimaryButton(
        label = LintelStrings.get(lang, "text.add"),
        enabled = draft.isNotBlank(),
        onClick = {
            actions.addTextItem(draft.trim())
            actions.closeSheet()
        },
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
internal fun StorageAccessSheetBody(lang: LintelLang, actions: LintelActions) {
    BasicText(LintelStrings.get(lang, "storage.body"), style = LintelType.body(color = LintelColors.TextDim))
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(LintelSpace.S)) {
        SecondaryButton(LintelStrings.get(lang, "storage.later"), Modifier.weight(1f), onClick = actions::declineStoragePrompt)
        PrimaryButton(LintelStrings.get(lang, "storage.allow"), true, actions::requestAllFilesAccess, Modifier.weight(1f))
    }
}

@Composable
internal fun IdentityResetSheetBody(lang: LintelLang, actions: LintelActions) {
    BasicText(LintelStrings.get(lang, "identity.body"), style = LintelType.body(color = LintelColors.TextDim))
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(LintelSpace.S)) {
        SecondaryButton(LintelStrings.get(lang, "close"), Modifier.weight(1f), onClick = actions::closeSheet)
        SecondaryButton(
            LintelStrings.get(lang, "identity.reset"),
            Modifier.weight(1f),
            borderColor = LintelColors.Danger,
            textColor = LintelColors.Danger,
            onClick = actions::resetIdentity,
        )
    }
}

/** Icon, title, hint, and whatever sits at the far end, under a hairline. */
@Composable
private fun SheetRow(
    icon: String,
    label: String,
    modifier: Modifier = Modifier,
    hint: String = "",
    end: @Composable () -> Unit = {},
) {
    Column(modifier.fillMaxWidth()) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(LintelColors.Hairline))
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = LintelSize.MinTarget).padding(vertical = LintelSpace.M),
            horizontalArrangement = Arrangement.spacedBy(LintelSpace.L),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LintelIcon(icon, LintelColors.Main)
            Column(Modifier.weight(1f)) {
                BasicText(text = label, style = LintelType.body(weight = LintelFonts.Label))
                if (hint.isNotEmpty()) BasicText(text = hint, style = LintelType.small(weight = FontWeight.Normal))
            }
            end()
        }
    }
}

@Composable
private fun ToggleRow(lang: LintelLang, key: String, icon: String, checked: Boolean, onToggle: () -> Unit) {
    SheetRow(
        icon = icon,
        label = LintelStrings.get(lang, key),
        hint = LintelStrings.get(lang, "$key.hint"),
        modifier = Modifier.toggleable(value = checked, role = Role.Switch) { onToggle() },
    ) {
        val at by animateFloatAsState(
            targetValue = if (checked) 1f else 0f,
            animationSpec = tween(LintelMotion.PRESS_MS, easing = LintelMotion.Ease),
            label = "knob",
        )
        Box(
            modifier = Modifier
                .size(52.dp, 30.dp)
                .background(if (checked) LintelColors.Main else LintelColors.Track, CircleShape),
        ) {
            // `offset` follows the layout direction: on is towards the end edge.
            Box(
                Modifier
                    .offset { IntOffset((4.dp + 22.dp * at).roundToPx(), 4.dp.roundToPx()) }
                    .size(22.dp)
                    .background(if (checked) LintelColors.OnMain else LintelColors.Knob, CircleShape),
            )
        }
    }
}
