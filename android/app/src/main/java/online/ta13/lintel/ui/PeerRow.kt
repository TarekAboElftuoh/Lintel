package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.maxLength
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/** A paired device and its name, which is changed in place: never in a dialog. */
@Composable
internal fun PeerRow(
    lang: LintelLang,
    id: String,
    name: String,
    actions: LintelActions,
    style: TextStyle = LintelType.body(weight = LintelFonts.Label),
    /** Offers to let the device go; null while that is not possible. */
    onUnpair: (() -> Unit)? = null,
) {
    var editing by remember(id) { mutableStateOf(false) }
    val rename = LintelStrings.get(lang, "peer.rename")
    val inView = remember { BringIntoViewRequester() }
    Row(
        modifier = Modifier.fillMaxWidth().bringIntoViewRequester(inView).heightIn(min = 56.dp),
        horizontalArrangement = Arrangement.spacedBy(LintelSpace.M),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LintelIcon(LintelIcons.device(true), LintelColors.Main)
        if (!editing) {
            BasicText(LintelFormat.own(name), Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)
            IconButton(LintelIcons.Pencil, rename) { editing = true }
            if (onUnpair != null) ArmButton(LintelStrings.get(lang, "peer.unpair"), LintelStrings.get(lang, "sure"), onConfirm = onUnpair)
            return@Row
        }
        val typed = rememberTextFieldState(name)
        val focus = remember { FocusRequester() }
        fun save() {
            if (typed.text.isNotBlank()) actions.renamePeer(id, typed.text.toString())
            editing = false
        }
        LaunchedEffect(Unit) { focus.requestFocus() }
        // The field itself scrolls only its cursor above the keyboard: bring the whole row.
        val keyboard = WindowInsets.ime.getBottom(LocalDensity.current)
        LaunchedEffect(keyboard) { inView.bringIntoView() }
        val shape = RoundedCornerShape(LintelRadius.Chip)
        Box(
            Modifier
                .weight(1f)
                .heightIn(min = LintelSize.MinTarget)
                .background(LintelColors.Well, shape)
                .border(LintelSize.EdgeWidth, LintelColors.Main, shape)
                .padding(horizontal = LintelSpace.M),
            contentAlignment = Alignment.CenterStart,
        ) {
            BasicTextField(
                state = typed,
                modifier = Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = rename },
                inputTransformation = InputTransformation.maxLength(MAX_NAME),
                textStyle = LintelType.body(),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                onKeyboardAction = { save() },
                lineLimits = TextFieldLineLimits.SingleLine,
                cursorBrush = SolidColor(LintelColors.Main),
            )
        }
        IconButton(LintelIcons.Check, rename, onClick = ::save)
    }
}

private const val MAX_NAME = 64
