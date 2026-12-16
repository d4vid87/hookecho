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
if not args.check:
    font = TTFont(package / "res/Phosphor.ttf", recalcTimestamp=False)
    glyphs = subset.Subsetter()
    glyphs.populate(unicodes=points)
    glyphs.subset(font)
    font.save(dest)
missing = points.difference(TTFont(dest).getBestCmap())
if missing:
    raise SystemExit(f"Missing glyphs {sorted(missing)}. Run uv run scripts/web/subset-icons.py")
print(f"Checked {len(used)} Phosphor icons in {dest.name}")
