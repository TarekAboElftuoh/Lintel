package online.ta13.lintel.update

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors

/** Where the updater stands. Every step forward is a press of the user. */
sealed interface UpdateStep {
    data object Idle : UpdateStep
    data object Checking : UpdateStep
    data class Found(val version: String, val size: Long, val local: Boolean) : UpdateStep
    data class Loading(val version: String, val percent: Int) : UpdateStep

    /** [allow]: Android must first let Lintel install apps. */
    data class Ready(val version: String, val allow: Boolean = false) : UpdateStep
    data class Installing(val version: String) : UpdateStep
    data class Failed(val fault: Fault) : UpdateStep
}

/**
 * The signed updater (decisions D1 and D4). Apart from the engine: it has its own thread, and
 * nothing of it runs in the background. Its state is touched on the main thread only.
 */
class Updater private constructor(private val context: Context) {
    var step by mutableStateOf<UpdateStep>(UpdateStep.Idle)
        private set

    private val main = Handler(Looper.getMainLooper())
    private val work = Executors.newSingleThreadExecutor()
    private val prefs = context.getSharedPreferences("lintel_update", Context.MODE_PRIVATE)

    /** App-private, and laid out like a release, so that it is judged again when it is used. */
    private val stage = File(context.noBackupFilesDir, "update")
    private var offer: Offer? = null

    /** Number of the newest piece of work; an older one that ends late changes nothing. */
    private var wanted = 0

    private val working: Boolean
        get() = step is UpdateStep.Checking || step is UpdateStep.Loading || step is UpdateStep.Installing

    private fun judge(manifest: ByteArray, signature: ByteArray): Release =
        UpdateVerifier.admit(manifest, signature, Installer.installedBuild(context), prefs.getLong(HIGHEST, 0L))

    private fun run(job: (number: Int) -> UpdateStep?) {
        val number = ++wanted
        work.execute {
            val next = try {
                job(number)
            } catch (stopped: UpdateException) {
                UpdateStep.Failed(stopped.fault)
            } catch (_: IOException) {
                UpdateStep.Failed(Fault.Disk)
            } catch (_: RuntimeException) {
                // A document provider or the package manager gave up.
                UpdateStep.Failed(Fault.Disk)
            }
            main.post { if (number == wanted && next != null) step = next }
        }
    }

    private fun found(new: Offer): UpdateStep {
        main.post { offer = new }
        return UpdateStep.Found(new.release.version, new.release.size, local = new.apk != null)
    }

    /** At launch: this version runs, so it is the floor, and its own APK is no longer needed. */
    fun tidy() = work.execute {
        val installed = Installer.installedBuild(context)
        if (installed > prefs.getLong(HIGHEST, 0L)) prefs.edit { putLong(HIGHEST, installed) }
        if (stage.exists() && staged() == null) stage.deleteRecursively()
    }

    private fun staged(): Offer? = UpdateFiles.newest(listOf(stage), ::judge)

    /**
     * One press, one question to GitHub, unless a verified APK already waits. Without an
     * answer from there, a release among the received files will do.
     */
    fun check() {
        if (working) return
        step = UpdateStep.Checking
        run {
            staged()?.let { return@run UpdateStep.Ready(it.release.version) }
            try {
                val raw = UpdateNet.small(UpdateNet.latest(UpdateFiles.MANIFEST), UpdateVerifier.MAX_MANIFEST)
                val proof = UpdateNet.small(UpdateNet.latest(UpdateFiles.SIGNATURE), UpdateVerifier.SIGNATURE_LEN)
                found(Offer(judge(raw, proof), raw, proof, apk = null))
            } catch (refused: UpdateException) {
                UpdateFiles.received(context, ::judge)?.let(::found) ?: throw refused
            }
        }
    }

    fun picked(uris: List<Uri>) {
        if (working || uris.isEmpty()) return
        run { number -> fetch(UpdateFiles.picked(context, uris, ::judge), number) }
    }

    /** The second press: download, or copy what was received. */
    fun get() {
        val chosen = offer ?: return
        if (working) return
        step = UpdateStep.Loading(chosen.release.version, 0)
        run { number -> fetch(chosen, number) }
    }

    private fun fetch(from: Offer, number: Int): UpdateStep {
        val release = from.release
        stage.deleteRecursively()
        if (!stage.mkdirs()) throw UpdateException(Fault.Disk)
        try {
            val moved = { percent: Int ->
                main.post { if (number == wanted) step = UpdateStep.Loading(release.version, percent) }
                Unit
            }
            File(stage, release.name).outputStream().use { out ->
                if (from.apk != null) {
                    from.apk.invoke().use { UpdateVerifier.copy(release, it, out, moved) }
                } else {
                    UpdateNet.get(UpdateNet.asset(release)) { UpdateVerifier.copy(release, it, out, moved) }
                }
                out.fd.sync()
            }
            // Last, so that a folder with a manifest always has its whole APK.
            File(stage, UpdateFiles.SIGNATURE).writeBytes(from.signature)
            File(stage, UpdateFiles.MANIFEST).writeBytes(from.manifest)
        } catch (failed: Exception) {
            stage.deleteRecursively()
            throw failed
        }
        return UpdateStep.Ready(release.version)
    }

    fun install() {
        val ready = step as? UpdateStep.Ready ?: return
        if (!Installer.allowed(context)) {
            // Asked for once more by the button; the file waits, also if the app is closed.
            if (ready.allow) Installer.askPermission(context)
            step = ready.copy(allow = true)
            return
        }
        step = UpdateStep.Installing(ready.version)
        run {
            val kept = staged() ?: throw UpdateException(Fault.Damaged)
            Installer.install(context, File(stage, kept.release.name), kept.release)
            // The system asks now. After a "no" it can be pressed again.
            UpdateStep.Ready(ready.version)
        }
    }

    /**
     * The sheet was closed: what was found or refused is read, and the next look starts
     * afresh. Work that runs, and a file that is ready, stay.
     */
    fun left() {
        if (step is UpdateStep.Found || step is UpdateStep.Failed) step = UpdateStep.Idle
    }

    /** Back in the app, maybe from the settings page that gives the permission. */
    fun returned() {
        val ready = step as? UpdateStep.Ready ?: return
        if (ready.allow && Installer.allowed(context)) step = ready.copy(allow = false)
    }

    internal fun fail(fault: Fault) {
        wanted++
        step = UpdateStep.Failed(fault)
    }

    companion object {
        private const val HIGHEST = "highest"

        @SuppressLint("StaticFieldLeak") // Holds the application context only.
        private var instance: Updater? = null

        fun get(context: Context): Updater =
            instance ?: Updater(context.applicationContext).also { instance = it }
    }
}
