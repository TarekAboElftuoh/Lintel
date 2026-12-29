package online.ta13.lintel.saf

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns

import java.io.File

/** One file to send: its relative name on the wire, and where to read it. */
data class SendFile(
    val name: String,
    val size: Long,
    val uri: Uri? = null,
    val text: String? = null,
    val localFile: File? = null,
)

/** Storage Access Framework lookups. All calls block: never use them on the main thread. */
object SafDocs {
    /** A picked or shared document. */
    fun file(context: Context, uri: Uri): SendFile {
        var name = "file"
        var size = 0L
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        try {
            context.contentResolver.query(uri, columns, null, null, null)?.use {
                if (it.moveToFirst()) {
                    it.getString(0)?.let { n -> name = n }
                    if (!it.isNull(1)) size = it.getLong(1).coerceAtLeast(0)
                }
            }
        } catch (_: RuntimeException) {
            // Untrusted provider metadata: keep the placeholders.
        }
        return SendFile(SafNames.clean(name), size, uri)
    }

    /** Every file under a picked tree, named `folder/sub/file`. Stops after [limit]. */
    fun tree(context: Context, tree: Uri, limit: Int): Pair<String, List<SendFile>> {
        val root = DocumentsContract.getTreeDocumentId(tree)
        val top = SafNames.clean(file(context, documentUri(tree, root)).name)
        val out = ArrayList<SendFile>()
        fun walk(id: String, prefix: String, depth: Int) {
            if (depth > 60 || out.size > limit) return
            for (child in children(context, tree, id)) {
                val path = "$prefix/${SafNames.clean(child.name)}"
                if (child.directory) {
                    walk(child.id, path, depth + 1)
                } else if (out.size <= limit) {
                    out += SendFile(path, child.size, documentUri(tree, child.id))
                }
            }
        }
        walk(root, top, 1)
        return top to out
    }

    class Child(val id: String, val name: String, val directory: Boolean, val size: Long)

    fun documentUri(tree: Uri, id: String): Uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)

    fun children(context: Context, tree: Uri, parent: String): List<Child> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parent)
        val columns = arrayOf(
            Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE,
        )
        val out = ArrayList<Child>()
        context.contentResolver.query(uri, columns, null, null, null)?.use {
            while (it.moveToNext()) {
                val name = it.getString(1) ?: continue
                val directory = it.getString(2) == Document.MIME_TYPE_DIR
                out += Child(it.getString(0), name, directory, if (it.isNull(3)) 0 else it.getLong(3))
            }
        }
        return out
    }
}
