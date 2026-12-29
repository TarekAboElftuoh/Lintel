"""Build the static, subset TTFs listed in manifest.json.

Needs fontTools. Downloads nothing: put the upstream variable TTFs and each
OFL.txt (as OFL-<Family>.txt) in a folder, then run

    python design/fonts/build_fonts.py <that folder>

Tabular digits are made the default (Slint 1.19.1 has no font-feature setting).
"""

import json
import shutil
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = Path(__file__).resolve().parent


def tnum_map(font):
    """Glyph substitutions of the font's `tnum` feature."""
    if "GSUB" not in font:
        return {}
    table = font["GSUB"].table
    lookups = set()
    for record in table.FeatureList.FeatureRecord:
        if record.FeatureTag == "tnum":
            lookups.update(record.Feature.LookupListIndex)
    mapping = {}
    for index in sorted(lookups):
        for sub in table.LookupList.Lookup[index].SubTable:
            sub = getattr(sub, "ExtSubTable", sub)
            mapping.update(getattr(sub, "mapping", {}))
    return mapping


def bake_tnum(font):
    """Point the cmap of 0-9 at the tabular glyphs; fail if widths differ."""
    mapping = tnum_map(font)
    for table in font["cmap"].tables:
        for code in range(0x30, 0x3A):
            glyph = table.cmap.get(code)
            if glyph in mapping:
                table.cmap[code] = mapping[glyph]
    cmap = font.getBestCmap()
    widths = {font["hmtx"][cmap[code]][0] for code in range(0x30, 0x3A)}
    if len(widths) != 1:
        raise SystemExit(f"digits are not tabular: advances {sorted(widths)}")


def name_instance(font, family, style):
    """One family name for every instance, whatever the source's default was."""
    names = font["name"]
    values = {
        1: family,
        2: "Regular",
        4: f"{family} {style}",
        6: f"{family}-{style}",
        16: family,
        17: style,
    }
    for name_id, value in values.items():
        names.removeNames(nameID=name_id)
        names.setName(value, name_id, 3, 1, 0x409)


def parse_unicodes(text):
    return subset.parse_unicodes(text.replace("U+", ""))


def build(source_dir):
    manifest = json.loads((HERE / "manifest.json").read_text("utf-8"))
    unicodes = parse_unicodes(manifest["unicodes"])
    for family in manifest["families"]:
        source = source_dir / family["source"]
        licence = source_dir / f"OFL-{family['family']}.txt"
        for needed in (source, licence):
            if not needed.is_file():
                raise SystemExit(f"missing: {needed}")
        shutil.copyfile(licence, HERE / licence.name)
        for instance in family["instances"]:
            font = instancer.instantiateVariableFont(TTFont(source), instance["axes"])
            bake_tnum(font)
            style = instance["file"].removesuffix(".ttf").split("-", 1)[1]
            name_instance(font, family["family"], style)
            options = subset.Options()
            options.layout_features = ["*"]
            options.name_IDs = ["*"]
            cutter = subset.Subsetter(options)
            cutter.populate(unicodes=unicodes)
            cutter.subset(font)
            font.save(HERE / instance["file"])
            print("built", instance["file"])


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    build(Path(sys.argv[1]))
