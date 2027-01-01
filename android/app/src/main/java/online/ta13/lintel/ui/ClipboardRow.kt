package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * Clipboard sync: off until the user has read what it does and said yes. A tap on
 * the switch only opens the question; turning it off asks nothing.
 */
@Composable
internal fun ClipboardRow(lang: LintelLang, settings: ReceiveSettings, actions: LintelActions, sees: Boolean = true) {
    var asking by remember { mutableStateOf(false) }
    val context = LocalContext.current
    fun set(on: Boolean) {
        asking = false
        actions.updateReceiveSettings(settings.copy(clipboard = on, screenshots = on))
        if (on && !ClipAccess.staysAwake(context)) ClipAccess.askAwake(context)
    }
    ToggleRow(LintelStrings.get(lang, "receive.clipboard"), LintelIcons.Clipboard, settings.clipboard) {
        if (settings.clipboard) set(false) else asking = !asking
    }
    if (settings.clipboard) {
        ClipAccessRows(lang)
        // Without access to files the pictures are not there to be sent.
        val hint = if (sees || !settings.screenshots) "receive.screenshots.hint" else "receive.screenshots.access"
        ToggleRow(LintelStrings.get(lang, "receive.screenshots"), LintelIcons.Photo, settings.screenshots, LintelStrings.get(lang, hint)) {
            if (settings.screenshots && !sees) actions.requestAllFilesAccess() else {
                actions.updateReceiveSettings(settings.copy(screenshots = !settings.screenshots))
            }
        }
    }
    if (asking && !settings.clipboard) {
        val shape = RoundedCornerShape(LintelRadius.Control)
        Column(
            Modifier
                .fillMaxWidth()
                .background(LintelColors.Pick, shape)
                .border(LintelSize.EdgeWidth, LintelColors.EdgeQuiet, shape)
                .padding(LintelSpace.L),
            verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
        ) {
            BasicText(LintelStrings.get(lang, "clip.ask"), style = LintelType.body(size = 13.sp))
            Row(horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
                PrimaryButton(LintelStrings.get(lang, "clip.on"), true, { set(true) })
                SecondaryButton(LintelStrings.get(lang, "clip.later")) { asking = false }
            }
        }
    }
}
