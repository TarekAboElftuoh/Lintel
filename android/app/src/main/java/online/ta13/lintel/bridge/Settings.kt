package online.ta13.lintel.bridge

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import online.ta13.lintel.saf.LintelFileWriter
import online.ta13.lintel.saf.ReceiveWriter
import online.ta13.lintel.saf.SafWriter
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.ui.ConflictPolicy
import online.ta13.lintel.ui.ReceiveSettings
import online.ta13.lintel.ui.theme.LintelLang
import java.io.File

/** What outlives the app: clipboard consent as the time it was given, never any text. */
internal class ReceivePrefs(context: Context) {
    private val prefs = context.getSharedPreferences("lintel_receive", Context.MODE_PRIVATE)

    init {
        // Updated from a version that always asked: it goes on asking.
        if (!prefs.contains(AUTO)) {
            val fresh = prefs.all.isEmpty()
            prefs.edit().putBoolean(AUTO, fresh).apply()
        }
        // Since 2.1 Lintel stays and starts with the phone. Once: a later "off" holds.
        if (!prefs.contains(ALWAYS)) prefs.edit().putBoolean(ALWAYS, true).putBoolean(BACKGROUND, true).apply()
    }

    /** Whether copies went by themselves when Lintel was last open: an update may end that. */
    var copiesAlone: Boolean
        get() = prefs.getBoolean("copies_alone", false)
        set(value) = prefs.edit().putBoolean("copies_alone", value).apply()

    var clipboardSince: Long?
        get() = prefs.getLong("clipboard_since", 0L).takeIf { it > 0L }
        set(value) = prefs.edit().putLong("clipboard_since", value ?: 0L).apply()

    /** A consent of its own: who said yes to copied text has not said yes to pictures. */
    var screenshotsSince: Long?
        get() = prefs.getLong(SCREENSHOTS, 0L).takeIf { it > 0L }
        set(value) = prefs.edit().putLong(SCREENSHOTS, value ?: 0L).apply()

    /** English until the user switches. */
    var lang: LintelLang
        get() = if (prefs.getString("lang", null) == "ar") LintelLang.AR else LintelLang.EN
        set(value) = prefs.edit().putString("lang", if (value == LintelLang.AR) "ar" else "en").apply()

    /** The folder chosen in Settings; null is `Lintel/`. */
    var folder: String?
        get() = prefs.getString("folder", null)
        set(value) = prefs.edit().putString("folder", value).apply()

    fun load() = ReceiveSettings(
        autoAccept = prefs.getBoolean(AUTO, false),
        background = prefs.getBoolean(BACKGROUND, false),
        clipboard = clipboardSince != null,
        screenshots = clipboardSince != null && screenshotsSince != null,
        skipExisting = prefs.getBoolean("skip", false),
    )

    fun save(settings: ReceiveSettings) = prefs.edit()
        .putBoolean(AUTO, settings.autoAccept)
        .putBoolean(BACKGROUND, settings.background)
        .putBoolean("skip", settings.skipExisting)
        .apply()

    private companion object {
        const val AUTO = "auto_accept"
        const val BACKGROUND = "background"
        const val ALWAYS = "always_on"
        const val SCREENSHOTS = "screenshots_since"
    }
}

internal fun EngineController.loadReceiveSettings() {
    ui = ui.copy(lang = receivePrefs.lang, receiveSettings = receivePrefs.load(), folder = folderName())
    clipboard.setEnabled(receivePrefs.clipboardSince)
    screenshots.setEnabled(receivePrefs.screenshotsSince.takeIf { ui.receiveSettings.screenshots })
}

internal fun EngineController.applyReceiveSettings(settings: ReceiveSettings) {
    if (settings.clipboard != ui.receiveSettings.clipboard) {
        val since = if (settings.clipboard) System.currentTimeMillis() else null
        receivePrefs.clipboardSince = since
        clipboard.setEnabled(since)
    }
    if (settings.screenshots != ui.receiveSettings.screenshots) {
        val since = if (settings.screenshots) System.currentTimeMillis() else null
        receivePrefs.screenshotsSince = since
        screenshots.setEnabled(since)
    }
    receivePrefs.save(settings)
    ui = ui.copy(receiveSettings = settings)
    syncConsent()
    activated()
}

internal fun EngineController.setLang(lang: LintelLang) {
    receivePrefs.lang = lang
    ui = ui.copy(lang = lang)
}

/** The folder picked in Settings, or null to go back to `Lintel/`. */
internal fun EngineController.chooseFolder(tree: Uri?) {
    if (tree != null && !keepGrant(tree)) return
    receivePrefs.folder = tree?.toString()
    ui = ui.copy(folder = folderName())
}

/** True if we may write there also after a restart. */
internal fun EngineController.keepGrant(tree: Uri): Boolean = try {
    val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
    context.contentResolver.takePersistableUriPermission(tree, flags)
    true
} catch (_: SecurityException) {
    false
}

private fun EngineController.held(tree: Uri): Boolean =
    context.contentResolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }

/** The chosen folder while its grant still holds. */
private fun EngineController.chosenFolder(): Uri? = receivePrefs.folder?.let(Uri::parse)?.takeIf(::held)

/** A folder on the phone's own storage as a path: files are then moved, not copied. */
internal fun primaryFolder(documentId: String, root: File): File? {
    val path = documentId.substringAfter("primary:", "").takeIf { it.isNotEmpty() } ?: return null
    return File(root, path).takeIf { path.split('/').none { part -> part.isEmpty() || part == "." || part == ".." } }
}

private fun EngineController.localFolder(tree: Uri): File? {
    if (!StorageAccess.hasAllFilesAccess(context) || tree.authority != STORAGE) return null
    return primaryFolder(DocumentsContract.getTreeDocumentId(tree), StorageAccess.storageRoot())?.takeIf { it.isDirectory && it.canWrite() }
}

/** What Settings shows: `Lintel`, or the path of the chosen folder. */
internal fun EngineController.folderName(): String {
    val tree = chosenFolder() ?: return StorageAccess.FOLDER_NAME
    return DocumentsContract.getTreeDocumentId(tree).substringAfter(':').ifEmpty { tree.lastPathSegment.orEmpty() }
}

/** The stored fallback destination, only while its write grant still holds. */
private fun EngineController.destination(): Uri? = store?.tree?.let(Uri::parse)?.takeIf(::held)

/** True if a received file has a place to go. */
internal fun EngineController.hasReceiveDestination(): Boolean =
    chosenFolder() != null || StorageAccess.ensureLintelDir(context) != null || destination() != null

/** The chosen folder first, then `Lintel/`, then what was picked when there was no access to it. */
internal fun EngineController.receiveWriter(policy: ConflictPolicy): ReceiveWriter? {
    chosenFolder()?.let { tree ->
        return localFolder(tree)?.let { LintelFileWriter(context, it, policy) } ?: SafWriter(context, tree, policy)
    }
    StorageAccess.ensureLintelDir(context)?.let { return LintelFileWriter(context, it, policy) }
    return destination()?.let { SafWriter(context, it, policy) }
}

private const val STORAGE = "com.android.externalstorage.documents"
