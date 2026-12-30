package online.ta13.lintel.update

import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.ui.theme.LintelStringsAr
import online.ta13.lintel.ui.theme.LintelStringsEn
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.file.Files
import java.security.MessageDigest

/** The Kotlin half: what crosses from Rust, the copy, the hosts, and local folders. */
class UpdateTest {
    private val apk = ByteArray(200_000) { (it % 251).toByte() }

    private fun release(version: String = "2.0.0", build: Long = 2_000_000L, bytes: ByteArray = apk) =
        Release(version, build, "Lintel.apk", bytes.size.toLong(), MessageDigest.getInstance("SHA-256").digest(bytes))

    private fun faultOf(action: () -> Unit): Fault =
        assertThrows(UpdateException::class.java) { action() }.fault

    /** The same bytes as `a_good_release_crosses_whole…` in lintel-jni/src/update.rs. */
    @Test
    fun theAnswerOfTheRustCoreIsRead() {
        val text = "2.0.0Lintel.apk".encodeToByteArray()
        val answer = ByteBuffer.allocate(50 + text.size).put(0).putLong(2_000_000L).putLong(513L)
            .put(ByteArray(32) { 0xab.toByte() }).put(5).put(text).array()
        val read = UpdateVerifier.read(answer)
        assertEquals(listOf("2.0.0", 2_000_000L, "Lintel.apk", 513L), listOf(read.version, read.build, read.name, read.size))
        assertTrue(read.matches(513L, ByteArray(32) { 0xab.toByte() }))
        assertFalse(read.matches(512L, ByteArray(32) { 0xab.toByte() }))
        for (cut in 0 until 56) faultOf { UpdateVerifier.read(answer.copyOf(cut).also { if (cut == 1) it[0] = 2 }) }
        val codes = (1..8).map { code -> faultOf { UpdateVerifier.read(byteArrayOf(code.toByte())) } }
        assertEquals(
            listOf(
                Fault.NoKey, Fault.NotGenuine, Fault.NotGenuine, Fault.WrongTarget,
                Fault.UpToDate, Fault.Older, Fault.Damaged, Fault.NeedsStep,
            ),
            codes,
        )
    }

    @Test
    fun onlyTheSignedBytesAreCopied() {
        val out = ByteArrayOutputStream()
        val percents = mutableListOf<Int>()
        UpdateVerifier.copy(release(), ByteArrayInputStream(apk), out, percents::add)
        assertArrayEquals(apk, out.toByteArray())
        assertEquals(100, percents.last())
        val changed = apk.copyOf().also { it[100_000] = 0x7f }
        for (bad in listOf(changed, apk.copyOf(apk.size - 1), apk + 1, ByteArray(0))) {
            assertEquals(Fault.Damaged, faultOf { UpdateVerifier.copy(release(), ByteArrayInputStream(bad), ByteArrayOutputStream()) })
        }
        val endless = object : InputStream() {
            override fun read() = 0
            override fun read(b: ByteArray, off: Int, len: Int) = len
        }
        val bounded = ByteArrayOutputStream()
        assertEquals(Fault.Damaged, faultOf { UpdateVerifier.copy(release(), endless, bounded) })
        assertTrue(bounded.size() <= apk.size)
        assertEquals(Fault.Damaged, faultOf { readAtMost(endless, 64) })
        assertEquals(64, readAtMost(ByteArrayInputStream(ByteArray(64)), 64).size)
    }

    @Test
    fun onlyHttpsOnTheListedHostsIsAsked() {
        assertTrue(UpdateNet.allowed(UpdateNet.latest("manifest.json")))
        assertTrue(UpdateNet.allowed(UpdateNet.asset(release())))
        assertTrue(UpdateNet.allowed("https://release-assets.githubusercontent.com/a?sp=r&sig=x%2B"))
        listOf(
            "http://github.com/a", "https://github.com", "https://github.com.evil.example/a", "https://evil.example/a",
            "https://github.com@evil.example/a", "https://github.com:444/a", "https://GITHUB.com/a", "//github.com/a",
            "/relative", "https://github.com/a b", "https://github.com/a\nX: y", "https://gist.github.com/a", "",
        ).forEach { assertFalse(it, UpdateNet.allowed(it)) }
    }

    /** The promise behind "offline": one file, and nothing beside it. */
    @Test
    fun noOtherFileCanReachTheInternet() {
        val words = Regex("""HttpURLConnection|HttpsURLConnection|java\.net\.URL\b|DownloadManager|WebView|okhttp|https://""")
        val sources = File("src/main/java").walk().filter { it.extension == "kt" }.toList()
        assertTrue(sources.size > 50)
        // The signature's link: one fixed address, handed to the browser. Lintel asks nothing there.
        val link = """Intent(Intent.ACTION_VIEW, Uri.parse("https://ta13.online"))"""
        // The PC's own page: only an address on this network passes, and the browser opens it.
        val local = """https://(\d{1,3}(?:\.\d{1,3}){3}):"""
        fun code(file: File) = file.readText().let {
            when (file.name) {
                "Brand.kt" -> it.replaceFirst(link, "")
                "PortalLink.kt" -> it.replaceFirst(local, "")
                else -> it
            }
        }
        assertEquals(listOf("UpdateNet.kt"), sources.filter { words.containsMatchIn(code(it)) }.map { it.name })
    }

    @Test
    fun receivedFoldersGiveTheNewestGenuineRelease() {
        val root = Files.createTempDirectory("lintel-update").toFile()
        try {
            fun folder(name: String, whole: Boolean = true) = File(root, name).apply {
                mkdirs()
                File(this, UpdateFiles.MANIFEST).writeText(name)
                File(this, UpdateFiles.SIGNATURE).writeText("s")
                if (whole) File(this, "Lintel.apk").writeBytes(apk)
            }
            val folders = listOf(folder("2"), folder("3"), folder("9", whole = false), folder("bad"), File(root, "none"))
            val judge: Judge = { manifest, _ ->
                val major = manifest.decodeToString().toLongOrNull() ?: throw UpdateException(Fault.NotGenuine)
                release("$major.0.0", major * 1_000_000)
            }
            val best = UpdateFiles.newest(folders, judge)
            assertEquals("3.0.0", best?.release?.version)
            assertArrayEquals(apk, best?.apk?.invoke()?.use { it.readBytes() })
            assertNull(UpdateFiles.newest(listOf(File(root, "none"), folder("bad")), judge))
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun threeFilesArePickedInAnyOrder() {
        fun file(name: String): Pair<String, Opener> = name to { ByteArrayInputStream(name.encodeToByteArray()) }
        val judge: Judge = { manifest, signature ->
            assertEquals("manifest.json" to "manifest (1).sig", manifest.decodeToString() to signature.decodeToString())
            release()
        }
        val all = listOf(file("Lintel-v2.0.0-android-arm64.apk"), file("manifest (1).sig"), file("manifest.json"))
        assertEquals("2.0.0", UpdateFiles.choose(all, judge).release.version)
        for (missing in all) assertEquals(Fault.Beside, faultOf { UpdateFiles.choose(all - missing, judge) })
    }

    @Test
    fun everyFaultIsSaidInBothLanguages() {
        for (fault in Fault.entries) for (lang in LintelLang.entries) {
            assertFalse(fault.key, LintelStrings.get(lang, fault.key).startsWith("update."))
        }
        fun keys(table: Map<String, String>) = table.keys.filter { it.startsWith("update.") }.sorted()
        assertEquals(keys(LintelStringsEn), keys(LintelStringsAr))
        assertFalse(LintelStringsEn.values.plus(LintelStringsAr.values).any { it.contains('\u2066') })
    }
}
