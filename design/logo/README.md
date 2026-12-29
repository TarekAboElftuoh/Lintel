# Lintel mark

A doorway woven from four light fibres, one per route (Wi-Fi, USB, direct,
Bluetooth). Each climbs a post, crosses the others over and under, and becomes
a row of the lintel: many routes, one beam. Flat colour only, no glow or gradient.

| File | Use |
|---|---|
| `lintel-mark.svg` | Mark without ground, on black, from 48 px up |
| `lintel-mark-40.svg` | The same four fibres on whole pixels at 40 px (app header) |
| `lintel-mark-small.svg` | Two-fibre redraw for 16 to 28 px, on a 16-unit grid |
| `*-mono.svg` | One colour: Android themed icon, notification icon |
| `lintel-icon.svg` | App icon with its black tile |
| `lintel-adaptive-foreground.svg` | Android adaptive icon foreground, 108 units; ground `#000000` |
| `png/` | Icon at 16 to 1024 px, and the bare mark at 512 px |
| `lintel.ico` | Windows: 16, 20, 24, 32, 40, 48, 64, 128, 256 |

Colours: `#2f9c83`, `#55cba9`, `#7fffd4`, `#e0fff6` on `#000000`. Never mirror it
in RTL, and never set it on a light surface without its tile. SVGs hold plain
filled paths, so their `d` values work as Android `pathData`.

Change `build_logo.py`, never the files it makes: `python design/logo/build_logo.py`.
