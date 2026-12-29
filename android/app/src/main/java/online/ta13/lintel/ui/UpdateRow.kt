package online.ta13.lintel.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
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
import online.ta13.lintel.update.UpdateStep
import online.ta13.lintel.update.Updater

internal fun updateLine(lang: LintelLang, step: UpdateStep): String {
    fun of(key: String, version: String, vararg more: Pair<String, String>) =
        LintelStrings.get(lang, key, "version" to LintelFormat.ltr(version), *more)
    return when (step) {
        UpdateStep.Idle -> ""
        UpdateStep.Checking -> LintelStrings.get(lang, "update.checking")
        is UpdateStep.Found ->
            if (step.local) of("update.found.local", step.version)
            else of("update.found", step.version, "size" to LintelFormat.bytes(step.size))
        is UpdateStep.Loading -> of("update.loading", step.version, "percent" to LintelFormat.ltr("${step.percent}%"))
        is UpdateStep.Ready -> if (step.allow) LintelStrings.get(lang, "update.allow.ask") else of("update.ready", step.version)
        is UpdateStep.Installing -> of("update.installing", step.version)
        is UpdateStep.Failed -> LintelStrings.get(lang, step.fault.key)
    }
}

/**
 * Updates: one row, and a panel that says what a check means before it can be started.
 * Opening the panel asks nothing online; "Check now" does, once. [busy]: a transfer runs.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun UpdateRow(lang: LintelLang, busy: Boolean) {
    val context = LocalContext.current
    val updater = remember(context) { Updater.get(context) }
    val installed = remember(context) { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
    var asked by remember { mutableStateOf(false) }
    var waits by remember { mutableStateOf(false) }
    // The picker gives no access to a file's neighbours: all three are chosen.
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { updater.picked(it) }
    DisposableEffect(updater) { onDispose(updater::left) }
    val step = updater.step
    val shown = asked || step != UpdateStep.Idle
    fun press(action: () -> Unit) {
        waits = busy
        if (!busy) action()
    }

    val version = LintelStrings.get(lang, "update.version", "version" to LintelFormat.ltr(installed))
    SheetRow(LintelIcons.History, LintelStrings.get(lang, "update.title"), hint = version) {
        if (!shown) {
            SecondaryButton(LintelStrings.get(lang, "update.open")) {
                asked = true
                updater.open()
            }
        }
    }
    if (!shown) return
    val shape = RoundedCornerShape(LintelRadius.Control)
    Column(
        Modifier
            .fillMaxWidth()
            .background(LintelColors.Pick, shape)
            .border(LintelSize.EdgeWidth, LintelColors.EdgeQuiet, shape)
            .padding(LintelSpace.L),
        verticalArrangement = Arrangement.spacedBy(LintelSpace.M),
    ) {
        val line = if (waits && busy) LintelStrings.get(lang, "update.busy") else updateLine(lang, step)
        if (line.isNotEmpty()) {
            BasicText(
                line,
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                style = LintelType.body(weight = LintelFonts.Label),
            )
        }
        val fresh = step is UpdateStep.Idle || step is UpdateStep.Failed
        // Said wherever a press could contact GitHub for the first time.
        if (fresh) {
            val color = if (step is UpdateStep.Idle) LintelColors.Text else LintelColors.TextDim
            BasicText(LintelStrings.get(lang, "update.ask"), style = LintelType.body(color = color, size = 13.sp))
        }
        val main: Pair<String, () -> Unit>? = when (step) {
            UpdateStep.Idle, is UpdateStep.Failed -> "update.check" to updater::check
            is UpdateStep.Found -> (if (step.local) "update.use" else "update.get") to updater::get
            is UpdateStep.Ready -> (if (step.allow) "update.allow" else "update.install") to updater::install
            else -> null
        }
        if (main != null) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(LintelSpace.S),
                verticalArrangement = Arrangement.spacedBy(LintelSpace.S),
            ) {
                PrimaryButton(LintelStrings.get(lang, main.first), true, { press(main.second) })
                if (step !is UpdateStep.Ready) {
                    SecondaryButton(LintelStrings.get(lang, "update.file")) { press { files.launch(arrayOf("*/*")) } }
                }
            }
        }
    }
}
