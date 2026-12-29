package online.ta13.lintel.bt

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothClass
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.bridge.JniCodec
import java.io.IOException
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/**
 * Secure RFCOMM sockets, pumped into a native session. Every link that was opened
 * is closed with op 4 exactly once, whatever ended it.
 */
class BluetoothLinks(
    private val context: Context,
    /** The controller's counter: event 15 carries the request, which must be unique. */
    private val nextRequest: () -> Int,
    private val pairedSession: () -> NativeBridge.Session?,
    private val acceptSession: () -> NativeBridge.Session?,
) {
    private val links = AtomicInteger(1)
    private val sockets = ConcurrentHashMap<Int, BluetoothSocket>()
    private val inFlight = ConcurrentHashMap.newKeySet<String>()
    private val dialing = ConcurrentHashMap<String, BluetoothSocket>()
    private val activeMacs = ConcurrentHashMap.newKeySet<String>()
    @Volatile private var server: BluetoothServerSocket? = null

    fun permitted(): Boolean = Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
        ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) ==
        PackageManager.PERMISSION_GRANTED

    private fun adapter() = context.getSystemService(BluetoothManager::class.java)?.adapter

    @SuppressLint("MissingPermission")
    fun listen() {
        if (server != null || !permitted()) return
        val socket = try {
            adapter()?.takeIf { it.isEnabled }?.listenUsingRfcommWithServiceRecord("Lintel", SERVICE)
        } catch (_: IOException) {
            null
        } catch (_: SecurityException) {
            null
        } ?: return
        server = socket
        thread("accept") {
            try {
                while (server === socket) {
                    val accepted = socket.accept()
                    attach(accepted, dialer = false, mac = accepted.remoteDevice?.address)
                }
            } catch (_: IOException) {
                if (server === socket) server = null
            }
        }
    }

    /** Tries each bonded computer or phone strictly on the paired session, deduped by MAC. */
    @SuppressLint("MissingPermission")
    fun dialBonded() {
        if (!permitted() || pairedSession() == null) return
        val devices = try {
            adapter()?.takeIf { it.isEnabled }?.bondedDevices.orEmpty().filter {
                val major = it.bluetoothClass?.majorDeviceClass
                major == BluetoothClass.Device.Major.COMPUTER || major == BluetoothClass.Device.Major.PHONE
            }
        } catch (_: SecurityException) {
            return
        }
        devices.forEach { device ->
            val mac = device.address ?: return@forEach
            if (activeMacs.contains(mac) || !inFlight.add(mac)) return@forEach
            try {
                thread("dial") {
                    var socket: BluetoothSocket? = null
                    try {
                        if (pairedSession() == null) return@thread
                        socket = device.createRfcommSocketToServiceRecord(SERVICE)
                        dialing[mac] = socket
                        socket.connect()
                        dialing.remove(mac)
                        attach(socket, dialer = true, mac = mac)
                    } catch (_: IOException) {
                        close(socket)
                    } catch (_: SecurityException) {
                        close(socket)
                    } finally {
                        dialing.remove(mac)
                        inFlight.remove(mac)
                    }
                }
            } catch (_: Throwable) {
                inFlight.remove(mac)
            }
        }
    }

    private fun attach(socket: BluetoothSocket, dialer: Boolean, mac: String?) {
        val target = if (dialer) pairedSession() else acceptSession()
        val link = links.getAndIncrement()
        val command = JniCodec.bluetoothOpen(nextRequest(), link, dialer)
        if (target == null || NativeBridge.command(target, command) != 0) return close(socket)
        sockets[link] = socket
        if (mac != null) activeMacs.add(mac)
        val closed = AtomicBoolean()
        val drop = {
            if (closed.compareAndSet(false, true)) {
                sockets.remove(link)
                if (mac != null) activeMacs.remove(mac)
                close(socket)
                NativeBridge.command(target, JniCodec.bluetoothClose(link))
            }
        }
        try {
            thread("rx") { receive(target, link, socket, closed); drop() }
            thread("tx") { send(target, link, socket, closed); drop() }
        } catch (_: Throwable) {
            drop()
        }
    }

    private fun receive(to: NativeBridge.Session, link: Int, socket: BluetoothSocket, closed: AtomicBoolean) {
        val bytes = ByteArray(SIZE)
        val buffer = ByteBuffer.allocateDirect(SIZE)
        try {
            val input = socket.inputStream
            while (!closed.get()) {
                val count = input.read(bytes)
                if (count < 0) return
                buffer.clear()
                buffer.put(bytes, 0, count)
                var offset = 0
                // A short or zero count offers the remainder again.
                while (offset < count && !closed.get()) {
                    val taken = NativeBridge.bluetoothReceived(to, link, buffer, offset, count - offset)
                    if (taken < 0) return
                    offset += taken
                }
            }
        } catch (_: IOException) {
            // The socket ended.
        }
    }

    private fun send(from: NativeBridge.Session, link: Int, socket: BluetoothSocket, closed: AtomicBoolean) {
        val bytes = ByteArray(SIZE)
        val buffer = ByteBuffer.allocateDirect(SIZE)
        try {
            val output = socket.outputStream
            while (!closed.get()) {
                val count = NativeBridge.bluetoothToSend(from, link, buffer, 0, SIZE)
                if (count < 0) return
                if (count == 0) continue
                buffer.clear()
                buffer.get(bytes, 0, count)
                output.write(bytes, 0, count)
            }
        } catch (_: IOException) {
            // The socket ended.
        }
    }

    fun stop() {
        val listening = server
        server = null
        try {
            listening?.close()
        } catch (_: IOException) {
            // Already closed.
        }
        // Cancel any in-flight connect() attempts and close active pumps.
        dialing.values.forEach(::close)
        dialing.clear()
        sockets.values.forEach(::close)
    }

    private fun close(socket: BluetoothSocket?) {
        try {
            socket?.close()
        } catch (_: IOException) {
            // Already closed.
        }
    }

    private fun thread(name: String, body: () -> Unit) {
        Thread(body, "lintel-bt-$name").apply { isDaemon = true }.start()
    }

    private companion object {
        /** Lintel's RFCOMM service. Not yet in docs/protocol.md: Windows must use the same. */
        val SERVICE: UUID = UUID.fromString("7c1a2f64-9b3e-4d8a-a5c1-4c494e54454c")
        const val SIZE = 16 * 1024
    }
}
