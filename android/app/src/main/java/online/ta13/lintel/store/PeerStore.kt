package online.ta13.lintel.store

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.ByteArrayInputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class StoredPeer(val id: String, val key: ByteArray, val name: String, val aesHw: Boolean = false)

/**
 * This device's static key pair and the paired peers, sealed with an Android Keystore
 * AES-GCM key in no-backup storage. Nothing here is logged. An unreadable file throws
 * rather than silently replacing the identity.
 */
class PeerStore(context: Context) {
    private val file = AtomicFile(File(context.noBackupFilesDir, FILE_NAME))

    private val privateKey: ByteArray
    val publicKey: ByteArray
    private val peers = LinkedHashMap<String, StoredPeer>()
    var tree: String? = null
        private set

    init {
        if (file.baseFile.exists()) {
            val plain = open(file.readFully())
            try {
                val input = DataInputStream(ByteArrayInputStream(plain))
                privateKey = ByteArray(32).also(input::readFully)
                publicKey = ByteArray(32).also(input::readFully)
                repeat(input.readInt()) {
                    val id = input.readUTF()
                    val key = ByteArray(32).also(input::readFully)
                    peers[id] = StoredPeer(id, key, input.readUTF())
                }
                tree = input.readUTF().ifEmpty { null }
                if (input.available() >= 8 && input.readInt() == EXT_AES_MAGIC) {
                    val flagCount = input.readInt()
                    val ids = peers.keys.toList()
                    for (i in 0 until flagCount) {
                        val aes = input.readBoolean()
                        ids.getOrNull(i)?.let { id ->
                            peers[id]?.let { peers[id] = StoredPeer(it.id, it.key, it.name, aes) }
                        }
                    }
                }
            } finally {
                plain.fill(0)
            }
        } else {
            val priv = ByteArray(32).also(SecureRandom()::nextBytes)
            privateKey = priv
            publicKey = X25519.publicKey(priv)
            save()
        }
    }

    /** Caller must wipe the returned copy after passing it to `NativeBridge.start`. */
    fun copyPrivateKey(): ByteArray = privateKey.copyOf()

    /** Oldest first, so the last one is the most recently paired. */
    fun peers(): List<StoredPeer> = peers.values.toList()

    fun peer(id: String): StoredPeer? = peers[id]

    fun add(key: ByteArray, name: String): StoredPeer {
        val old = peers.values.firstOrNull { it.key.contentEquals(key) }
        val id = old?.id ?: "p-${System.currentTimeMillis().toString(36)}-${peers.size}"
        peers.remove(id)
        // Paired again: the name it has here may be the user's own.
        val peer = StoredPeer(id, key.copyOf(), old?.name ?: name.take(MAX_NAME), old?.aesHw == true)
        peers[id] = peer
        save()
        return peer
    }

    /** Records whether a paired peer advertised hardware AES-GCM in `HELLO.caps`. */
    fun setAesHw(id: String, aesHw: Boolean) {
        val old = peers[id] ?: return
        if (old.aesHw == aesHw) return
        peers[id] = StoredPeer(old.id, old.key, old.name, aesHw)
        save()
    }

    /** Null for an unknown device or a blank name. */
    fun rename(id: String, name: String): StoredPeer? {
        val old = peers[id] ?: return null
        val given = name.trim().take(MAX_NAME).ifEmpty { return null }
        // Replacing a value keeps its place: the order says who was paired last.
        return StoredPeer(id, old.key, given, old.aesHw).also {
            peers[id] = it
            save()
        }
    }

    fun remove(id: String) {
        if (peers.remove(id) != null) save()
    }

    fun setTree(uri: String) {
        tree = uri
        save()
    }

    private fun save() {
        val treeStr = tree.orEmpty()
        var size = 32 + 32 + 4 + utfBytes(treeStr) + 8 + peers.size
        peers.values.forEach { size += utfBytes(it.id) + 32 + utfBytes(it.name) }
        val plain = ByteArray(size)
        val sealed = try {
            val fixed = FixedOutputStream(plain)
            DataOutputStream(fixed).use { out ->
                out.write(privateKey)
                out.write(publicKey)
                out.writeInt(peers.size)
                peers.values.forEach {
                    out.writeUTF(it.id)
                    out.write(it.key)
                    out.writeUTF(it.name)
                }
                out.writeUTF(treeStr)
                out.writeInt(EXT_AES_MAGIC)
                out.writeInt(peers.size)
                peers.values.forEach { out.writeBoolean(it.aesHw) }
            }
            check(fixed.written == plain.size)
            seal(plain)
        } finally {
            plain.fill(0)
        }
        val stream = file.startWrite()
        try {
            stream.write(sealed)
            file.finishWrite(stream)
        } catch (e: IOException) {
            file.failWrite(stream)
            throw e
        }
    }

    private fun wrapKey(): SecretKey {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val spec = KeyGenParameterSpec.Builder(ALIAS, purposes)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
            .apply { init(spec) }.generateKey()
    }

    /** `iv length | iv | ciphertext`; the Keystore picks the IV and binds static AAD. */
    private fun seal(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORM).apply {
            init(Cipher.ENCRYPT_MODE, wrapKey())
            updateAAD(AAD)
        }
        val iv = cipher.iv
        require(iv.size == IV_LEN)
        val body = cipher.doFinal(plain)
        return byteArrayOf(iv.size.toByte()) + iv + body
    }

    private fun open(sealed: ByteArray): ByteArray {
        require(sealed.size >= 1 + IV_LEN + TAG_LEN) { "sealed identity too short" }
        val n = sealed[0].toInt() and 0xff
        require(n == IV_LEN) { "unexpected IV length" }
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.DECRYPT_MODE, wrapKey(), GCMParameterSpec(TAG_LEN * 8, sealed, 1, n))
        cipher.updateAAD(AAD)
        return cipher.doFinal(sealed, 1 + n, sealed.size - 1 - n)
    }

    /** Writes directly into a pre-sized buffer without ever growing or copying secrets. */
    private class FixedOutputStream(private val buf: ByteArray) : OutputStream() {
        var written = 0
            private set

        override fun write(b: Int) {
            buf[written++] = b.toByte()
        }

        override fun write(b: ByteArray, off: Int, len: Int) {
            System.arraycopy(b, off, buf, written, len)
            written += len
        }
    }

    companion object {
        private const val PROVIDER = "AndroidKeyStore"
        private const val ALIAS = "lintel.identity"
        private const val FILE_NAME = "identity.bin"
        private const val TRANSFORM = "AES/GCM/NoPadding"
        private const val IV_LEN = 12
        private const val TAG_LEN = 16
        private const val MAX_NAME = 64
        private const val EXT_AES_MAGIC = 0x41455332
        private val AAD = "Lintel-Identity-v1".toByteArray(Charsets.US_ASCII)

        private fun utfBytes(s: String): Int {
            var n = 2
            for (c in s) {
                val code = c.code
                n += when {
                    code in 1..0x7f -> 1
                    code == 0 || code <= 0x7ff -> 2
                    else -> 3
                }
            }
            return n
        }

        /** Deletes the unreadable identity file and its Keystore key for user-confirmed recovery. */
        fun reset(context: Context) {
            runCatching { AtomicFile(File(context.noBackupFilesDir, FILE_NAME)).delete() }
            runCatching {
                val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
                if (store.containsAlias(ALIAS)) store.deleteEntry(ALIAS)
            }
        }
    }
}
