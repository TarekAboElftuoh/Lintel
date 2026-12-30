package online.ta13.lintel.service

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.annotation.RequiresApi
import online.ta13.lintel.MainActivity
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.ui.ClipActivity

/**
 * "Send copied text" in Quick Settings, for whoever puts it there. Android shows an app
 * what was copied only while it is in front: the tap puts [ClipActivity] there, unseen.
 */
@RequiresApi(Build.VERSION_CODES.N)
class ClipTile : TileService() {
    private fun ready(): Boolean = EngineController.get(this).run { ui.receiveSettings.clipboard && links.isNotEmpty() }

    override fun onStartListening() {
        val tile = qsTile ?: return
        tile.state = if (ready()) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.updateTile()
    }

    /** Without consent or a device, Lintel opens and shows which of the two is missing. */
    override fun onClick() {
        val target = if (ready()) ClipActivity::class.java else MainActivity::class.java
        val intent = Intent(this, target).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 2, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            collapse(intent)
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    @Suppress("DEPRECATION")
    private fun collapse(intent: Intent) = startActivityAndCollapse(intent)
}
