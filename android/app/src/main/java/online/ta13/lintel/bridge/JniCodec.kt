package online.ta13.lintel.bridge

import java.io.ByteArrayOutputStream

/** Big-endian writer for `lintel-jni/src/codec.rs`; `str` is `u16 length | UTF-8`. */
private class Writer(capacity: Int) {
    private val out = WipingStream(capacity)
    fun u8(v: Int) = apply { out.write(v) }
    fun u16(v: Int) = u8(v ushr 8).u8(v)
    fun u32(v: Int) = u16(v ushr 16).u16(v)
    fun u64(v: Long) = u32((v ushr 32).toInt()).u32(v.toInt())
    fun raw(b: ByteArray) = apply { out.write(b, 0, b.size) }
    fun str(s: String, max: Int = JniCodec.MAX_PATH): Writer {
        val b = s.toByteArray(Charsets.UTF_8)
        require(b.size <= max) { "string too long" }
        return u16(b.size).raw(b)
    }

    fun finish(): ByteArray = try {
        out.toByteArray()
    } finally {
        out.wipe()
    }

    fun wipe() = out.wipe()

    /** The buffer may hold keys or clipboard text. */
    private class WipingStream(capacity: Int) : ByteArrayOutputStream(capacity) {
        fun wipe() = buf.fill(0)
    }
}

/** One local listening endpoint for JNI op 21 (`SetPaths`). Never prints IP bytes. */
class AdvertisedPath(
    val channel: Int,
    val ipBytes: ByteArray,
    val prefix: Int,
    val port: Int,
) {
    override fun toString(): String = "AdvertisedPath(channel=$channel, prefix=$prefix, port=$port)"
}

/** Config and command bytes, version 1. Callers own (and NativeBridge wipes) the result. */
object JniCodec {
    const val VERSION = 1
    const val MAX_NAME = 255
    const val MAX_PATH = 4096
    const val MAX_ROOTS = 1024

    const val FLAG_CLIPBOARD = 1
    const val FLAG_PAIRING = 4
    const val FLAG_PEER_AES_HW = 8

    private inline fun build(capacity: Int, block: Writer.() -> Unit): ByteArray {
        val w = Writer(capacity)
        return try {
            w.block()
            w.finish()
        } catch (t: Throwable) {
            w.wipe()
            throw t
        }
    }

    /** `accept offers into the inbox` (flag 2) is deliberately never set. */
    fun config(
        clipboard: Boolean,
        privateKey: ByteArray,
        publicKey: ByteArray,
        peer: ByteArray?,
        name: String,
        inbox: String,
        rate: Long = 0L,
        peerAesHw: Boolean = false,
    ): ByteArray {
        require(privateKey.size == 32 && publicKey.size == 32)
        require(peer == null || peer.size == 32)
        var flags = 0
        if (clipboard) flags = flags or FLAG_CLIPBOARD
        if (peer == null) flags = flags or FLAG_PAIRING
        if (peer != null && peerAesHw) flags = flags or FLAG_PEER_AES_HW
        return build(8192) {
            u8(VERSION).u8(flags).raw(privateKey).raw(publicKey)
                .raw(peer ?: ByteArray(32)).u64(rate).str(name, MAX_NAME).str(inbox)
        }
    }

    private inline fun op(code: Int, capacity: Int = 64, block: Writer.() -> Unit): ByteArray =
        build(capacity) { u8(VERSION).u8(code).block() }

    private fun tcp(code: Int, request: Int, channel: Int, addr: String, capacity: Int = 128) =
        op(code, capacity) { u32(request).u8(channel).str(addr, MAX_NAME) }

    private fun one(code: Int, value: Int) = op(code) { u32(value) }

    fun dial(request: Int, channel: Int, addr: String) = tcp(1, request, channel, addr)
    fun listen(request: Int, channel: Int, addr: String) = tcp(2, request, channel, addr)
    fun bluetoothOpen(request: Int, link: Int, dialer: Boolean) =
        op(3) { u32(request).u32(link).u8(if (dialer) 1 else 0) }
    fun bluetoothClose(link: Int) = one(4, link)
    fun send(request: Int, title: String, paths: List<String>): ByteArray = list(5, request, title, paths)
    fun accept(transfer: Int, conflict: Int) = op(6) { u32(transfer).u8(conflict) }
    fun decline(transfer: Int) = one(7, transfer)
    fun abort(transfer: Int) = one(8, transfer)
    fun pause(transfer: Int) = one(9, transfer)
    fun resume(transfer: Int) = one(10, transfer)
    fun clip(kind: Int, bytes: ByteArray) = op(11, bytes.size + 8) { u8(kind).raw(bytes) }
    fun dropLink(link: Int) = one(12, link)
    fun sasMatch(attempt: Int) = one(13, attempt)
    fun sasNoMatch(attempt: Int) = one(14, attempt)
    fun qrPair(request: Int, channel: Int, addr: String, pcStatic: ByteArray, psk: ByteArray): ByteArray {
        require(pcStatic.size == 32 && psk.size == 32)
        return op(15, 256) { u32(request).u8(channel).str(addr, MAX_NAME).raw(pcStatic).raw(psk) }
    }
    fun qrPairBound(
        request: Int,
        channel: Int,
        addr: String,
        pcStatic: ByteArray,
        psk: ByteArray,
        sourceIp: String,
        netHandle: Long,
    ): ByteArray {
        require(pcStatic.size == 32 && psk.size == 32)
        return op(25, 320) {
            u32(request).u8(channel).str(addr, MAX_NAME).raw(pcStatic).raw(psk)
                .str(sourceIp, MAX_NAME).u64(netHandle)
        }
    }
    fun stopListen(request: Int) = one(16, request)
    fun sendDescriptors(request: Int, title: String, names: List<String>): ByteArray =
        list(17, request, title, names)
    fun acceptDocuments(transfer: Int) = one(18, transfer)
    fun cancelStaged(request: Int) = one(19, request)
    fun discardFile(transfer: Int, file: Int) = op(20) { u32(transfer).u32(file) }
    /** Renames a ready file to [path]; refused across filesystems. */
    fun moveFile(transfer: Int, file: Int, path: String) = op(23) { u32(transfer).u32(file).str(path) }
    /** Waits on the abstract socket [name], which only `adbd` may connect to. */
    fun listenUsb(request: Int, name: String) = op(24, 160) { u32(request).str(name, MAX_NAME) }
    fun setPaths(paths: List<AdvertisedPath>): ByteArray {
        val capped = paths.take(8)
        return op(21, 16 + capped.size * 21) {
            u8(capped.size)
            for (p in capped) {
                val family = when (p.ipBytes.size) {
                    4 -> 4
                    16 -> 6
                    else -> throw IllegalArgumentException("bad address length")
                }
                u8(p.channel).u8(family).raw(p.ipBytes).u8(p.prefix).u16(p.port)
            }
        }
    }
    fun dialBound(
        request: Int,
        channel: Int,
        addr: String,
        sourceIp: String,
        netHandle: Long,
    ): ByteArray = op(22, 160) {
        u32(request).u8(channel).str(addr, MAX_NAME).str(sourceIp, MAX_NAME).u64(netHandle)
    }

    private fun list(code: Int, request: Int, title: String, items: List<String>): ByteArray {
        require(items.size in 1..MAX_ROOTS)
        val size = items.sumOf { it.toByteArray(Charsets.UTF_8).size + 2 } +
            title.toByteArray(Charsets.UTF_8).size + 32
        return op(code, size) {
            u32(request).str(title).u16(items.size)
            items.forEach { str(it) }
        }
    }
}
