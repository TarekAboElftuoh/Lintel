package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import online.ta13.lintel.saf.BrowserEntry
import online.ta13.lintel.saf.LocalBrowser
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelSpace
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelType

/**
 * Fast, in-window TA13 AMOLED unified file+folder browser.
 * Allows multi-selecting any mix of files and folders in one view and sending directly.
 */
@Composable
internal fun UnifiedPickerSheetBody(
    lang: LintelLang,
    hasAllFilesAccess: Boolean,
    actions: LintelActions,
    modifier: Modifier = Modifier,
) {
    if (!hasAllFilesAccess) {
        BasicText(LintelStrings.get(lang, "storage.body"), style = LintelType.body(color = LintelColors.TextDim))
        PrimaryButton(LintelStrings.get(lang, "storage.allow"), true, actions::requestAllFilesAccess, Modifier.fillMaxWidth())
        SecondaryButton(LintelStrings.get(lang, "picker.saf.fallback"), Modifier.fillMaxWidth()) {
            actions.closeSheet()
            actions.pickFiles()
        }
        return
    }

    val context = LocalContext.current
    val root = remember { LocalBrowser.root() }
    val shortcuts = remember { LocalBrowser.shortcuts() }
    var currentDir by remember { mutableStateOf(root) }
    var entries by remember { mutableStateOf<List<BrowserEntry>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    val selected = remember { mutableStateMapOf<String, File>() }

    LaunchedEffect(currentDir) {
        loading = true
        entries = withContext(Dispatchers.IO) { LocalBrowser.list(context, currentDir) }
        loading = false
    }

    fun toggle(file: File) {
        val key = file.absolutePath
        if (selected.containsKey(key)) selected.remove(key) else selected[key] = file
    }

    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(LintelSpace.S)) {
        // Quick shortcuts row: Storage root + Download, DCIM, Documents, Lintel.
        Row(
            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(LintelSpace.S),
        ) {
            ShortcutChip(LintelStrings.get(lang, "picker.root"), currentDir == root) { currentDir = root }
            shortcuts.forEach { sc ->
                val active = currentDir.absolutePath == sc.dir.absolutePath
                ShortcutChip(sc.label, active) {
                    if (sc.dir.exists() || sc.label == "Lintel") {
                        if (!sc.dir.exists()) sc.dir.mkdirs()
                        currentDir = sc.dir
                    }
                }
            }
        }

        val atRoot = currentDir.absolutePath == root.absolutePath
        val relPath = currentDir.absolutePath.removePrefix(root.absolutePath).ifEmpty { "/" }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(LintelSpace.S), Alignment.CenterVertically) {
            if (!atRoot) {
                IconButton(LintelIcons.ArrowUp, LintelStrings.get(lang, "picker.up")) {
                    currentDir.parentFile?.takeIf { it.absolutePath.startsWith(root.absolutePath) }?.let { currentDir = it }
                }
            }
            BasicText(
                LintelFormat.own(relPath),
                Modifier.weight(1f),
                style = LintelType.small(color = LintelColors.TextDim),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (selected.isNotEmpty()) {
                val countText = LintelStrings.get(lang, "picker.selected", "count" to selected.size.toString())
                BasicText(countText, style = LintelType.small(color = LintelColors.Main))
            }
        }

        Box(Modifier.fillMaxWidth().height(1.dp).background(LintelColors.Hairline))

        if (loading || entries.isEmpty()) {
            Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                val msg = if (loading) "..." else LintelStrings.get(lang, "picker.empty")
                BasicText(msg, style = LintelType.body(color = LintelColors.TextDim))
            }
        } else {
            LazyColumn(Modifier.fillMaxWidth().weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                items(entries, key = { it.file.absolutePath }) { entry ->
                    val checked = selected.containsKey(entry.file.absolutePath)
                    BrowserRow(entry, checked, { toggle(entry.file) }) {
                        if (entry.isDir) currentDir = entry.file else toggle(entry.file)
                    }
                }
            }
        }

        val sendBase = LintelStrings.get(lang, "dock.send.primary")
        PrimaryButton(
            label = if (selected.isEmpty()) sendBase else "$sendBase (${selected.size})",
            enabled = selected.isNotEmpty(),
            onClick = {
                val items = selected.values.toList()
                actions.closeSheet()
                actions.sendLocalSelection(items)
            },
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
