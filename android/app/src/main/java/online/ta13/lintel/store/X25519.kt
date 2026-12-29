package online.ta13.lintel.store

/**
 * X25519 base-point multiplication (RFC 7748), a constant-time port of TweetNaCl.
 * Needed because platform XDH starts at API 33 and the JNI has no key generator.
 * No branch or index depends on the scalar.
 */
object X25519 {
    private val A24 = LongArray(16).also { it[0] = 0xDB41; it[1] = 1 }

    fun publicKey(private: ByteArray): ByteArray {
        require(private.size == 32) { "private key must be 32 bytes" }
        require(!isAllZero(private)) { "all-zero X25519 scalar" }
        val base = ByteArray(32).also { it[0] = 9 }
        val out = scalarMult(private, base)
        if (isAllZero(out)) {
            out.fill(0)
            throw IllegalStateException("all-zero X25519 public key")
        }
        return out
    }

    internal fun scalarMult(n: ByteArray, p: ByteArray): ByteArray {
        require(n.size == 32 && p.size == 32)
        val z = n.copyOf()
        val x = unpack(p)
        val a = LongArray(16)
        val b = x.copyOf()
        val c = LongArray(16)
        val d = LongArray(16)
        val e = LongArray(16)
        val f = LongArray(16)
        val scratch = LongArray(31)
        var inverse: LongArray? = null
        try {
            z[31] = ((z[31].toInt() and 127) or 64).toByte()
            z[0] = (z[0].toInt() and 248).toByte()
            a[0] = 1
            d[0] = 1
            for (i in 254 downTo 0) {
                val r = ((z[i ushr 3].toInt() ushr (i and 7)) and 1).toLong()
                swap(a, b, r)
                swap(c, d, r)
                add(e, a, c)
                sub(a, a, c)
                add(c, b, d)
                sub(b, b, d)
                mul(d, e, e, scratch)
                mul(f, a, a, scratch)
                mul(a, c, a, scratch)
                mul(c, b, e, scratch)
                add(e, a, c)
                sub(a, a, c)
                mul(b, a, a, scratch)
                sub(c, d, f)
                mul(a, c, A24, scratch)
                add(a, a, d)
                mul(c, c, a, scratch)
                mul(a, d, f, scratch)
                mul(d, b, x, scratch)
                mul(b, e, e, scratch)
                swap(a, b, r)
                swap(c, d, r)
            }
            inverse = invert(c, scratch)
            mul(a, a, inverse, scratch)
            return pack(a)
        } finally {
            z.fill(0)
            x.fill(0)
            a.fill(0)
            b.fill(0)
            c.fill(0)
            d.fill(0)
            e.fill(0)
            f.fill(0)
            inverse?.fill(0)
            scratch.fill(0)
        }
    }

    internal fun isAllZero(bytes: ByteArray): Boolean {
        var acc = 0
        for (b in bytes) acc = acc or (b.toInt() and 0xff)
        return acc == 0
    }

    private fun carry(o: LongArray) {
        for (i in 0 until 16) {
            o[i] += 1L shl 16
            val c = o[i] shr 16
            if (i < 15) o[i + 1] += c - 1 else o[0] += 38 * (c - 1)
            o[i] -= c shl 16
        }
    }

    private fun swap(p: LongArray, q: LongArray, bit: Long) {
        val mask = -bit
        for (i in 0 until 16) {
            val t = mask and (p[i] xor q[i])
            p[i] = p[i] xor t
            q[i] = q[i] xor t
        }
    }

    private fun pack(n: LongArray): ByteArray {
        val t = n.copyOf()
        val m = LongArray(16)
        try {
            repeat(3) { carry(t) }
            repeat(2) {
                m[0] = t[0] - 0xffed
                for (i in 1 until 15) {
                    m[i] = t[i] - 0xffff - ((m[i - 1] shr 16) and 1)
                    m[i - 1] = m[i - 1] and 0xffff
                }
                m[15] = t[15] - 0x7fff - ((m[14] shr 16) and 1)
                val borrow = (m[15] shr 16) and 1
                m[14] = m[14] and 0xffff
                swap(t, m, 1 - borrow)
            }
            return ByteArray(32) { ((t[it / 2] shr (8 * (it % 2))) and 0xff).toByte() }
        } finally {
            t.fill(0)
            m.fill(0)
        }
    }

    private fun unpack(n: ByteArray): LongArray {
        val o = LongArray(16) {
            (n[2 * it].toInt() and 0xff).toLong() + ((n[2 * it + 1].toInt() and 0xff).toLong() shl 8)
        }
        o[15] = o[15] and 0x7fff
        return o
    }

    private fun add(o: LongArray, a: LongArray, b: LongArray) {
        for (i in 0 until 16) o[i] = a[i] + b[i]
    }

    private fun sub(o: LongArray, a: LongArray, b: LongArray) {
        for (i in 0 until 16) o[i] = a[i] - b[i]
    }

    private fun mul(o: LongArray, a: LongArray, b: LongArray, t: LongArray) {
        t.fill(0)
        for (i in 0 until 16) for (j in 0 until 16) t[i + j] += a[i] * b[j]
        for (i in 0 until 15) t[i] += 38 * t[i + 16]
        t.copyInto(o, 0, 0, 16)
        carry(o)
        carry(o)
    }

    private fun invert(i: LongArray, scratch: LongArray): LongArray {
        val c = i.copyOf()
        for (a in 253 downTo 0) {
            mul(c, c, c, scratch)
            if (a != 2 && a != 4) mul(c, c, i, scratch)
        }
        return c
    }
}
