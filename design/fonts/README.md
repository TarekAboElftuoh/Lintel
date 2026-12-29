# Fonts

Cairo 400/600/700 for all UI text; Archivo 500 at width 112 for the speed
figure, SAS code and Latin numerals. Both are SIL OFL 1.1. Plus Jakarta Sans is
dropped (decision U5). The portal uses system fonts.

The built TTFs and their licences are committed here, and
`crates/lintel-app/build.rs` embeds any `*.ttf` it finds. To rebuild them:

1. Get `Cairo[slnt,wght].ttf` and `Archivo[wdth,wght].ttf` with their `OFL.txt`
   from the `upstream` folders in `manifest.json`. Save the licences as
   `OFL-Cairo.txt` and `OFL-Archivo.txt` next to them.
2. `python design/fonts/build_fonts.py <folder>` (needs fontTools).
