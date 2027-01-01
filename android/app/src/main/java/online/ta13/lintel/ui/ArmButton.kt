package online.ta13.lintel.ui

import android.os.SystemClock
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import kotlin.math.ceil
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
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

/** The share of the armed time that is left, [nanos] after the first tap. */
internal fun armLeft(nanos: Long): Float = (1f - nanos / (LintelMotion.ARM_MS * 1_000_000f)).coerceIn(0f, 1f)

/** The guard in front of anything that destroys: the first tap only arms it. */
@Composable
internal fun ArmButton(label: String, sure: String, modifier: Modifier = Modifier, onConfirm: () -> Unit) {
    val guard = remember { ArmGuard() }
    var armed by remember { mutableStateOf(false) }
    val left = remember { mutableFloatStateOf(1f) }
    val still = rememberStill()
    if (armed) {
        LaunchedEffect(Unit) {
            // Time itself, not motion: counted in frames, so it is as true with animations off.
            launch {
                left.floatValue = 1f
                val from = withFrameNanos { it }
                while (true) {
                    val now = armLeft(withFrameNanos { it } - from)
                    // With animations off it goes in three steps, as on Windows and Web.
                    left.floatValue = if (still) ceil(now * 3f) / 3f else now
                }
            }.also { line ->
                delay(LintelMotion.ARM_MS)
                line.cancel()
            }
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
            textColor = if (armed) LintelColors.Danger else LintelColors.Text,
            fillColor = if (armed) LintelColors.DangerWell else LintelColors.Well,
            left = if (armed) left::floatValue else null,
        ) {
            val confirmed = guard.tap()
            if (!armed) left.floatValue = 1f
            armed = !confirmed
            if (confirmed) onConfirm()
        }
    }
}
