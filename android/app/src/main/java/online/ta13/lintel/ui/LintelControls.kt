package online.ta13.lintel.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import online.ta13.lintel.R
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFonts
import online.ta13.lintel.ui.theme.LintelIcon
import online.ta13.lintel.ui.theme.LintelMotion
import online.ta13.lintel.ui.theme.LintelRadius
import online.ta13.lintel.ui.theme.LintelSize
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelType

/** 4-fibre woven doorway mark (40-unit grid); flat colors, zero glow, never mirrored in RTL. */
@Composable
fun LintelLogoMark(modifier: Modifier = Modifier) {
    Image(
        painter = painterResource(R.drawable.ic_lintel),
        contentDescription = null,
        modifier = modifier,
    )
}

/** Numbers and the thing under a finger read left to right in both languages. */
@Composable
internal fun LeftToRight(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr, content = content)
}

@Composable
fun PrimaryButton(
    label: String,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: String? = null,
    side: Dp = LintelSpace.Xl,
) {
    val interaction = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(LintelRadius.Control)
    val bg = if (enabled) LintelColors.Main else LintelColors.Well
    val fg = if (enabled) LintelColors.OnMain else LintelColors.Unlit
    val border = if (enabled) LintelColors.Main else LintelColors.EdgeQuiet
    Box(
        modifier = modifier
            .gives(pressScale(interaction))
            .heightIn(min = LintelSize.PrimaryHeight)
            .clip(shape)
            .background(bg)
            .border(LintelSize.EdgeWidth, border, shape)
            .clickable(
                enabled = enabled,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = side, vertical = LintelSpace.S),
        contentAlignment = Alignment.Center,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(LintelSpace.S), verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) LintelIcon(icon, fg, size = 18.dp)
            BasicText(text = label, style = LintelType.body(color = fg, weight = FontWeight.Bold, size = 14.sp))
        }
    }
}

@Composable
fun SecondaryButton(
    label: String,
    modifier: Modifier = Modifier,
    borderColor: Color = LintelColors.EdgeQuiet,
    textColor: Color = LintelColors.Text,
    fillColor: Color = LintelColors.Well,
    icon: String? = null,
    /** What is left of a limited time, 1 to 0: a line along the bottom that runs out. Read in draw only. */
    left: (() -> Float)? = null,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(LintelRadius.Control)
    Row(
        modifier = modifier
            .gives(pressScale(interaction))
            .widthIn(min = 88.dp)
            .heightIn(min = LintelSize.PrimaryHeight)
            .clip(shape)
            .background(fillColor)
            .border(LintelSize.EdgeWidth, if (pressed && borderColor == LintelColors.EdgeQuiet) LintelColors.Main else borderColor, shape)
            .then(if (left == null) Modifier else Modifier.drawWithContent { drawContent(); drawLeft(left(), borderColor) })
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = if (icon == null) 10.dp else LintelSpace.M, vertical = LintelSpace.S),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) LintelIcon(icon, LintelColors.Main, size = 18.dp)
        BasicText(
            text = label,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = LintelType.body(color = textColor, weight = LintelFonts.Label, size = 14.sp),
        )
    }
}

@Composable
fun IconButton(icon: String, contentDesc: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .size(LintelSize.MinTarget)
            .semantics { contentDescription = contentDesc }
            .tap(to = LintelMotion.PRESS_SCALE_ICON, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        LintelIcon(icon, LintelColors.TextDim)
    }
}

/** Two dp inside the bottom edge. It runs out towards the edge that reading starts from. */
private fun DrawScope.drawLeft(left: Float, ink: Color) {
    val thick = 2.dp.toPx()
    val wide = size.width * left
    val from = if (layoutDirection == LayoutDirection.Rtl) size.width - wide else 0f
    drawRect(ink, Offset(from, size.height - LintelSize.EdgeWidth.toPx() - thick), Size(wide, thick))
}
