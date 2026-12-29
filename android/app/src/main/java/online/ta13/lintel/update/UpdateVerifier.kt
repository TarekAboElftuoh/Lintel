package online.ta13.lintel.update

import online.ta13.lintel.NativeBridge
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.security.MessageDigest

/** A release whose signed manifest was accepted for this app. Its APK was not checked yet. */
class Release(val version: String, val build: Long, val name: String, val size: Long, private val sha256: ByteArray) {
    fun matches(length: Long, digest: ByteArray): Boolean = length == size && MessageDigest.isEqual(digest, sha256)
}

/** Everything that can stop an update. [key] names what the user reads. */
enum class Fault(val key: String) {
    NoKey("update.fail.key"),
    NotGenuine("update.fail.trust"),
    WrongTarget("update.fail.target"),
    UpToDate("update.latest"),
    Older("update.fail.older"),
    Damaged("update.fail.damaged"),
    NeedsStep("update.fail.step"),
    Offline("update.fail.offline"),
    Missing("update.fail.missing"),
    Beside("update.fail.beside"),
    Disk("update.fail.disk"),

    /** Another release key: Android would refuse it over the installed app. */
    OtherSigner("update.fail.signer"),
    Refused("update.fail.refused"),
}

class UpdateException(val fault: Fault) : Exception(fault.name)

/** The Rust core judges the manifest; only it knows the pinned keys. */
object UpdateVerifier {
    const val MAX_MANIFEST = 64 * 1024
    const val SIGNATURE_LEN = 64
    private const val HEAD = 1 + 8 + 8 + 32 + 1

    /** @throws UpdateException if it is unsigned, changed, older, or for something else. */
    fun admit(manifest: ByteArray, signature: ByteArray, installed: Long, highest: Long): Release {
        if (!NativeBridge.isAvailable) throw UpdateException(Fault.NoKey)
        val answer = try {
            nativeVerify(manifest, signature, installed, highest)
        } catch (_: UnsatisfiedLinkError) {
            null
        }
        return read(answer ?: throw UpdateException(Fault.NotGenuine))
    }

    /** The layout of `lintel-jni/src/update.rs`. */
    internal fun read(answer: ByteArray): Release {
        if (answer.size == 1) throw UpdateException(faultOf(answer[0].toInt()))
        if (answer.size <= HEAD || answer[0].toInt() != 0) throw UpdateException(Fault.NotGenuine)
        val from = ByteBuffer.wrap(answer, 1, answer.size - 1)
        val build = from.getLong()
        val size = from.getLong()
        val sha = ByteArray(32).also(from::get)
        val length = from.get().toInt()
        if (length !in 1 until from.remaining()) throw UpdateException(Fault.NotGenuine)
        val version = ByteArray(length).also(from::get)
        val name = ByteArray(from.remaining()).also(from::get)
        return Release(version.decodeToString(), build, name.decodeToString(), size, sha)
    }

    private fun faultOf(code: Int): Fault = when (code) {
        1 -> Fault.NoKey
        4 -> Fault.WrongTarget
        5 -> Fault.UpToDate
        6 -> Fault.Older
        7 -> Fault.Damaged
        8 -> Fault.NeedsStep
        else -> Fault.NotGenuine
    }

    /**
     * Copies the APK while hashing exactly the bytes that are written, never more than the
     * signed size. @throws UpdateException if they are not the signed ones.
     */
    fun copy(release: Release, from: InputStream, to: OutputStream, moved: (Int) -> Unit = {}) {
        val sha = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(1 shl 16)
        var seen = 0L
        var shown = 0
        while (true) {
            val count = from.read(buffer)
            if (count < 0) break
            seen += count
            if (seen > release.size) throw UpdateException(Fault.Damaged)
            sha.update(buffer, 0, count)
            to.write(buffer, 0, count)
            val percent = (seen * 100 / release.size).toInt()
            if (percent != shown) {
                shown = percent
                moved(percent)
            }
        }
        if (!release.matches(seen, sha.digest())) throw UpdateException(Fault.Damaged)
    }

    @JvmStatic private external fun nativeVerify(
        manifest: ByteArray,
        signature: ByteArray,
        installed: Long,
        highest: Long,
    ): ByteArray?
}
