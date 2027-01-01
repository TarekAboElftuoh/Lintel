package online.ta13.lintel.bridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/** What the shared clipboard needs outside the code. Without it copies are lost in silence. */
class ClipSetupTest {
    private val main = File("src/main")
    private val full = File("src/full")

    private fun elements(root: File, path: String, tag: String): List<Element> {
        val found = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File(root, path)).getElementsByTagName(tag)
        return (0 until found.length).map { found.item(it) as Element }
    }

    private fun elements(path: String, tag: String): List<Element> = elements(main, path, tag)

    private fun declared(tag: String, name: String, root: File = main): Element =
        elements(root, "AndroidManifest.xml", tag).single { it.getAttribute("android:name") == name }

    private fun Element.actions(): List<String> = getElementsByTagName("action")
        .let { all -> (0 until all.length).map { (all.item(it) as Element).getAttribute("android:name") } }

    @Test
    fun standardEditionHasNoAccessibilityService() {
        val services = elements(main, "AndroidManifest.xml", "service")
        assertTrue(services.none { it.getAttribute("android:permission") == "android.permission.BIND_ACCESSIBILITY_SERVICE" })
        assertTrue(services.none { it.actions().contains("android.accessibilityservice.AccessibilityService") })
    }

    @Test
    fun theAutomaticCopyIsDeclaredForTheSystemAloneInFullEdition() {
        val service = declared("service", ".service.CopyWatch", full)
        assertEquals("android.permission.BIND_ACCESSIBILITY_SERVICE", service.getAttribute("android:permission"))
        assertEquals(listOf("android.accessibilityservice.AccessibilityService"), service.actions())
    }

    @Test
    fun itHearsBothSignsInEveryAppAndCannotReadTheScreen() {
        val setup = elements(full, "res/xml/copy_watch.xml", "accessibility-service").single()
        val heard = setup.getAttribute("android:accessibilityEventTypes").split("|")
        assertTrue(heard.containsAll(listOf("typeAnnouncement", "typeWindowStateChanged", "typeViewClicked")))
        assertEquals("a Copy button is in any app", "", setup.getAttribute("android:packageNames"))
        assertEquals("false", setup.getAttribute("android:canRetrieveWindowContent"))
    }

    @Test
    fun sendToPcIsInTheTextMenu() {
        val activity = declared("activity", ".ui.SendTextActivity")
        assertEquals("true", activity.getAttribute("android:exported"))
        assertEquals(listOf("android.intent.action.PROCESS_TEXT"), activity.actions())
    }

    @Test
    fun aReceivedPictureCanBePasted() {
        assertTrue(elements("res/xml/file_paths.xml", "cache-path").any { it.getAttribute("path") == "clip/" })
        assertEquals("true", declared("provider", "androidx.core.content.FileProvider").getAttribute("android:grantUriPermissions"))
    }

    @Test
    fun itComesBackAfterARestartAndMayStayAwake() {
        val asked = elements("AndroidManifest.xml", "uses-permission").map { it.getAttribute("android:name").substringAfterLast('.') }
        assertTrue(asked.containsAll(listOf("RECEIVE_BOOT_COMPLETED", "FOREGROUND_SERVICE", "REQUEST_IGNORE_BATTERY_OPTIMIZATIONS")))
        val starts = declared("receiver", ".service.StartReceiver").actions().map { it.substringAfterLast('.') }
        assertEquals(listOf("BOOT_COMPLETED", "MY_PACKAGE_REPLACED"), starts)
    }

    /** The phone once emptied every picture that the core had let through. */
    @Test
    fun thePhoneTakesWhatTheCoreAndThePcSend() {
        val core = File("../../crates/lintel-core/src/clip.rs").readText()
        val pictures = Regex("""MAX_PICTURE: usize = (\d+) << 20;""").find(core)?.groupValues?.get(1)?.toInt()
        assertEquals(pictures?.shl(20), ClipGuard.limit(ClipGuard.PNG))
        val pc = File("../../crates/lintel-app/src/runtime/clipboard.rs").readText()
        val text = Regex("""MAX_CLIP_BYTES: usize = (\d+) \* 1024;""").find(pc)?.groupValues?.get(1)?.toInt()
        assertEquals(text?.times(1024), ClipGuard.limit(ClipGuard.TEXT))
    }
}
