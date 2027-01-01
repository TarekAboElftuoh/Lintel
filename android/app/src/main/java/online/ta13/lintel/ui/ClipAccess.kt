package online.ta13.lintel.ui

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import online.ta13.lintel.service.CopyWatch
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelStrings

/** What the system has to allow so that copies go by themselves, all day long. */
internal object ClipAccess {
    fun staysAwake(context: Context): Boolean = Build.VERSION.SDK_INT < Build.VERSION_CODES.M ||
        context.getSystemService(PowerManager::class.java)?.isIgnoringBatteryOptimizations(context.packageName) == true

    fun openCopies(context: Context) = open(context, Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))

    /** The system's own question, answered with one tap. */
    @SuppressLint("BatteryLife")
    fun askAwake(context: Context) {
        if (staysAwake(context)) return openBattery(context)
        open(context, Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}")))
    }

    private fun openBattery(context: Context) = open(context, Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))

    private fun open(context: Context, page: Intent) {
        try {
            context.startActivity(page)
        } catch (_: ActivityNotFoundException) {
            // A system without that page.
        } catch (_: SecurityException) {
            // One that keeps it to itself.
        }
    }
}

/** Both are the system's to give or take: a tap opens the place, and the switch shows the truth. */
@Composable
internal fun ClipAccessRows(lang: LintelLang) {
    val context = LocalContext.current
    // Read again on the way back from the settings.
    val here = LocalWindowInfo.current.isWindowFocused
    if (CopyWatch.supported) {
        val copies = CopyWatch.on || (here && CopyWatch.isAllowed(context))
        ToggleRow(LintelStrings.get(lang, "clip.auto"), LintelIcons.Clipboard, copies, LintelStrings.get(lang, if (copies) "clip.auto.on" else "clip.auto.off")) {
            ClipAccess.openCopies(context)
        }
    }
    val awake = ClipAccess.staysAwake(context)
    ToggleRow(LintelStrings.get(lang, "clip.awake"), LintelIcons.Bell, awake, LintelStrings.get(lang, if (awake) "clip.awake.on" else "clip.awake.off")) {
        ClipAccess.askAwake(context)
    }
}
