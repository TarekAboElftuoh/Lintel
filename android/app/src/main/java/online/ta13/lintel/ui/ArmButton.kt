package online.ta13.lintel.ui

import android.os.SystemClock
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.delay
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelMotion

/** Two taps with time between them: a double tap is one decision, not two. */
internal class ArmGuard(private val clock: () -> Long = SystemClock::uptimeMillis) {
    private var armedAt: Long? = null

    /** True when this tap confirms an earlier one. */
    fun tap(): Boolean {
        val now = clock()
        val since = armedAt?.let { now - it }
        return when {
            since == null || since >= LintelMotion.ARM_MS -> {
                armedAt = now
                false
            }
            since < LintelMotion.ARM_SETTLE_MS -> false
            else -> {
                armedAt = null
                true
            }
        }
    }

    fun disarm() {
        armedAt = null
    }
}

/** The guard in front of anything that destroys: the first tap only arms it. */
@Composable
internal fun ArmButton(label: String, sure: String, modifier: Modifier = Modifier, onConfirm: () -> Unit) {
    val guard = remember { ArmGuard() }
    var armed by remember { mutableStateOf(false) }
    if (armed) {
        LaunchedEffect(Unit) {
            delay(LintelMotion.ARM_MS)
            guard.disarm()
            armed = false
        }
    }
    Box(modifier, propagateMinConstraints = true) {
        // Room for the longer label from the start, so nothing moves under the finger.
        val room = Modifier.alpha(0f).focusProperties { canFocus = false }.clearAndSetSemantics {}
        SecondaryButton(label, room) {}
        SecondaryButton(sure, room) {}
        SecondaryButton(
            label = if (armed) sure else label,
            modifier = Modifier.matchParentSize().semantics { liveRegion = LiveRegionMode.Polite },
            borderColor = if (armed) LintelColors.Danger else LintelColors.EdgeQuiet,
            textColor = if (armed) LintelColors.OnMain else LintelColors.Text,
            fillColor = if (armed) LintelColors.Danger else LintelColors.Well,
        ) {
            val confirmed = guard.tap()
            armed = !confirmed
            if (confirmed) onConfirm()
        }
    }
}
