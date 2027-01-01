package online.ta13.lintel.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * SAS card (blueprint §1.6, decision U3):
 * Pre-Match: `XXX XXX` + transport ONLY (no peer name).
 * Both matched: the code locks in first, still without a name ([locking]).
 * Post-Match: authenticated `HELLO.name` + Rename/Unpair; NEVER auto-sends held files.
 */
@Composable
internal fun SasSheetBody(lang: LintelLang, session: SasSession, locking: Boolean, settings: ReceiveSettings, actions: LintelActions) {
    if (session.rejected) {
        BasicText(text = LintelStrings.get(lang, "sas.rejected"), style = LintelType.body(color = LintelColors.Danger))
        PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        return
    }
    if (session.mutualMatched && !locking && !session.authenticatedName.isNullOrBlank()) {
        Column(
            Modifier.appears(wanted = true, ms = LintelMotion.SHEET_EXIT_MS, travel = 0.dp),
            verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
        ) {
            PeerRow(lang, session.peerId, session.authenticatedName, actions, LintelType.headline(color = LintelColors.Ok))
            ArmButton(
                LintelStrings.get(lang, "peer.unpair"),
                LintelStrings.get(lang, "sure"),
                Modifier.fillMaxWidth(),
                actions::sasNoMatch,
            )
            // Offered here too, and still off until it is accepted.
            ClipboardRow(lang, settings, actions)
            PrimaryButton(LintelStrings.get(lang, "close"), true, actions::closeSheet, Modifier.fillMaxWidth())
        }
        return
    }

    val via = LintelStrings.routeName(lang, session.transport)
    val expires = LintelFormat.countdown(session.secondsLeft)
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = LintelSpace.M),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        CodeDigits(session.code, locked = locking)
        BasicText(text = via, style = LintelType.body(color = LintelColors.TextDim))
        BasicText(text = expires, style = LintelType.small())
    }

    if (session.localMatched || locking) {
        // As high as the two answers, so the sheet stands still.
        Box(Modifier.fillMaxWidth().heightIn(min = LintelSize.PrimaryHeight), contentAlignment = Alignment.Center) {
            if (!locking) BasicText(text = LintelStrings.get(lang, "sas.waiting"), style = LintelType.body(color = LintelColors.Main))
        }
    } else {
        // Two equal answers: nobody is nudged into confirming a code they did not compare.
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
            SecondaryButton(LintelStrings.get(lang, "sas.match"), Modifier.weight(1f).ignoresEnter(), onClick = actions::sasMatch)
            SecondaryButton(LintelStrings.get(lang, "sas.nomatch"), Modifier.weight(1f).ignoresEnter(), onClick = actions::sasNoMatch)
        }
    }
}

/** Enter on a keyboard never answers for someone who has not compared. Space still does. */
private fun Modifier.ignoresEnter(): Modifier = onPreviewKeyEvent { it.key == Key.Enter || it.key == Key.NumPadEnter }

/**
 * `XXX XXX`, readable at once. [locked], after both sides matched: the digits turn mint
 * one after another, as light crosses the lintel. Never mirrored, spoken as one code.
 */
@Composable
private fun CodeDigits(code: String, locked: Boolean) {
    val spoken = LintelFormat.sas(code)
    val style = LintelType.sas()
    // Tracking leaves its gap behind the last digit: the same before the first one keeps the axis.
    val (lead, middle) = with(LocalDensity.current) { style.letterSpacing.toDp() to 10.sp.toDp() }
    LeftToRight {
        Row(Modifier.padding(start = lead).clearAndSetSemantics { contentDescription = spoken }) {
            spoken.filter(Char::isDigit).forEachIndexed { at, digit ->
                if (at == 3) Spacer(Modifier.width(middle))
                val ink = animateColorAsState(
                    targetValue = if (locked) LintelColors.Main else LintelColors.Text,
                    animationSpec = tween(LintelMotion.LOCK_MS, at * LintelMotion.LOCK_STEP_MS, LintelMotion.Ease),
                    label = "lock",
                )
                BasicText(digit.toString(), style = style, maxLines = 1, color = { ink.value })
            }
        }
    }
}
