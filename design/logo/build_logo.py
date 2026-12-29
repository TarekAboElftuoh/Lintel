"""Builds every Lintel logo file from one drawing. Needs Pillow, NumPy.

    python design/logo/build_logo.py

The mark is a doorway woven from four light fibres, one per route. Each fibre
climbs a post, crosses the others over and under, and becomes a row of the
lintel. Below 48 px it is redrawn with fewer, wider fibres on whole pixels.
"""

from pathlib import Path

import numpy as np
from PIL import Image, ImageColor, ImageDraw

HERE = Path(__file__).parent
GROUND = "#000000"
DEEP, MID, MAIN, WHITE = "#2f9c83", "#55cba9", "#7fffd4", "#e0fff6"
FIBRES = {2: [MAIN, WHITE], 3: [DEEP, MAIN, WHITE], 4: [DEEP, MID, MAIN, WHITE]}
ENDS = {2: [WHITE, MAIN], 3: [MAIN, MAIN, WHITE], 4: [MAIN, MAIN, MAIN, WHITE]}
# size: (fibres, margin, fibre width, gap), all in whole pixels.
SIZES = {
    16: (2, 1, 2, 1), 20: (2, 2, 2, 1), 24: (2, 2, 3, 1), 32: (3, 2, 3, 1),
    40: (3, 3, 4, 1), 48: (4, 4, 3, 1), 64: (4, 6, 4, 1),
}
ICO = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def mark(size, n, margin, width, gap):
    """Polygons `(points, colour)` of the mark in a `size` square."""
    start = [margin + i * (width + gap) for i in range(n)]
    foot, middle = size - margin - width - gap, size / 2
    out = []
    for i in range(n):
        # Outer posts carry the lower rows, so every pair of fibres crosses.
        row = n - 1 - i
        x0, y0 = start[i], start[row]
        x1, y1 = x0 + width, y0 + width
        for side in (0, 1):
            post_on_top = lambda post, beam: (post + beam + side) % 2 == 0
            rows = [start[n - 1 - k] for k in range(i) if not post_on_top(i, n - 1 - k)]
            posts = [start[k] for k in range(i + 1, n) if post_on_top(k, row)]
            down = [y1] + [e for y in sorted(rows) for e in (y - gap, y + width + gap)] + [foot]
            along = [x1] + [e for x in posts for e in (x - gap, x + width + gap)] + [middle]
            fibre, end = FIBRES[n][i], ENDS[n][i]
            shapes = [([
                (x0, down[1]), (x0, y1), (x1, y0), (along[1], y0),
                (along[1], y1), (x1, y1), (x1, down[1]),
            ], fibre)]
            box = lambda a, b, c, d: [(a, b), (c, b), (c, d), (a, d)]
            shapes += [(box(x0, a, x1, b), fibre) for a, b in zip(down[2::2], down[3::2])]
            shapes += [(box(a, y0, b, y1), fibre) for a, b in zip(along[2::2], along[3::2])]
            shapes.append((box(x0, foot + gap, x1, foot + gap + width), end))
            for points, colour in shapes:
                out.append(([(size - x, y) if side else (x, y) for x, y in points], colour))
    return out


def svg(name, size, shapes, title="Lintel", tile=None, view=None):
    paths = {}
    for points, colour in shapes:
        data = "M" + "L".join(f"{x:g} {y:g}" for x, y in points) + "Z"
        paths[colour] = paths.get(colour, "") + data
    ground = f'  <rect width="{size:g}" height="{size:g}" rx="{tile}" fill="{GROUND}"/>\n' if tile else ""
    body = "".join(f'  <path fill="{c}" d="{d}"/>\n' for c, d in paths.items())
    (HERE / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view or f"0 0 {size:g} {size:g}"}">\n'
        f"  <title>{title}</title>\n{ground}{body}</svg>\n", encoding="utf-8", newline="\n")


def fill(pixels, points, colour, k):
    """Even-odd fill tested at sample centres, so shared edges never bleed."""
    xs, ys = zip(*points)
    left, top, right, low = (round(v * k) for v in (min(xs), min(ys), max(xs), max(ys)))
    y, x = np.mgrid[top:low, left:right] + 0.5
    inside = np.zeros(x.shape, bool)
    for (ax, ay), (bx, by) in zip(points, points[1:] + points[:1]):
        if ay != by:
            edge = ax * k + (y - ay * k) * (bx - ax) / (by - ay)
            inside ^= ((ay * k > y) != (by * k > y)) & (x < edge)
    pixels[top:low, left:right][inside] = ImageColor.getcolor(colour, "RGBA")


def raster(size, shapes, scale=1, tile=True):
    """Drawn larger, then averaged: whole pixels stay sharp."""
    k = 8 if scale == 1 else 4 * scale
    image = Image.new("RGBA", (size * k, size * k), (0, 0, 0, 0))
    if tile:
        box = (0, 0, size * k - 1, size * k - 1)
        ImageDraw.Draw(image).rounded_rectangle(box, size * k * 7 // 32, GROUND)
    pixels = np.array(image)
    for points, colour in shapes:
        fill(pixels, points, colour, k)
    return Image.fromarray(pixels).resize((size * scale, size * scale), Image.Resampling.BOX)


def main():
    (HERE / "png").mkdir(exist_ok=True)
    fine = mark(64, 4, 2.5, 4.75, 1.5)
    svg("lintel-mark.svg", 64, fine)
    svg("lintel-mark-40.svg", 40, mark(40, 4, 1, 3, 1))
    svg("lintel-mark-mono.svg", 64, [(p, "#ffffff") for p, _ in fine])
    svg("lintel-mark-small.svg", 16, mark(16, *SIZES[16]))
    svg("lintel-mark-small-mono.svg", 16, [(p, "#ffffff") for p, _ in mark(16, *SIZES[16])])
    svg("lintel-icon.svg", 64, mark(64, *SIZES[64]), tile=14)
    # Android adaptive icon: 108 units, the mark inside the 66-unit safe circle.
    inset = [([(x * 0.75 + 30, y * 0.75 + 30) for x, y in p], c) for p, c in fine]
    svg("lintel-adaptive-foreground.svg", 108, inset)

    icons = {size: raster(size, mark(size, *spec)) for size, spec in SIZES.items()}
    for size in (128, 192, 256, 512, 1024):
        icons[size] = raster(64, mark(64, *SIZES[64]), size // 64)
    for size, image in icons.items():
        image.save(HERE / "png" / f"lintel-icon-{size}.png", optimize=True)
    raster(64, fine, 8, tile=False).save(HERE / "png" / "lintel-mark-512.png", optimize=True)
    first, *rest = [icons[size] for size in reversed(ICO)]
    first.save(HERE / "lintel.ico", sizes=[(s, s) for s in ICO], append_images=rest)


if __name__ == "__main__":
    main()
