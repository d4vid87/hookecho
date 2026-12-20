# /// script
# dependencies = ["metpy==1.7.1","numpy>=2,<3","pyproj>=3,<4","scipy>=1.12,<2"]
# ///
"""Reconstruct the browser's offset windows directly from Level II rays."""

import argparse
import json
from pathlib import Path

import numpy as np
from pyproj import Geod
from scipy.spatial import cKDTree
from metpy.io import Level2File
from metpy.io.nexrad import END_VOLUME, START_VOLUME


class Archive(Level2File):
    RANGE_FOLD = -9999.0


def require(ok, message):
    if not ok:
        raise ValueError(message)


def timestamp(h):
    return (h.date - 1) * 86400000 + h.time_ms


def compare(scan, directory, site, center):
    meta = json.loads((directory / (site + ".json")).read_text())
    if center is None:
        # Independent haversine and local east/north direction from the raw header.
        station = scan.sweeps[0][0][1]
        lon, lat = np.radians(meta["map"])
        phi = np.radians(station.lat)
        dl = lon - np.radians(station.lon)
        h = (
            np.sin((lat - phi) / 2) ** 2
            + np.cos(phi) * np.cos(lat) * np.sin(dl / 2) ** 2
        )
        length = 12742 * np.arcsin(np.sqrt(h))
        east = np.cos(lat) * np.sin(dl)
        north = np.sin(lat) * np.cos(phi) - np.cos(lat) * np.sin(phi) * np.cos(dl)
        focus = np.array([east, north]) * length / max(np.hypot(east, north), 1e-20)
        require(np.max(abs(focus - meta["center"])) < 1e-4, "incorrect map focus")
        center = meta["center"]
        require(meta["completeMs"] == timestamp(scan.sweeps[-1][-1][0]), "end time")
        require(
            scan.sweeps[0][0][0].rad_status & START_VOLUME
            and scan.sweeps[-1][-1][0].rad_status & END_VOLUME,
            "scan boundary",
        )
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
    total = folded = 0
    hits = np.zeros(n, dtype=int)
    sums = np.zeros(n)
    displacement = np.full(len(rec), np.inf)
    for _, rays in chosen.values():
        for h, (g, values) in rays:
            folded += np.count_nonzero(values == Archive.RANGE_FOLD)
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
            np.add.at(hits, node, 1)
            np.add.at(sums, node, values[gate[use]])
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
            dx = x[use] - ((node % 161) - 80) * 0.5
            dy = y[use] - (((node // 161) % 161) - 80) * 0.5
            displacement[indices[ok]] = np.hypot(dx[ok], dy[ok])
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
    # Additional hypothetical stronger downward curvature, not a measured atmosphere.
    z2 = np.hypot(12742 + r * np.sin(angle), r * np.cos(angle)) - 12742
    print(site, "excluded folded REF bins in selected sweeps", folded,
          "2x Earth p95 absolute shift m",
          round(np.percentile(abs(z2 - rec["height"]), 95) * 1000, 1))
    # Time spread of displayed winners in each profile. Avoid assuming
    # chronological tilt order when the radar revisits low elevations.
    columns = rec["node"] % (161 * 161)
    early = np.full(161 * 161, np.inf)
    late = np.full_like(early, -np.inf)
    np.minimum.at(early, columns, rec["time"])
    np.maximum.at(late, columns, rec["time"])
    span = (late - early)[np.bincount(columns, minlength=len(early)) > 1] / 1000
    require(displacement.max() <= np.sqrt(2) * 0.25 + 1e-6, "misplaced gate")
    # NWS nominal 0.95 degree half-power beam. Fixed slant, 4/3 Earth.
    half_width = np.deg2rad(0.95 / 2)

    def radial_height(a):
        return np.hypot(radius + r * np.sin(a), r * np.cos(a)) - radius

    depth = radial_height(angle + half_width) - radial_height(angle - half_width)
    # A within-cell contrast diagnostic in dBZ, not a physical average Z.
    contrast = rec["dbz"] - sums[rec["node"]] / hits[rec["node"]]
    print(
        site,
        "VCP",
        meta["vcp"],
        "multilevel columns",
        len(span),
        ">60s",
        np.sum(span > 60),
        "max span s",
        span.max(initial=0),
        "p95 offset m",
        round(np.percentile(displacement, 95) * 1000, 1),
    )
    for lo, hi in [(0, 30), (30, 60), (60, 100), (100, 500)]:
        mask = (r >= lo) & (r < hi)
        if mask.any():
            print(
                lo,
                hi,
                "km",
                mask.sum(),
                "samples, median beam depth m",
                round(np.median(depth[mask]) * 1000, 1),
                "p95 offset m",
                round(np.percentile(displacement[mask], 95) * 1000, 1),
                "p95 max-minus-mean dBZ",
                round(np.percentile(contrast[mask], 95), 2),
            )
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


    return rec, meta, scan.sweeps[0][0][1]


def colocate(first, second):
    """Mutual nearest source gates in a common metric frame, no storm advection."""
    earth = Geod(a=6371000, f=0)

    def points(sample):
        rec, meta, station = sample
        r = rec["range"].astype(float) * 1000
        el = np.deg2rad(rec["el"].astype(float))
        re = 6371000 * 4 / 3
        arc = re * np.arctan2(r * np.cos(el), re + r * np.sin(el))
        lon, lat, _ = earth.fwd(np.full(len(r), station.lon), np.full(len(r), station.lat),
                                rec["az"].astype(float), arc)
        # Earth-centered horizontal position on a common sphere, plus altitude MSL.
        lon, lat = np.radians(lon), np.radians(lat)
        h = station.site_amsl + station.feedhorn_agl + 1000 * rec["height"].astype(float)
        return np.column_stack((6371000 * np.cos(lat) * np.cos(lon),
                                6371000 * np.cos(lat) * np.sin(lon),
                                6371000 * np.sin(lat), h,
                                (meta["first"] + rec["time"].astype(np.int64)) / 1000))

    a, b = points(first), points(second)
    # Dimensionless ellipsoid. Each pair must be within 500 m horizontally,
    # 250 m vertically and 30 seconds, with a combined scaled distance <= 1.
    scale = np.array([500, 500, 500, 250, 30])
    dist, j = cKDTree(b / scale).query(a / scale)
    i = np.flatnonzero(dist <= 1)
    i = i[cKDTree(a / scale).query(b[j[i]] / scale)[1] == i]
    require(len(i) > 0, "no coincident measured gates")
    delta = first[0]["dbz"][i] - second[0]["dbz"][j[i]]
    print("mutual pairs", len(i), "median signed dBZ", np.median(delta),
          "median/p95 absolute dBZ", np.percentile(abs(delta), [50, 95]),
          "median separation m, vertical m, time s",
          np.median(np.linalg.norm(a[i,:3] - b[j[i],:3], axis=1)),
          np.median(abs(a[i,3:] - b[j[i],3:]), axis=0))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path)
    parser.add_argument("directory", type=Path)
    parser.add_argument(
        "--station", help="Check a live viewer packet using its map center"
    )
    parser.add_argument("--overlap", nargs=2, metavar=("SITE_A", "SITE_B"),
                        help="Verify and compare two overlapping exported windows")
    parser.add_argument("--window", help="Verify an exported window at its stored offset")
    args = parser.parse_args()
    if args.overlap or args.window:
        samples = []
        for site in args.overlap or [args.window]:
            center = json.loads((args.directory / (site + ".json")).read_text())["center"]
            samples.append(compare(Archive(str(args.archives / site)), args.directory, site, center))
        if args.overlap:
            colocate(*samples)
        raise SystemExit
    if args.station:
        compare(
            Archive(str(args.archives / args.station)),
            args.directory,
            args.station,
            None,
        )
        raise SystemExit
    for site, center in {
        "KTLX": [-15, 8],
        "KBMX": [-20, -76],
        "KTLH": [-28, -14],
    }.items():
        compare(Archive(str(args.archives / site)), args.directory, site, center)
