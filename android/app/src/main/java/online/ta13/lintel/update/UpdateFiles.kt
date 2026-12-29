package online.ta13.lintel.update

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import online.ta13.lintel.saf.StorageAccess
import java.io.File
import java.io.IOException
import java.io.InputStream

/** Opens one file of a release; each source is only a courier. */
internal typealias Opener = () -> InputStream

/** An accepted release with its proof, and where its APK lies: null means on GitHub. */
internal class Offer(val release: Release, val manifest: ByteArray, val signature: ByteArray, val apk: Opener?)

internal typealias Judge = (manifest: ByteArray, signature: ByteArray) -> Release

/** Releases kept on the phone: picked by the user, or received from a paired device. */
internal object UpdateFiles {
    const val MANIFEST = "manifest.json"
    const val SIGNATURE = "manifest.sig"

    /** Folders looked at in `Lintel/`. */
    private const val MAX_LOOK = 512

    /** The picker gives no access to what lies beside a file, so all three are picked. */
    fun picked(context: Context, uris: List<Uri>, judge: Judge): Offer {
        val named = uris.take(8).map { uri ->
            val opener: Opener = { context.contentResolver.openInputStream(uri) ?: throw IOException("no stream") }
            nameOf(context, uri) to opener
        }
        return choose(named, judge)
    }

    /** Providers may add "(1)" or ".txt" to a name; the signature sorts out the rest. */
    internal fun choose(files: List<Pair<String, Opener>>, judge: Judge): Offer {
        fun of(pattern: Regex) = files.firstOrNull { pattern.containsMatchIn(it.first) }?.second
            ?: throw UpdateException(Fault.Beside)
        val manifest = of(Regex("""^manifest.*\.json""", RegexOption.IGNORE_CASE))
        val signature = of(Regex("""^manifest.*\.sig""", RegexOption.IGNORE_CASE))
        val apk = of(Regex("""\.apk""", RegexOption.IGNORE_CASE))
        return try {
            proven(manifest, signature, judge) { apk }
        } catch (_: IOException) {
            throw UpdateException(Fault.Disk)
        }
    }

    private fun proven(manifest: Opener, signature: Opener, judge: Judge, apk: (Release) -> Opener?): Offer {
        val raw = manifest().use { readAtMost(it, UpdateVerifier.MAX_MANIFEST) }
        val proof = signature().use { readAtMost(it, UpdateVerifier.SIGNATURE_LEN) }
        val release = judge(raw, proof)
        return Offer(release, raw, proof, apk(release))
    }

    private fun nameOf(context: Context, uri: Uri): String = try {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    } catch (_: RuntimeException) {
        // An untrusted provider may throw anything.
        null
    } ?: uri.lastPathSegment.orEmpty()

    /** The newest acceptable release in `Lintel/` or one folder below it. */
    fun received(context: Context, judge: Judge): Offer? {
        val root = StorageAccess.ensureLintelDir(context) ?: return null
        val folders = root.listFiles { file -> file.isDirectory && file.name != StorageAccess.SPOOL_NAME }.orEmpty()
        return newest(listOf(root) + folders.take(MAX_LOOK), judge)
    }

    internal fun newest(folders: List<File>, judge: Judge): Offer? = folders.mapNotNull { folder ->
        val manifest = File(folder, MANIFEST)
        val signature = File(folder, SIGNATURE)
        if (!manifest.isFile || !signature.isFile) return@mapNotNull null
        try {
            // The signed name is a plain file name, so it stays in the folder.
            proven(manifest::inputStream, signature::inputStream, judge) { release ->
                File(folder, release.name).takeIf(File::isFile)?.let { apk -> apk::inputStream }
            }.takeIf { it.apk != null }
        } catch (_: UpdateException) {
            null
        } catch (_: IOException) {
            null
        }
    }.maxByOrNull { it.release.build }
}
