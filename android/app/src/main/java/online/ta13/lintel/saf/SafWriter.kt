package online.ta13.lintel.saf

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import online.ta13.lintel.ui.ConflictPolicy

/** A document created for one received file. [replaces] is deleted only after success. */
class Target(val document: Uri, val name: String, val replaces: Uri?) : ReceiveTarget

/**
 * Writes received files under the user's tree. Op 18 carries no conflict policy,
 * so it is applied here. Use from one thread: directory creation is not atomic.
 */
class SafWriter(private val context: Context, private val tree: Uri, private val policy: ConflictPolicy) : ReceiveWriter {
    private val directories = HashMap<String, String>()

    /** Null means skipped because it exists. Throws if the provider refuses. */
    override fun create(path: String): Target? {
        val parts = path.split('/')
        require(parts.none { it.isEmpty() || it == "." || it == ".." }) { "bad path" }
        var parent = DocumentsContract.getTreeDocumentId(tree)
        var key = ""
        for (part in parts.dropLast(1)) {
            key = "$key/$part"
            parent = directories.getOrPut(key) { directory(parent, part) }
        }
        val name = parts.last()
        val existing = find(parent, name)
        if (existing != null && policy == ConflictPolicy.Skip) return null
        // Octet-stream, so that no provider appends an extension of its own.
        val document = make(parent, "application/octet-stream", name)
        val old = existing?.takeIf { !it.directory && policy == ConflictPolicy.Replace }
        return Target(document, name, old?.let { SafDocs.documentUri(tree, it.id) })
    }

    override fun open(target: ReceiveTarget): ParcelFileDescriptor? {
        val saf = target as? Target ?: return null
        return context.contentResolver.openFileDescriptor(saf.document, "wt")
    }

    override fun finish(target: ReceiveTarget, ok: Boolean) {
        val saf = target as? Target ?: return
        try {
            val resolver = context.contentResolver
            if (!ok) {
                DocumentsContract.deleteDocument(resolver, saf.document)
            } else if (saf.replaces != null) {
                DocumentsContract.deleteDocument(resolver, saf.replaces)
                DocumentsContract.renameDocument(resolver, saf.document, saf.name)
            }
        } catch (_: Exception) {
            // The new copy stays under the provider's name.
        }
    }

    private fun find(parent: String, name: String): SafDocs.Child? =
        SafDocs.children(context, tree, parent).firstOrNull { it.name.equals(name, ignoreCase = true) }

    private fun directory(parent: String, name: String): String {
        find(parent, name)?.takeIf { it.directory }?.let { return it.id }
        return DocumentsContract.getDocumentId(make(parent, DocumentsContract.Document.MIME_TYPE_DIR, name))
    }

    private fun make(parent: String, type: String, name: String): Uri =
        checkNotNull(
            DocumentsContract.createDocument(
                context.contentResolver, SafDocs.documentUri(tree, parent), type, name,
            ),
        ) { "provider refused" }
}
