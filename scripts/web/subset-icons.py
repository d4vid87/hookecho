"""Regenerate after adding Phosphor icons: uv run scripts/web/subset-icons.py [--check]."""
# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.69.1"]
# ///
import argparse
import json
import re
import subprocess
from pathlib import Path

from fontTools import subset
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont

root = Path(__file__).resolve().parents[2]
app = root / "crates/hookecho"
dest = app / "data/fonts/Phosphor-subset.ttf"
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true")
args = parser.parse_args()
metadata = subprocess.check_output(
    ["cargo", "metadata", "--offline", "--locked", "--format-version", "1",
     "--filter-platform", "wasm32-unknown-unknown"], cwd=root
)
package, = [Path(p["manifest_path"]).parent for p in json.loads(metadata)["packages"]
            if p["name"] == "egui-phosphor"]
definitions = (package / "src/variants/regular.rs").read_text()
icons = dict(re.findall(r'const (\w+): &str = "\\u\{([0-9A-Fa-f]+)\}"', definitions))
used = set()
for path in (app / "src").rglob("*.rs"):
    source = path.read_text()
    # Nested modules inherit these aliases through use super::*.
    aliases = {"ph", "icon", *re.findall(r"use egui_phosphor::regular as (\w+);", source)}
    for prefix in ["egui_phosphor::regular", *aliases]:
        used.update(re.findall(rf"\b{prefix}::([A-Z][A-Z_0-9]*)\b", source))

points = {int(icons[name], 16) for name in used}
original = package / "res/Phosphor.ttf"
if not args.check:
    font = TTFont(original, recalcTimestamp=False)
    glyphs = subset.Subsetter()
    glyphs.populate(unicodes=points)
    glyphs.subset(font)
    # Phosphor includes left padding in its glyph bounds. Saving a subset
    # tightens those bounds. Move that padding into the left side bearing
    # so the rasterizer keeps each outline in its original position.
    outlines = font["glyf"]
    for name in font.getGlyphOrder():
        glyph = outlines[name]
        if glyph.numberOfContours:
            advance, bearing = font["hmtx"][name]
            left = glyph.xMin
            glyph.recalcBounds(outlines)
            font["hmtx"][name] = advance, bearing + glyph.xMin - left
    font.save(dest)


def icon_metrics(font):
    cmap, glyphs = font.getBestCmap(), font.getGlyphSet()
    metrics = {}
    for point in points.intersection(cmap):
        glyph = glyphs[cmap[point]]
        pen = BoundsPen(glyphs)
        glyph.draw(pen)
        metrics[point] = glyph.width, pen.bounds
    return metrics


web = icon_metrics(TTFont(dest))
missing = points.difference(web)
if missing:
    raise SystemExit(f"Missing glyphs {sorted(missing)}. Run uv run scripts/web/subset-icons.py")
native = icon_metrics(TTFont(original))
shifted = sorted(name for name in used if web[int(icons[name], 16)] != native[int(icons[name], 16)])
if shifted:
    raise SystemExit(f"Icon spacing differs from Phosphor for {shifted}. Run uv run scripts/web/subset-icons.py")
print(f"Checked {len(used)} Phosphor icons in {dest.name}")
