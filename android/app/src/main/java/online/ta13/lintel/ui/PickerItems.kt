package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import online.ta13.lintel.saf.BrowserEntry
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelType

/** One folder to jump to in the file browser. */
@Composable
internal fun ShortcutChip(label: String, active: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(LintelRadius.Chip)
    Box(
        modifier = Modifier
            .tap(onClick = onClick)
            .heightIn(min = LintelSize.MinTarget)
            .clip(shape)
            .background(if (active) LintelColors.Pick else LintelColors.Well)
            .border(LintelSize.EdgeWidth, if (active) LintelColors.Main else LintelColors.EdgeQuiet, shape)
            .padding(horizontal = LintelSpace.M, vertical = LintelSpace.S),
        contentAlignment = Alignment.Center,
    ) {
        BasicText(label, style = LintelType.small(color = if (active) LintelColors.Main else LintelColors.Text, weight = LintelFonts.Label))
    }
}

/** One file or folder. The box chooses it; the rest of a folder's row opens it. */
@Composable
internal fun BrowserRow(entry: BrowserEntry, checked: Boolean, onToggle: () -> Unit, onOpenDir: () -> Unit) {
    val shape = RoundedCornerShape(LintelRadius.Chip)
    Row(
        modifier = Modifier
            .tap(onClick = onOpenDir)
            .fillMaxWidth()
            .heightIn(min = LintelSize.MinTarget)
            .clip(shape)
            .background(if (checked) LintelColors.Pick else LintelColors.Canvas)
            .border(LintelSize.EdgeWidth, if (checked) LintelColors.Main else LintelColors.Hairline, shape)
            // The box brings 10 dp of its own target on each side.
            .padding(start = 2.dp, end = LintelSpace.M),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CheckBox(checked, onToggle)
        val icon = if (entry.isDir) LintelIcons.Folder else LintelIcons.item(entry.name)
        LintelIcon(icon, if (entry.isDir || checked) LintelColors.Main else LintelColors.TextDim, Modifier.padding(start = 2.dp))
        Column(Modifier.weight(1f).padding(start = LintelSpace.M, top = LintelSpace.S, bottom = LintelSpace.S)) {
            BasicText(
                LintelFormat.own(entry.name),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = LintelType.body(weight = LintelFonts.Label),
            )
            if (!entry.isDir) BasicText(LintelFormat.bytes(entry.size), style = LintelType.small())
        }
    }
}

/** 28 dp to look at, a full target to touch. */
@Composable
private fun CheckBox(checked: Boolean, onToggle: () -> Unit) {
    val shape = RoundedCornerShape(LintelRadius.Chip)
    val touch = remember { MutableInteractionSource() }
    Box(
        Modifier
            .size(LintelSize.MinTarget)
            .toggleable(checked, touch, indication = null, role = Role.Checkbox) { onToggle() }
            .gives(pressScale(touch, LintelMotion.PRESS_SCALE_ICON)),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(28.dp)
                .background(if (checked) LintelColors.Main else LintelColors.Well, shape)
                .border(LintelSize.EdgeWidth, if (checked) LintelColors.Main else LintelColors.Edge, shape),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) LintelIcon(LintelIcons.Check, LintelColors.OnMain, size = 16.dp)
        }
    }
}
