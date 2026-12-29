package online.ta13.lintel.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * SAS card (blueprint §1.6, decision U3):
 * Pre-Match: `XXX XXX` + transport ONLY (no peer name).
 * Post-Match: authenticated `HELLO.name` + Rename/Unpair; NEVER auto-sends held files.
 */
@Composable
internal fun SasSheetBody(lang: LintelLang, session: SasSession, settings: ReceiveSettings, actions: LintelActions) {
    if (session.rejected) {
        BasicText(text = LintelStrings.get(lang, "sas.rejected"), style = LintelType.body(color = LintelColors.Danger))
        PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        return
    }
    if (session.mutualMatched && !session.authenticatedName.isNullOrBlank()) {
        PeerRow(lang, session.peerId, session.authenticatedName, actions, LintelType.headline(live = true, color = LintelColors.Ok))
        ArmButton(
            LintelStrings.get(lang, "peer.unpair"),
            LintelStrings.get(lang, "sure"),
            Modifier.fillMaxWidth(),
            actions::sasNoMatch,
        )
        // Offered here too, and still off until it is accepted.
        ClipboardRow(lang, settings, actions)
        PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        return
    }

    val via = LintelStrings.routeName(lang, session.transport)
    val expires = LintelFormat.countdown(session.secondsLeft)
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
