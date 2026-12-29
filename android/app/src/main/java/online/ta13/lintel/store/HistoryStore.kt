package online.ta13.lintel.store

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException

/** One finished transfer. [peerId] finds the current name; [peerName] is for a device that is gone. */
data class HistoryEntry(
    val id: Long,
    val peerId: String,
    val peerName: String,
    val title: String,
    /** Items sent beside the one in [title]. */
    val more: Int,
    val bytes: Long,
    val received: Boolean,
    val at: Long,
    /** What was sent, or the received file; empty when it cannot be found again. */
    val paths: List<String>,
)

/**
 * Finished transfers, newest first, in the app's private no-backup storage. Bounded,
 * and apart from the identity: damage here only empties the list.
 */
class HistoryStore(private val file: File) {
    private val entries = ArrayList<HistoryEntry>()

    init {
        try {
            if (file.exists()) entries += decode(file.readBytes())
        } catch (_: IOException) {
            entries.clear()
        }
    }

    fun entries(): List<HistoryEntry> = entries.toList()

    fun get(id: Long): HistoryEntry? = entries.firstOrNull { it.id == id }

    fun add(entry: HistoryEntry) {
        entries.add(0, entry.copy(id = (entries.maxOfOrNull { it.id } ?: 0L) + 1))
        while (entries.size > MAX) entries.removeAt(entries.lastIndex)
        try {
            val temp = File(file.path + ".tmp")
            temp.writeBytes(encode(entries))
            // Some file systems do not rename onto an existing file.
            if (!temp.renameTo(file) && !(file.delete() && temp.renameTo(file))) temp.delete()
        } catch (_: IOException) {
            // The list is still right until the app closes.
        }
    }

    fun clear() {
        entries.clear()
        file.delete()
    }

    companion object {
        const val MAX = 50
        private const val VERSION = 1
        private const val MAX_PATHS = 64

        /** `writeUTF` takes 64 KiB at most; names and paths are far shorter. */
        private fun DataOutputStream.text(value: String) = writeUTF(value.take(4096))

        internal fun encode(entries: List<HistoryEntry>): ByteArray {
            val out = ByteArrayOutputStream()
            DataOutputStream(out).use { o ->
                o.writeByte(VERSION)
                o.writeInt(entries.size)
                entries.forEach { e ->
                    o.writeLong(e.id)
                    listOf(e.peerId, e.peerName, e.title).forEach { o.text(it) }
                    o.writeInt(e.more)
                    o.writeLong(e.bytes)
                    o.writeBoolean(e.received)
                    o.writeLong(e.at)
                    // More roots than this were not one deliberate pick: not kept.
                    val paths = e.paths.takeIf { it.size <= MAX_PATHS }.orEmpty()
                    o.writeInt(paths.size)
                    paths.forEach { o.text(it) }
                }
            }
            return out.toByteArray()
        }

        internal fun decode(bytes: ByteArray): List<HistoryEntry> = DataInputStream(ByteArrayInputStream(bytes)).use { i ->
            if (i.readByte().toInt() != VERSION) return emptyList()
            List(i.readInt().coerceIn(0, MAX)) {
                HistoryEntry(
                    id = i.readLong(),
                    peerId = i.readUTF(),
                    peerName = i.readUTF(),
                    title = i.readUTF(),
                    more = i.readInt(),
                    bytes = i.readLong(),
                    received = i.readBoolean(),
                    at = i.readLong(),
                    paths = List(i.readInt().coerceIn(0, MAX_PATHS)) { _ -> i.readUTF() },
                )
            }
        }
    }
}
