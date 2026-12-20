# /// script
# dependencies = ["metpy==1.7.1"]
# ///
"""Check native REF samples against an independent Level II decode.

Usage: uv run scripts/checks/volume-reference.py VOLUME GATE_CSV
See docs/VOLUME_VALIDATION.md for the Rust sample exporter.
"""
import argparse
import csv
import math
from pathlib import Path

from metpy.io import Level2File


def compare(volume, samples):
    rays = {}
    for sweep in Level2File(str(volume)).sweeps:
        for header, *_, moments in sweep:
            if b"REF" not in moments:
                continue
            millis = (header.date - 1) * 86_400_000 + header.time_ms
            key = (header.el_num, millis)
            if key in rays:
                raise ValueError(f"Ambiguous ray at {key}")
            rays[key] = header, moments[b"REF"]

    measured = absent = 0
    with samples.open(newline="") as source:
        for row in csv.reader(source):
            elevation, time, angle, gate, spacing, value = row
            key = int(elevation), int(time)
            header, (geometry, reflectivity) = rays[key]
            if abs(header.az_angle - float(angle)) > 0.0001:
                raise ValueError(f"Azimuth mismatch at {key}")
            if abs(geometry.gate_width - float(spacing)) > 1e-6:
                raise ValueError(f"Gate spacing mismatch at {key}")
            expected = float(reflectivity[int(gate)])
            actual = float(value)
            if math.isnan(expected) and math.isnan(actual):
                absent += 1
            elif math.isfinite(expected) and expected == actual:
                measured += 1
            else:
                raise ValueError(f"{key} gate {gate}: MetPy {expected}, HookEcho {actual}")
    if not measured:
        raise ValueError("No measured gates compared")
    print(f"{volume.name}: {measured} measured, {absent} missing or folded, all matched")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("volume", type=Path)
    parser.add_argument("samples", type=Path)
    args = parser.parse_args()
    compare(args.volume, args.samples)
