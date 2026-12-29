package online.ta13.lintel.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.store.HistoryEntry
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** What went and what came. A tap opens what came; what went can go again. */
@Composable
internal fun HistorySheetBody(lang: LintelLang, entries: List<HistoryEntry>, actions: LintelActions) {
    if (entries.isEmpty()) {
        val style = LintelType.body(color = LintelColors.TextDim).copy(textAlign = TextAlign.Center)
        BasicText(LintelStrings.get(lang, "history.empty"), Modifier.fillMaxWidth(), style = style)
        return
    }
    val now = System.currentTimeMillis()
    Column { entries.forEach { EntryRow(lang, it, now, actions) } }
    ArmButton(
        LintelStrings.get(lang, "history.clear"),
        LintelStrings.get(lang, "sure"),
        Modifier.fillMaxWidth(),
        actions::clearHistory,
    )
}

@Composable
private fun EntryRow(lang: LintelLang, entry: HistoryEntry, now: Long, actions: LintelActions) {
    val more = if (entry.more > 0) " " + LintelFormat.ltr("+${entry.more}") else ""
    val title = LintelFormat.own(LintelFormat.ellipsizeMiddle(entry.title, 36)) + more
    val detail = listOf(
        LintelFormat.own(entry.peerName),
        LintelFormat.bytes(entry.bytes),
        LintelFormat.ago(lang, entry.at, now),
    ).filter { it.length > 2 }.joinToString("  ·  ")
    val way = LintelStrings.get(lang, if (entry.received) "history.received" else "history.sent")
    val open = if (!entry.received) Modifier else Modifier.clickable(
        interactionSource = null,
        indication = null,
        role = Role.Button,
        onClickLabel = LintelStrings.get(lang, "history.show"),
    ) { actions.openHistory(entry.id) }
    Row(
        modifier = Modifier.fillMaxWidth().then(open).heightIn(min = 56.dp),
        horizontalArrangement = Arrangement.spacedBy(LintelSpace.M),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Down came, up went.
        LintelIcon(
            if (entry.received) LintelIcons.ArrowDown else LintelIcons.ArrowUp,
            if (entry.received) LintelColors.Main else LintelColors.TextDim,
            Modifier.semantics { contentDescription = way },
            size = 18.dp,
        )
        Column(Modifier.weight(1f)) {
            BasicText(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = LintelType.body(weight = LintelFonts.Label))
            BasicText(detail, maxLines = 1, overflow = TextOverflow.Ellipsis, style = LintelType.small(weight = FontWeight.Normal, size = 12.sp))
        }
        if (!entry.received && entry.paths.isNotEmpty()) {
            IconButton(LintelIcons.Send, LintelStrings.get(lang, "history.again")) { actions.sendAgain(entry.id) }
        }
    }
}
