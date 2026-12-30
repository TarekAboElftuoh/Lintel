package online.ta13.lintel.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxWidth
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
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.update.Fault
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

/** Updates: one tap asks GitHub, once. Nothing asks by itself. [busy]: a transfer runs. */
@Composable
internal fun UpdateRow(lang: LintelLang, busy: Boolean) {
    val context = LocalContext.current
    val updater = remember(context) { Updater.get(context) }
    val installed = remember(context) { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }
    var waits by remember { mutableStateOf(false) }
    // The picker gives no access to a file's neighbours: all three are chosen.
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { updater.picked(it) }
    DisposableEffect(updater) { onDispose(updater::left) }
    val step = updater.step
    fun press(action: () -> Unit) {
        waits = busy
        if (!busy) action()
    }
    fun text(key: String) = LintelStrings.get(lang, key)

    val line = if (waits && busy) text("update.busy") else updateLine(lang, step)
    val version = LintelStrings.get(lang, "update.version", "version" to LintelFormat.ltr(installed))
    val main: Pair<String, () -> Unit>? = when (step) {
        UpdateStep.Idle, is UpdateStep.Failed -> "update.open" to updater::check
        is UpdateStep.Found -> (if (step.local) "update.use" else "update.get") to updater::get
        is UpdateStep.Ready -> (if (step.allow) "update.allow" else "update.install") to updater::install
        else -> null
    }
    SheetRow(
        LintelIcons.Refresh,
        text("update.title"),
        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        hint = line.ifEmpty { version },
    ) {
        if (main != null) {
            if (step is UpdateStep.Found || step is UpdateStep.Ready) {
                PrimaryButton(text(main.first), true, { press(main.second) })
            } else {
                SecondaryButton(text(main.first)) { press(main.second) }
            }
        }
    }
    // Without internet files do it too: offered once GitHub was no help.
    if (step is UpdateStep.Failed && step.fault != Fault.UpToDate) {
        SecondaryButton(text("update.file"), Modifier.fillMaxWidth()) { press { files.launch(arrayOf("*/*")) } }
    }
}
