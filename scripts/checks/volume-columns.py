# /// script
# dependencies = ["metpy==1.7.1", "pyproj==3.8.0", "numpy>=2,<3"]
# ///
"""Independently locate experimental REF beams from geographic queries.

Usage: uv run scripts/checks/volume-columns.py LEVEL_II_ARCHIVE COLUMN_CSV [--peaks PEAK_CSV]
Use the transmitted scan plan to choose cuts. Only the longitude and latitude
of a probe are inputs to the independent per-cut reference calculation.
"""

import argparse
import csv
import math
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
from metpy.io import Level2File
from pyproj import Geod


class DistinctStates(Level2File):
    # MetPy normally replaces both special states with NaN.
    RANGE_FOLD = -9999.0


EARTH_KM = 6371.0
SPHERE = Geod(a=EARTH_KM * 1000, f=0)


def check_cut(records, sweep, counts):
    rays = [
        (hdr, site, *data[b"REF"]) for hdr, site, *_, data in sweep if b"REF" in data
    ]
    if not rays or len(records) != 1321:
        raise ValueError("Missing reference rays or incomplete CSV cut")
    lon = np.array([float(r["lon"]) for r in records])
    lat = np.array([float(r["lat"]) for r in records])
    if len(set(zip(lon, lat))) != len(records):
        raise ValueError("Repeated geographic probe")
    site = rays[0][1]
    bearing, _, ground_m = SPHERE.inv(
        np.full_like(lon, site.lon), np.full_like(lat, site.lat), lon, lat
    )
    # Exhaustive search, independent of the Rust sector index. Earlier times
    # win exact ties. Half spacing is a support convention, not beam width.
    rays.sort(key=lambda r: (r[0].date, r[0].time_ms))
    centers = np.array([r[0].az_angle for r in rays])
    widths = np.array([r[0].az_spacing for r in rays])
    diff = np.abs((bearing[:, None] - centers + 180) % 360 - 180)
    diff[diff > widths / 2] = np.inf
    errors = []
    for i, (row, nearest) in enumerate(zip(records, diff.argmin(axis=1))):
        hdr, _, geometry, values = rays[nearest]
        # Solve for the intersection by the law of sines. Use the same
        # atmosphere assumption but no HookEcho distance or height inputs.
        radius = EARTH_KM * 4 / 3
        arc = ground_m[i] / 1000 / radius
        elevation = math.radians(hdr.el_angle)
        height = radius * (math.cos(elevation) / math.cos(arc + elevation) - 1)
        slant = (radius + height) * math.sin(arc) / math.cos(elevation)
        edges = (
            geometry.first_gate
            + (np.arange(len(values) + 1) - 0.5) * geometry.gate_width
        )
        gate = int(np.searchsorted(edges, slant, side="right")) - 1
        if not np.isfinite(diff[i, nearest]) or not 0 <= gate < len(values):
            counts[
                "angle_gap" if not np.isfinite(diff[i, nearest]) else "range_gap"
            ] += 1
            if row["ref"] != "gap" or any(
                row[k]
                for k in (
                    "time_ms",
                    "gate",
                    "slant_km",
                    "height_km",
                    "azimuth",
                    "elevation",
                )
            ):
                raise ValueError(f"Unsupported measurement {row}")
            continue
        time_ms = (hdr.date - 1) * 86400000 + hdr.time_ms
        if (
            row["ref"] == "gap"
            or int(row["time_ms"]) != time_ms
            or int(row["gate"]) != gate
            or not math.isclose(float(row["azimuth"]), hdr.az_angle, abs_tol=0.0001)
            or not math.isclose(float(row["elevation"]), hdr.el_angle, abs_tol=0.00001)
        ):
            raise ValueError(
                f"Expected {time_ms} az={hdr.az_angle} el={hdr.el_angle} gate={gate}, got {row}"
            )
        error = abs(float(row["height_km"]) - height)
        if not (error <= 1e-6 and abs(float(row["slant_km"]) - slant) <= 1e-6):
            raise ValueError(f"Expected slant={slant}, height={height}, got {row}")
        errors.append(error)
        expected = float(values[gate])
        state = (
            "below"
            if math.isnan(expected)
            else "folded"
            if expected == DistinctStates.RANGE_FOLD
            else "measured"
        )
        if (
            float(row["ref"]) != expected
            if state == "measured"
            else row["ref"] != state
        ):
            raise ValueError(f"Expected {expected}, got {row}")
        counts[state] += 1
    return max(errors, default=0)


def check_peaks(path, selected):
    """Validate peak values, occupancy and winning gate provenance from Level II."""
    grid = np.full((25, 65, 65), -np.inf)
    records = {}
    with path.open(newline="") as src:
        for row in csv.DictReader(src):
            i = int(row["index"])
            if i in records or not 0 <= i < grid.size:
                raise ValueError(f"Bad cell {row}")
            records[i] = row
    matched = set()
    edges = (np.arange(65) - 31.5) * 4.6875
    vertical = (np.arange(25) + 0.5) * 0.75
    radius = EARTH_KM * 4 / 3
    gates = 0
    for sweep in selected:
        for hdr, *_, data in sweep:
            if b"REF" not in data:
                continue
            geom, values = data[b"REF"]
            valid = np.isfinite(values) & (values != DistinctStates.RANGE_FOLD)
            gate = np.flatnonzero(valid)
            if not len(gate):
                continue
            r = geom.first_gate + gate * geom.gate_width
            angle = math.radians(hdr.el_angle)
            north = radius + r * math.sin(angle)
            east = r * math.cos(angle)
            height = np.hypot(north, east) - radius
            distance = radius * np.arctan2(east, north)
            x = distance * math.sin(math.radians(hdr.az_angle))
            y = distance * math.cos(math.radians(hdr.az_angle))
            keep = (
                (np.abs(x) <= 150) & (np.abs(y) <= 150) & (height >= 0) & (height <= 18)
            )
            ijk = (
                np.searchsorted(vertical, height[keep], side="right"),
                np.searchsorted(edges, y[keep], side="right"),
                np.searchsorted(edges, x[keep], side="right"),
            )
            gate = gate[keep]
            gates += gate.size
            np.maximum.at(grid, ijk, values[gate])
            indices = np.ravel_multi_index(ijk, grid.shape)
            for i in np.unique(indices):
                row = records.get(i)
                if row is None:
                    raise ValueError(f"Missing gate in cell {i}")
                if (
                    int(row["cut"]) != hdr.el_num
                    or int(row["time_ms"]) != (hdr.date - 1) * 86400000 + hdr.time_ms
                ):
                    continue
                g = int(row["gate"])
                if not (
                    0 <= g < len(values)
                    and float(values[g]) == float(row["ref"])
                    and np.any((indices == i) & (gate == g))
                ):
                    continue
                if not math.isclose(float(row["azimuth"]), hdr.az_angle, abs_tol=1e-4):
                    continue
                if not math.isclose(
                    float(row["height"]),
                    height[keep][np.searchsorted(gate, g)],
                    abs_tol=1e-6,
                ):
                    continue
                matched.add(i)
    if len(matched) != len(records) or not matched:
        raise ValueError(f"Verified {len(matched)} of {len(records)} source gates")
    for i, row in records.items():
        if float(row["ref"]) != grid.flat[i]:
            raise ValueError(f"Expected {grid.flat[i]} in cell {i}, got {row}")
    print(
        f"{path.name} {gates} measured gate centers, {len(matched)} occupied cells, maximum {grid.max()} dBZ"
    )


def compare(path, samples, peaks):
    archive = DistinctStates(str(path))
    cuts = defaultdict(list)
    with samples.open(newline="") as source:
        for row in csv.DictReader(source):
            cuts[int(row["cut"])].append(row)
    # Independent full-volume cut selection using the scan plan in Message 5.
    # Select the latest non-Doppler REF for each nominal angle if available.
    targets = defaultdict(list)
    for sweep in archive.sweeps:
        headers = [r[0] for r in sweep if b"REF" in r[-1]]
        if not headers:
            continue
        n = headers[0].el_num
        entry = archive.vcp_info.els[n - 1]
        preferred = not entry.waveform.startswith("Contig. Doppler")
        targets[entry.el_angle].append(
            (preferred, max((h.date, h.time_ms) for h in headers), n)
        )
    expected = [max(targets[a])[2] for a in sorted(targets)]
    if list(cuts) != expected:
        raise ValueError(f"Expected {expected} from VCP, got {list(cuts)}")
    if peaks is not None:
        check_peaks(
            peaks, [s for s in archive.sweeps if s and s[0][0].el_num in expected]
        )
    counts = Counter()
    largest = 0
    for number, records in cuts.items():
        (sweep,) = [s for s in archive.sweeps if s and s[0][0].el_num == number]
        largest = max(largest, check_cut(records, sweep, counts))
    if not counts["measured"]:
        raise ValueError("No measured reflectivity")
    print(
        f"{path.name} {len(cuts)} cuts, {counts.total()} queries, {dict(counts)}, max height delta {largest:.3g} km"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("volume", type=Path)
    parser.add_argument("columns", type=Path)
    parser.add_argument("--peaks", type=Path)
    args = parser.parse_args()
    compare(args.volume, args.columns, args.peaks)
