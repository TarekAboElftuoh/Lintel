package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** No moment to restart the app. */
private val RUNNING = setOf(
    TransferPhase.Pairing, TransferPhase.Waiting, TransferPhase.Active, TransferPhase.Degraded,
    TransferPhase.Stalled, TransferPhase.Verifying,
)

/** Everything that is set once and then forgotten, in one place. */
@Composable
internal fun SettingsSheetBody(ui: LintelUiState, actions: LintelActions) {
    val lang = ui.lang
    val settings = ui.receiveSettings
    fun text(key: String) = LintelStrings.get(lang, key)
    Column {
        ToggleRow(text("receive.trusted"), LintelIcons.Shield, settings.autoAccept) {
            actions.updateReceiveSettings(settings.copy(autoAccept = !settings.autoAccept))
        }
        ToggleRow(text("receive.skip"), LintelIcons.CopyCheck, settings.skipExisting) {
            actions.updateReceiveSettings(settings.copy(skipExisting = !settings.skipExisting))
        }
        SheetRow(LintelIcons.Folder, text("settings.folder"), hint = LintelFormat.ltr(ui.folder)) {
            if (ui.folder != DEFAULT_FOLDER) IconButton(LintelIcons.History, text("settings.folder.reset"), actions::resetFolder)
            SecondaryButton(text("settings.folder.change"), onClick = actions::pickFolderForReceived)
        }
        ClipboardRow(lang, settings, actions, ui.hasAllFilesAccess)
        ToggleRow(text("receive.background"), LintelIcons.Bell, settings.background, text("receive.background.hint")) {
            actions.updateReceiveSettings(settings.copy(background = !settings.background))
        }
        SheetRow(LintelIcons.Language, text("lang.title")) {
            // Each language by its own name, in one fixed order.
            LeftToRight { Row { for ((of, name) in LANGUAGES) Pick(name, lang == of) { actions.setLang(of) } } }
        }
        UpdateRow(lang, busy = ui.phase in RUNNING)
        // Every paired device can be named and let go, also one that is away.
        ui.peers.filter { it.paired }.forEach { peer ->
            // An armed button must not pass to the next device when one is gone.
            key(peer.id) {
                Hairline()
                PeerRow(lang, peer.id, peer.authenticatedName.orEmpty(), actions, onUnpair = { actions.unpairPeer(peer.id) }.takeIf { canUnpair(ui, peer) })
            }
        }
        Hairline()
        Row(
            Modifier.fillMaxWidth().padding(top = LintelSpace.S),
            horizontalArrangement = Arrangement.Center,
        ) { Signature() }
    }
}

@Composable
private fun Pick(name: String, on: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(LintelRadius.Chip)
    val touch = remember { MutableInteractionSource() }
    Box(
        Modifier
            .gives(pressScale(touch))
            .clip(shape)
            .background(if (on) LintelColors.Track else LintelColors.Canvas)
            .selectable(selected = on, interactionSource = touch, indication = null, role = Role.RadioButton, onClick = onClick)
            .heightIn(min = LintelSize.MinTarget)
            .widthIn(min = 72.dp)
            .padding(horizontal = LintelSpace.S),
        contentAlignment = Alignment.Center,
    ) {
        BasicText(name, style = LintelType.body(color = if (on) LintelColors.Main else LintelColors.TextDim, weight = if (on) LintelFonts.Label else FontWeight.Normal, size = 14.sp))
    }
}

private val LANGUAGES = listOf(LintelLang.EN to "English", LintelLang.AR to "العربية")
private const val DEFAULT_FOLDER = "Lintel"
