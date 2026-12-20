# /// script
# dependencies = ["metpy==1.7.1","numpy>=2,<3"]
# ///
"""Reconstruct the browser's offset windows directly from Level II rays."""

import argparse
import json
from pathlib import Path

import numpy as np
from metpy.io import Level2File


class Archive(Level2File):
    RANGE_FOLD = -9999.0


def require(ok, message):
    if not ok:
        raise ValueError(message)


def timestamp(h):
    return (h.date - 1) * 86400000 + h.time_ms


def compare(scan, directory, site, center):
    meta = json.loads((directory / (site + ".json")).read_text())
    require(meta["station"] == site and meta["center"] == center, "wrong region")
    require(
        (meta["n"], meta["nz"], meta["half"], meta["top"], meta["version"])
        == (161, 37, 40, 18, 1),
        "grid mismatch",
    )
    rec = np.fromfile(
        directory / (site + ".bin"),
        dtype=np.dtype(
            [
                ("node", "<u4"),
                ("dbz", "<f4"),
                ("az", "<f4"),
                ("el", "<f4"),
                ("range", "<f4"),
                ("height", "<f4"),
                ("time", "<u4"),
                ("gate", "<u2"),
                ("cut", "u1"),
                ("reserved", "u1"),
            ]
        ),
    )
    n = 161 * 161 * 37
    require(
        len(rec) == meta["count"]
        and np.all(rec["node"] < n)
        and np.all(np.diff(rec["node"].astype(int)) > 0),
        "record layout",
    )
    lookup = np.full(n, -1, dtype=int)
    lookup[rec["node"]] = np.arange(len(rec))
    best = np.full(n, -np.inf)
    confirmed = np.zeros(len(rec), dtype=bool)
    chosen = {}
    for sweep in scan.sweeps:
        rays = [(h, d[b"REF"]) for h, *_, d in sweep if b"REF" in d]
        if not rays:
            continue
        num = rays[0][0].el_num
        plan = scan.vcp_info.els[num - 1]
        rank = (
            not plan.waveform.startswith("Contig. Doppler"),
            max(timestamp(h) for h, _ in rays),
        )
        if plan.el_angle not in chosen or rank > chosen[plan.el_angle][0]:
            chosen[plan.el_angle] = (rank, rays)
    cuts = [
        [
            r[0][0].el_num,
            min(timestamp(h) for h, _ in r),
            max(timestamp(h) for h, _ in r),
        ]
        for _, r in sorted(
            chosen.values(),
            key=lambda v: scan.vcp_info.els[v[1][0][0].el_num - 1].el_angle,
        )
    ]
    require(
        meta["cuts"] == cuts
        and meta["first"] == min(c[1] for c in cuts)
        and meta["last"] == max(c[2] for c in cuts),
        "timing",
    )
    radius = 6371 * 4 / 3
    edges = (np.arange(160) - 79.5) * 0.5
    total = 0
    for _, rays in chosen.values():
        for h, (g, values) in rays:
            gate = np.flatnonzero(np.isfinite(values) & (values != Archive.RANGE_FOLD))
            dist = g.first_gate + gate * g.gate_width
            el = np.deg2rad(h.el_angle)
            north = radius + dist * np.sin(el)
            east = dist * np.cos(el)
            z = np.hypot(north, east) - radius
            arc = radius * np.arctan2(east, north)
            x = arc * np.sin(np.deg2rad(h.az_angle)) - center[0]
            y = arc * np.cos(np.deg2rad(h.az_angle)) - center[1]
            use = (abs(x) <= 40) & (abs(y) <= 40) & (z >= 0) & (z <= 18)
            if not use.any():
                continue
            node = (
                np.searchsorted((np.arange(36) + 0.5) * 0.5, z[use], side="right") * 161
                + np.searchsorted(edges, y[use], side="right")
            ) * 161 + np.searchsorted(edges, x[use], side="right")
            total += node.size
            np.maximum.at(best, node, values[gate[use]])
            indices = lookup[node]
            require(np.all(indices >= 0), "missing voxel")
            rows = rec[indices]
            ok = (
                (rows["cut"] == h.el_num)
                & (rows["gate"] == gate[use])
                & (rows["time"] == timestamp(h) - meta["first"])
                & (np.abs(rows["az"].astype(float) - h.az_angle) < 1e-4)
                & (np.abs(rows["el"].astype(float) - h.el_angle) < 1e-5)
                & (np.abs(rows["range"].astype(float) - dist[use]) < 1e-5)
                & (np.abs(rows["height"].astype(float) - z[use]) < 1e-6)
                & (rows["dbz"] == values[gate[use]])
            )
            confirmed[indices[ok]] = True
    require(np.all(confirmed), f"{np.sum(~confirmed)} unmatched source gates")
    require(
        np.array_equal(best[rec["node"]], rec["dbz"]) and best.max() == meta["peak"],
        "peak mismatch",
    )
    # Compare modeled heights at the same measured slant and elevation under
    # two assumed Earth radii. This is a sensitivity test, not an error bound.
    r = rec["range"].astype(float)
    angle = np.deg2rad(rec["el"].astype(float))
    z1 = np.hypot(6371 + r * np.sin(angle), r * np.cos(angle)) - 6371
    shift = z1 - rec["height"]
    print(
        site,
        total,
        "gates",
        len(rec),
        "verified winners",
        np.sum(abs(shift) >= 0.25),
        "height shifts >=250m",
        np.round(np.percentile(shift, [50, 95, 100]) * 1000, 1),
        "m median/p95/max",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    for site, center in {
        "KTLX": [-15, 8],
        "KBMX": [-20, -76],
        "KTLH": [-28, -14],
    }.items():
        compare(Archive(str(args.archives / site)), args.directory, site, center)
