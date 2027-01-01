package online.ta13.lintel.ui

import android.content.Context
import android.provider.Settings
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import kotlinx.coroutines.delay
import online.ta13.lintel.ui.theme.LintelMotion

/** Animations are off in the system: a change of state is instant. */
internal fun animationsOff(context: Context): Boolean =
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

@Composable
internal fun rememberStill(): Boolean {
    val context = LocalContext.current
    return remember { animationsOff(context) }
}

/** Fades in once, from [travel] below its place. With [wanted] false it is simply there. */
@Composable
internal fun Modifier.appears(wanted: Boolean, ms: Int, travel: Dp): Modifier {
    val still = rememberStill()
    val seen = remember { Animatable(if (wanted && !still) 0f else 1f) }
    LaunchedEffect(Unit) { seen.animateTo(1f, tween(ms, easing = LintelMotion.Ease)) }
    return graphicsLayer {
        alpha = seen.value
        translationY = (1f - seen.value) * travel.toPx()
    }
}

/** The last digit's turn, then a rest: only after it the name may appear. */
internal const val LOCK_TOTAL_MS = LintelMotion.LOCK_MS + 5 * LintelMotion.LOCK_STEP_MS + LintelMotion.LOCK_HOLD_MS

/**
 * True while the compared code locks in, from the moment both sides matched. Never for a
 * pairing that showed no code here, nor again after the screen was turned.
 */
@Composable
internal fun codeLocksIn(session: SasSession?): Boolean {
    val still = rememberStill()
    val matched = session?.mutualMatched == true
    // By the code alone: the match itself changes the session, and so does a new name.
    var over by remember(session?.code) { mutableStateOf(session == null || matched) }
    LaunchedEffect(session?.code, matched) {
        if (!matched || over) return@LaunchedEffect
        if (!still) delay(LOCK_TOTAL_MS.toLong())
        over = true
    }
    return matched && !over && !still
}
