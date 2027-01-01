package online.ta13.lintel.bridge

import java.net.InetAddress
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction

/** One endpoint from `PATHS` (event 23). `toString` omits [host] so addresses are never logged. */
class PeerPath(
    val channel: Int,
    val host: String,
    val prefix: Int,
    val port: Int,
) {
    override fun equals(other: Any?): Boolean =
        other is PeerPath && channel == other.channel && host == other.host &&
            prefix == other.prefix && port == other.port

    override fun hashCode(): Int =
        ((channel * 31 + host.hashCode()) * 31 + prefix) * 31 + port

    override fun toString(): String = "PeerPath(channel=$channel, prefix=$prefix, port=$port)"
}

/** Events 1..23 of `lintel-jni/src/events.rs`. Ids are u32 bit patterns in an [Int]. */
sealed interface JniEvent {
    data class LinkUp(val link: Int, val channel: Int) : JniEvent
    data class RekeyNeeded(val link: Int, val channel: Int) : JniEvent
    data class LinkDown(val link: Int, val channel: Int, val requeued: Long) : JniEvent
    data class Throughput(
        val link: Int,
        val channel: Int,
        val receiving: Boolean,
        val bytesPerSec: Long,
        val sharePermille: Int,
        val total: Long,
        val idle: Boolean,
    ) : JniEvent
    data class Offered(val transfer: Int, val title: String, val entries: Long, val bytes: Long) : JniEvent
    data class Accepted(val transfer: Int) : JniEvent
    data class Progress(val transfer: Int, val done: Long, val total: Long) : JniEvent
    data class FileVerified(val transfer: Int, val file: Int) : JniEvent
    data class FileFailed(val transfer: Int, val file: Int, val code: Int, val path: String) : JniEvent
    data class Complete(val transfer: Int) : JniEvent
    data class TransferFailed(val transfer: Int, val code: Int) : JniEvent
    /** Not a data class: nothing may print [bytes]. Too long to sync arrives empty. */
    class Clip(val kind: Int, val bytes: ByteArray) : JniEvent
    data class Listening(val request: Int, val port: Int) : JniEvent
    data class SendStarted(val request: Int, val transfer: Int) : JniEvent
    data class RequestFailed(val request: Int) : JniEvent
    /** Before [RequestFailed]: reached, but it is not the paired device, or it fell [silent]. */
    data class Refused(val request: Int, val silent: Boolean) : JniEvent
    data object Closed : JniEvent
    /** [code] is null once the attempt has ended unpaired. */
    data class Sas(val attempt: Int, val request: Int, val channel: Int, val code: String?) : JniEvent
    /** [host] is null on Bluetooth. */
    data class LinkReady(val request: Int, val link: Int, val host: String?) : JniEvent
    class Paired(val request: Int, val peer: ByteArray, val name: String) : JniEvent
    data class FileReady(val transfer: Int, val file: Int, val size: Long, val path: String) : JniEvent
    data class FileSaved(val transfer: Int, val file: Int, val ok: Boolean) : JniEvent
    data class PeerPaths(val paths: List<PeerPath>) : JniEvent
    data class PeerAesHw(val aesHw: Boolean) : JniEvent

    /** True for events that come from the engine rather than the bridge's own reports. */
    val fromEngine: Boolean
        get() = this !is Listening && this !is SendStarted && this !is RequestFailed && this !is Refused &&
            this !is Closed && this !is Sas && this !is LinkReady && this !is Paired &&
            this !is FileReady && this !is FileSaved && this !is PeerAesHw

    companion object {
        /** Null for anything truncated, unknown, oversized or followed by extra bytes. */
        fun decode(bytes: ByteArray): JniEvent? = try {
            val b = ByteBuffer.wrap(bytes)
            if (b.u8() != JniCodec.VERSION) null else body(b.u8(), b)?.takeIf { !b.hasRemaining() }
        } catch (_: RuntimeException) {
            null
        } catch (_: CharacterCodingException) {
            null
        }

        private fun body(tag: Int, b: ByteBuffer): JniEvent? = when (tag) {
            1 -> LinkUp(b.int, b.u8())
            2 -> RekeyNeeded(b.int, b.u8())
            3 -> LinkDown(b.int, b.u8(), b.long)
            4 -> Throughput(b.int, b.u8(), b.u8() != 0, b.long, b.u16(), b.long, b.u8() != 0)
            5 -> Offered(b.int, b.str(), b.int.toLong() and 0xffffffffL, b.long)
            6 -> Accepted(b.int)
            7 -> Progress(b.int, b.long, b.long)
            8 -> FileVerified(b.int, b.int)
            9 -> {
                val transfer = b.int
                val file = b.int
                val code = b.u16()
                FileFailed(transfer, file, code, b.str())
            }
            10 -> Complete(b.int)
            11 -> TransferFailed(b.int, b.u16())
            12 -> {
                val kind = b.u8()
                val fits = b.remaining() <= ClipGuard.limit(kind)
                val bytes = ByteArray(if (fits) b.remaining() else 0).also { b.get(it) }
                b.position(b.limit())
                Clip(kind, bytes)
            }
            13 -> Listening(b.int, b.u16())
            14 -> SendStarted(b.int, b.int)
            15 -> RequestFailed(b.int)
            16 -> Closed
            17 -> {
                val attempt = b.int
                val request = b.int
                val channel = b.u8()
                val state = b.u8()
                val code = b.str()
                Sas(attempt, request, channel, code.takeIf { state == 1 }).takeIf { state in 1..2 }
            }
            18 -> LinkReady(b.int, b.int, b.str().ifEmpty { null })
            19 -> Paired(b.int, ByteArray(32).also { b.get(it) }, b.str())
            20 -> FileReady(b.int, b.int, b.long, b.str())
            21 -> FileSaved(b.int, b.int, b.u8() != 0)
            22 -> Refused(b.int, b.u8() != 0)
            23 -> decodePeerPaths(b)
            24 -> PeerAesHw(b.u8() != 0)
            else -> null
        }

        private fun decodePeerPaths(b: ByteBuffer): PeerPaths? {
            val count = b.u8()
            if (count > 8) return null
            val list = ArrayList<PeerPath>(count)
            repeat(count) {
                val channel = b.u8()
                val family = b.u8()
                val addrLen = when (family) {
                    4 -> 4
                    6 -> 16
                    else -> return null
                }
                if (channel !in 1..3 || b.remaining() < addrLen + 3) return null
                val raw = ByteArray(addrLen).also { b.get(it) }
                val host = InetAddress.getByAddress(raw).hostAddress ?: return null
                val prefix = b.u8()
                val port = b.u16()
                val maxPrefix = if (family == 4) 32 else 128
                if (prefix !in 1..maxPrefix || port == 0) return null
                list.add(PeerPath(channel, host, prefix, port))
            }
            return PeerPaths(list)
        }

        private fun ByteBuffer.u8(): Int = get().toInt() and 0xff
        private fun ByteBuffer.u16(): Int = short.toInt() and 0xffff
        private fun ByteBuffer.str(): String {
            val length = u16()
            require(length <= remaining())
            val slice = slice().apply { limit(length) }
            position(position() + length)
            return Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .decode(slice).toString()
        }
    }
}
