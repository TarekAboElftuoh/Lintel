package online.ta13.lintel.ui.theme

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.fibre.RouteKind

/** Draws a 24-unit outline with 2-unit round strokes. Never mirrored. */
@Composable
fun LintelIcon(data: String, tint: Color, modifier: Modifier = Modifier, size: Dp = 20.dp) {
    val path = remember(data) { PathParser().parsePathString(data).toPath() }
    Canvas(modifier.size(size)) {
        scale(this.size.width / GRID, pivot = Offset.Zero) {
            drawPath(path, tint, style = Stroke(width = 2f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

private const val GRID = 24f

/** Path data: Tabler Icons (MIT, `design/icons-licence.txt`), as in `ui/icons.slint`. */
object LintelIcons {
    const val Connect =
        "M7 12l5 5l-1.5 1.5a3.536 3.536 0 1 1 -5 -5l1.5 -1.5M17 12l-5 -5l1.5 -1.5a3.536 3.536 0 1 1 5 5l-1.5 1.5M3 21l2.5 -2.5M18.5 5.5l2.5 -2.5M10 11l-2 2M13 14l-2 2"
    const val Receive =
        "M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2 -2v-2M7 11l5 5l5 -5M12 4v12"
    const val History =
        "M12 8v4l2 2M3.05 11a9 9 0 1 1 .5 4M3.05 20v-5h5"
    const val Offline =
        "M5.657 5.615a9 9 0 1 0 12.717 12.739M20.046 16.032a9 9 0 0 0 -12.066 -12.084M3.6 9h5.4M13 9h7.4M3.6 15h11.4M19 15h1.4M11.5 3a17 17 0 0 0 -1.493 3.022M9.16 9.167c-.68 4.027 .1 8.244 2.34 11.833M12.5 3a16.98 16.98 0 0 1 2.549 8.005M14.842 14.823a16.98 16.98 0 0 1 -2.342 6.177M3 3l18 18"
    const val Phone =
        "M6 5a2 2 0 0 1 2 -2h8a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2zM11 4h2M12 16.7v.6"
    const val Laptop =
        "M3 19h18M5 7a1 1 0 0 1 1 -1h12a1 1 0 0 1 1 1v8a1 1 0 0 1 -1 1h-12a1 1 0 0 1 -1 -1z"
    const val Nearby =
        "M12 11.7v.6M14.828 9.172a4 4 0 0 1 0 5.656M17.657 6.343a8 8 0 0 1 0 11.314M9.168 14.828a4 4 0 0 1 0 -5.656M6.337 17.657a8 8 0 0 1 0 -11.314"
    const val Send =
        "M10 14l11 -11M21 3l-6.5 18a.55 .55 0 0 1 -1 0l-3.5 -7l-7 -3.5a.55 .55 0 0 1 0 -1l18 -6.5"
    const val Plus =
        "M12 5v14M5 12h14"
    const val Close =
        "M18 6l-12 12M6 6l12 12"
    const val File =
        "M14 3v4a1 1 0 0 0 1 1h4M17 21h-10a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2h7l5 5v11a2 2 0 0 1 -2 2z"
    const val FilePlus =
        "M14 3v4a1 1 0 0 0 1 1h4M17 21h-10a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2h7l5 5v11a2 2 0 0 1 -2 2zM12 11v6M9 14h6"
    const val FolderPlus =
        "M12 19h-7a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2h4l3 3h7a2 2 0 0 1 2 2v3.5M16 19h6M19 16v6"
    const val Folder =
        "M5 4h4l3 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2"
    const val ArrowUp =
        "M12 5l0 14M18 11l-6 -6M6 11l6 -6"
    const val ArrowDown =
        "M12 5l0 14M18 13l-6 6M6 13l6 6"
    const val Pencil =
        "M4 20h4l10.5 -10.5a2.828 2.828 0 1 0 -4 -4l-10.5 10.5v4M13.5 6.5l4 4"
    const val Check =
        "M5 12l5 5l10 -10"
    const val Text =
        "M9 5h-2a2 2 0 0 0 -2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-12a2 2 0 0 0 -2 -2h-2M9 5a2 2 0 0 1 2 -2h2a2 2 0 0 1 2 2a2 2 0 0 1 -2 2h-2a2 2 0 0 1 -2 -2zM9 12h6M9 16h6"
    const val Clipboard =
        "M9 5h-2a2 2 0 0 0 -2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-12a2 2 0 0 0 -2 -2h-2M9 5a2 2 0 0 1 2 -2h2a2 2 0 0 1 2 2a2 2 0 0 1 -2 2h-2a2 2 0 0 1 -2 -2z"
    const val Photo =
        "M14.7 8h.6M3 6a3 3 0 0 1 3 -3h12a3 3 0 0 1 3 3v12a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3zM3 16l5 -5c.928 -.893 2.072 -.893 3 0l5 5M14 14l1 -1c.928 -.893 2.072 -.893 3 0l3 3"
    const val Movie =
        "M4 6a2 2 0 0 1 2 -2h12a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2zM8 4v16M16 4v16M4 8h4M4 16h4M4 12h16M16 8h4M16 16h4"
    const val Wifi =
        "M11.7 18h.6M9.172 15.172a4 4 0 0 1 5.656 0M6.343 12.343a8 8 0 0 1 11.314 0M3.515 9.515c4.686 -4.687 12.284 -4.687 17 0"
    const val Usb =
        "M10 19a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M12 17v-11.5M7 10v3l5 3M12 14.5l5 -2v-2.5M16 10h2v-2h-2zM6 9a1 1 0 1 0 2 0a1 1 0 1 0 -2 0M10 5.5h4l-2 -2.5z"
    const val Direct =
        "M18.364 19.364a9 9 0 1 0 -12.728 0M15.536 16.536a5 5 0 1 0 -7.072 0M11 13a1 1 0 1 0 2 0a1 1 0 1 0 -2 0"
    const val Bluetooth =
        "M7 8l10 8l-5 4v-16l5 4l-10 8"
    const val Qr =
        "M4 5a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1zM7 16.7v.6M14 5a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1zM7 6.7v.6M4 15a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v4a1 1 0 0 1 -1 1h-4a1 1 0 0 1 -1 -1zM17 6.7v.6M14 14h3M20 13.7v.6M14 14v3M14 20h3M17 17h3M20 17v3"
    const val Code =
        "M12 10v4M10 13l4 -2M10 11l4 2M5 10v4M3 13l4 -2M3 11l4 2M19 10v4M17 13l4 -2M17 11l4 2"
    const val Browser =
        "M4 5a1 1 0 0 1 1 -1h14a1 1 0 0 1 1 1v14a1 1 0 0 1 -1 1h-14a1 1 0 0 1 -1 -1zM4 8h16M8 4v4"
    const val Shield =
        "M11.46 20.846a12 12 0 0 1 -7.96 -14.846a12 12 0 0 0 8.5 -3a12 12 0 0 0 8.5 3a12 12 0 0 1 -.09 7.06M15 19l2 2l4 -4"
    const val Bell =
        "M10 5a2 2 0 1 1 4 0a7 7 0 0 1 4 6v3a4 4 0 0 0 2 3h-16a4 4 0 0 0 2 -3v-3a7 7 0 0 1 4 -6M9 17v1a3 3 0 0 0 6 0v-1"
    const val CopyCheck =
        "M7 9.667a2.667 2.667 0 0 1 2.667 -2.667h8.666a2.667 2.667 0 0 1 2.667 2.667v8.666a2.667 2.667 0 0 1 -2.667 2.667h-8.666a2.667 2.667 0 0 1 -2.667 -2.667zM4.012 16.737a2 2 0 0 1 -1.012 -1.737v-10c0 -1.1 .9 -2 2 -2h10c.75 0 1.158 .385 1.5 1M11 14l2 2l4 -4"
    const val Done =
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0M9 12l2 2l4 -4"
    const val Language =
        "M4 5h7M9 3v2c0 4.418 -2.239 8 -5 8M5 9c0 2.144 2.952 3.908 6.7 4M12 20l4 -9l4 9M19.1 18h-6.2"

    /** Routes in protocol order. */
    val routes = listOf(Wifi, Usb, Direct, Bluetooth)

    /**
     * Peers do not announce what they are. A phone pairs with the Windows app,
     * so a paired device is a computer; an unpaired one gets no claim.
     */
    const val Settings =
        "M14 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M4 6h10M18 6h2M6 12a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M4 12h2M10 12h10M15 18a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M4 18h11M19 18h1"
    const val Refresh =
        "M20 11a8.1 8.1 0 0 0 -15.5 -2M4 5v4h4M4 13a8.1 8.1 0 0 0 15.5 2M20 19v-4h-4"

    fun route(kind: RouteKind): String = when (kind) {
        RouteKind.WIFI -> Wifi
        RouteKind.USB -> Usb
        RouteKind.DIRECT -> Direct
        RouteKind.BLUETOOTH -> Bluetooth
    }

    fun device(paired: Boolean): String = if (paired) Laptop else Nearby

    fun item(name: String): String = when (name.substringAfterLast('.', "").lowercase()) {
        "jpg", "jpeg", "png", "heic", "webp", "gif", "avif", "dng" -> Photo
        "mp4", "mov", "mkv", "webm", "avi", "3gp", "m4v" -> Movie
        else -> File
    }
}
