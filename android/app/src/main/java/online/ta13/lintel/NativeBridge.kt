package online.ta13.lintel

import android.os.ParcelFileDescriptor
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The whole JNI surface to the Rust core (`lintel_jni`).
 *
 * Contract for the Rust side:
 * - Every entrypoint is wrapped in `catch_unwind`. A panic becomes the failure value
 *   (0, negative or null); it never unwinds into the JVM.
 * - Symbols are `Java_online_ta13_lintel_NativeBridge_<name>`, static (`jclass`).
 * - A handle is an opaque u64 key into a `Mutex<HashMap<u64, Arc<Session>>>`, never a
 *   pointer. Keys are non-zero and never reused; an unknown key fails. This, not the
 *   Kotlin check, is what makes `stop` safe against a concurrent call.
 * - `transfer` and `file` are u32 bit patterns in a `jint`; negative values are valid.
 * - Buffers are direct and only borrowed for the call. The data is the range
 *   `offset until offset + length`; position and limit are not consulted.
 * - `nativeStart` releases `config` without keeping the array; it is wiped on return.
 * - No key, path, name or clipboard text is logged; key buffers are wiped before release.
 */
object NativeBridge {
    /** Returned by the `Int` calls when the session or the library is not usable. */
    const val FAILURE = -1

    /** A live native session. Only [start] creates one. */
    sealed interface Session

    private class LiveSession(val handle: Long) : Session {
        val stopped = AtomicBoolean(false)
    }

    /** False until the native library is packaged; the app still starts. */
    val isAvailable: Boolean

    init {
        isAvailable = try {
            System.loadLibrary("lintel_jni")
            true
        } catch (_: UnsatisfiedLinkError) {
            false
        } catch (_: SecurityException) {
            false
        }
    }

    /** Takes ownership of [config], which is zeroed before this returns. */
    fun start(config: ByteArray): Session? = try {
        val handle = if (isAvailable) nativeStart(config) else 0L
        if (handle != 0L) LiveSession(handle) else null
    } finally {
        config.fill(0)
    }

    /** Aborts all channels and wipes session keys. Safe to call twice. */
    fun stop(session: Session) {
        val live = session as LiveSession
        if (live.stopped.compareAndSet(false, true)) nativeStop(live.handle)
    }

    /** [command] may hold clipboard text or a PSK: it is zeroed before this returns. */
    fun command(session: Session, command: ByteArray): Int = try {
        val handle = handleOf(session)
        if (handle == null) FAILURE else nativeCommand(handle, command)
    } finally {
        command.fill(0)
    }

    /** Blocks up to [timeoutMs]; null means no event. Never call on the main thread. */
    fun <T> pollEvent(session: Session, timeoutMs: Int, decode: (ByteArray) -> T): T? {
        val handle = handleOf(session) ?: return null
        val bytes = nativePollEvent(handle, timeoutMs.coerceAtLeast(0)) ?: return null
        // May hold clipboard text or names: wiped as soon as it is decoded.
        return try {
            decode(bytes)
        } finally {
            bytes.fill(0)
        }
    }

    /**
     * Gives Rust the descriptor for one file. [descriptor] is consumed whatever the
     * result: Rust owns it once called, otherwise it is closed here.
     */
    fun openFd(
        session: Session,
        transfer: UInt,
        file: UInt,
        descriptor: ParcelFileDescriptor,
        write: Boolean,
    ): Int {
        val handle = handleOf(session) ?: return refuse(descriptor)
        val fd = try {
            descriptor.detachFd()
        } catch (_: IllegalStateException) {
            return FAILURE
        }
        return try {
            nativeOpenFd(handle, transfer.toInt(), file.toInt(), fd, write)
        } catch (_: UnsatisfiedLinkError) {
            // The symbol is missing, so native code never took the descriptor.
            refuse(ParcelFileDescriptor.adoptFd(fd))
        }
    }

    /** Passes bytes read from an RFCOMM socket. */
    fun bluetoothReceived(
        session: Session,
        link: Int,
        buffer: ByteBuffer,
        offset: Int,
        length: Int,
    ): Int {
        requireRange(buffer, offset, length)
        val handle = handleOf(session) ?: return FAILURE
        return nativeBluetoothReceived(handle, link, buffer, offset, length)
    }

    /** Fills the range with bytes to write to an RFCOMM socket; returns the count. */
    fun bluetoothToSend(
        session: Session,
        link: Int,
        buffer: ByteBuffer,
        offset: Int,
        length: Int,
    ): Int {
        requireRange(buffer, offset, length)
        require(!buffer.isReadOnly) { "buffer is read-only" }
        val handle = handleOf(session) ?: return FAILURE
        return nativeBluetoothToSend(handle, link, buffer, offset, length)
    }

    private fun handleOf(session: Session): Long? =
        (session as LiveSession).takeUnless { it.stopped.get() }?.handle

    private fun requireRange(buffer: ByteBuffer, offset: Int, length: Int) {
        require(buffer.isDirect) { "buffer is not direct" }
        require(offset >= 0 && length >= 0 && length <= buffer.capacity() - offset) {
            "range outside buffer"
        }
    }

    private fun refuse(descriptor: ParcelFileDescriptor): Int {
        try {
            descriptor.close()
        } catch (_: IOException) {
            // Nothing left to release.
        }
        return FAILURE
    }

    @JvmStatic private external fun nativeStart(config: ByteArray): Long

    @JvmStatic private external fun nativeStop(handle: Long)

    @JvmStatic private external fun nativeCommand(handle: Long, command: ByteArray): Int

    @JvmStatic private external fun nativePollEvent(handle: Long, timeoutMs: Int): ByteArray?

    @JvmStatic private external fun nativeOpenFd(
        handle: Long,
        transfer: Int,
        file: Int,
        fd: Int,
        write: Boolean,
    ): Int

    @JvmStatic private external fun nativeBluetoothReceived(
        handle: Long,
        link: Int,
        buffer: ByteBuffer,
        offset: Int,
        length: Int,
    ): Int

    @JvmStatic private external fun nativeBluetoothToSend(
        handle: Long,
        link: Int,
        buffer: ByteBuffer,
        offset: Int,
        length: Int,
    ): Int
}
