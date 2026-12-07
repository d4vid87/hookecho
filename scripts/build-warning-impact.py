#!/usr/bin/env python3
"""Build a geographically bounded HookEcho warning-impact bundle from federal data.

uv run --no-project --with pyshp==3.0.3 python scripts/build-warning-impact.py \
    web/warning-impact-wichita-v1.json.gz --catalog web/warning-impact-catalog-v1.json
"""

import argparse
import csv
import gzip
import hashlib
import io
import json
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, urlopen
from zipfile import ZipFile

import shapefile


BLOCKS = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/tigerWMS_Census2020/MapServer/10/query"
COUNTIES = "https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/tigerWMS_Census2020/MapServer/82/query"
GEOMETRY = "https://www2.census.gov/geo/tiger/TIGER2020PL/STATE"
SCHOOLS = "https://nces.ed.gov/opengis/rest/services/K12_School_Locations/EDGE_GEOCODE_PUBLICSCH_2324/MapServer/0/query"
HOSPITALS = "https://data.cms.gov/provider-data/sites/default/files/resources/d3bf87c5505155f549d603688414f3c6_1793059553/Hospital_General_Information_2.csv"
GEOCODER = "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress"
PILOT = (-99.10, 33.78, -98.39, 34.25)
PILOT_COUNTIES = (
    ("TX", "WICHITA", "48485", "48_TEXAS"), ("TX", "CLAY", "48077", "48_TEXAS"),
    ("TX", "ARCHER", "48009", "48_TEXAS"), ("TX", "WILBARGER", "48487", "48_TEXAS"),
    ("OK", "COTTON", "40033", "40_OKLAHOMA"), ("OK", "TILLMAN", "40141", "40_OKLAHOMA"),
    ("TX", "BAYLOR", "48023", "48_TEXAS"),
)
MAX_RESPONSE = 25_000_000


def read(url, **query):
    request = Request(url + (f"?{urlencode(query)}" if query else ""), headers={"User-Agent": "HookEcho (https://github.com/d4vid87/hookecho)"})
    with urlopen(request, timeout=45) as response:
        body = response.read(MAX_RESPONSE + 1)
    if len(body) > MAX_RESPONSE:
        raise ValueError(f"Response exceeds size limit for {url}")
    return body


def features(url, bounds, fields, where):
    ids = set()
    offset = 0
    while True:
        page = json.loads(read(url, f="geojson", where=where, outFields=f"OBJECTID,{fields}",
            geometry=",".join(map(str, bounds)), geometryType="esriGeometryEnvelope", inSR=4326,
            outSR=4326, spatialRel="esriSpatialRelIntersects", returnGeometry="true",
            orderByFields="OBJECTID ASC", resultOffset=offset, resultRecordCount=250))
        batch = page["features"]
        if not batch:
            break
        for feature in batch:
            key = feature["properties"]["OBJECTID"]
            if key in ids:
                raise ValueError(f"Repeated paginated object {key}")
            ids.add(key)
            yield feature
        offset += len(batch)
        if offset > 25_000:
            raise ValueError("Choose a smaller region")


def in_bounds(point, bounds):
    lon, lat = point
    west, south, east, north = bounds
    return west <= lon <= east and south <= lat <= north


def hospitals(bounds, counties):
    rows = csv.DictReader(io.StringIO(read(HOSPITALS).decode("utf-8-sig")))
    skipped = []
    locations = []
    hospital_counties = {(state, name) for state, name, _, _ in counties}
    for row in rows:
        state, county = row["State"], row["County/Parish"].upper()
        if (state, county) not in hospital_counties:
            continue
        address = f'{row["Address"]}, {row["City/Town"]}, {state} {row["ZIP Code"]}'
        matches = json.loads(read(GEOCODER, address=address, benchmark="Public_AR_Current", format="json"))["result"]["addressMatches"]
        matches = [match for match in matches if match["addressComponents"]["zip"] == row["ZIP Code"]
                   and match["addressComponents"]["state"] == state]
        if len(matches) != 1:
            skipped.append(row["Facility ID"])
            continue
        point = [matches[0]["coordinates"][key] for key in ("x", "y")]
        if in_bounds(point, bounds):
            locations.append([row["Facility ID"], row["Facility Name"].title(), point])
    return sorted(locations), sorted(skipped)


def compile_bundle(bounds, counties):
    county_response = json.loads(read(COUNTIES, f="json", where="1=1", geometry=",".join(map(str, bounds)),
        geometryType="esriGeometryEnvelope", inSR=4326, returnGeometry="false", outFields="GEOID"))
    required = {feature["attributes"]["GEOID"] for feature in county_response["features"]}
    if required - {fips for _, _, fips, _ in counties}:
        raise ValueError(f"Missing counties in the coverage area: {sorted(required - {row[2] for row in counties})}")
    blocks = []
    west, south, east, north = bounds
    for _, _, fips, directory in counties:
        where = f"STATE='{fips[:2]}' AND COUNTY='{fips[2:]}' AND POP100>0"
        population = {}
        while True:
            doc = json.loads(read(BLOCKS, f="json", where=where, outFields="GEOID,POP100", returnGeometry="false",
                orderByFields="OBJECTID ASC", resultOffset=len(population), resultRecordCount=3000))
            rows = doc["features"]
            for row in rows:
                key, count = (row["attributes"][field] for field in ("GEOID", "POP100"))
                if key in population:
                    raise ValueError(f"Repeated population record {key}")
                population[key] = count
            if not doc.get("exceededTransferLimit") or not rows:
                break
        filename = f"tl_2020_{fips}_tabblock20"
        with ZipFile(io.BytesIO(read(f"{GEOMETRY}/{directory}/{fips}/{filename}.zip"))) as archive:
            with shapefile.Reader(
                shp=io.BytesIO(archive.read(f"{filename}.shp")),
                dbf=io.BytesIO(archive.read(f"{filename}.dbf")),
            ) as reader:
                for entry in reader.iterShapeRecords(fields=["GEOID20"]):
                    key = entry.record["GEOID20"]
                    count = population.pop(key, 0)
                    left, bottom, right, top = entry.shape.bbox
                    if not count or left > east or right < west or bottom > north or top < south:
                        continue
                    geometry = entry.shape.__geo_interface__
                    polygons = geometry["coordinates"] if geometry["type"] == "MultiPolygon" else [geometry["coordinates"]]
                    blocks.append([key, count, polygons])
        if population:
            raise ValueError(f"{len(population)} populated blocks have no TIGER footprint in {fips}")
    schools = []
    for feature in features(SCHOOLS, bounds, "NCESSCH,NAME", "1=1"):
        props = feature["properties"]
        geometry = feature["geometry"]
        if geometry["type"] == "Point" and in_bounds(geometry["coordinates"], bounds):
            schools.append([props["NCESSCH"], props["NAME"].title(), geometry["coordinates"]])
    facilities, unmatched = hospitals(bounds, counties)
    if not blocks or not schools or not facilities:
        raise ValueError("Pilot source returned no blocks, schools, or matched hospitals")
    return {"schema": 1, "bounds": bounds, "population_vintage": "2020 Census",
            "school_vintage": "NCES EDGE public schools 2023–24", "hospital_vintage": "CMS hospitals 2026-11-12",
            "blocks": sorted(blocks), "schools": sorted(schools), "hospitals": facilities,
            "unmatched_hospital_ids": unmatched}


def update_catalog(path, output, region, bundle):
    catalog = json.loads(path.read_text()) if path.exists() else {"schema": 1, "regions": []}
    if catalog["schema"] != 1:
        raise ValueError("Unsupported warning-impact catalog version")
    if output.resolve().parent != path.resolve().parent:
        raise ValueError("The catalog and regional assets must share a directory")
    payload = output.read_bytes()
    entry = {
        "asset": output.name, "region": region, "bounds": bundle["bounds"],
        "compressed_bytes": len(payload), "sha256": hashlib.sha256(payload).hexdigest(),
        "population_vintage": bundle["population_vintage"], "school_vintage": bundle["school_vintage"],
        "hospital_vintage": bundle["hospital_vintage"],
    }
    catalog["regions"] = sorted([old for old in catalog["regions"] if old["asset"] != entry["asset"]] + [entry],
                                key=lambda row: row["asset"])
    staged = path.with_suffix(".tmp")
    staged.write_text(json.dumps(catalog, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    staged.replace(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--bounds", type=float, nargs=4, metavar=("WEST", "SOUTH", "EAST", "NORTH"))
    parser.add_argument("--county", action="append", metavar="STATE:NAME:FIPS:CENSUS_DIRECTORY")
    parser.add_argument("--catalog", type=Path, help="Add this regional asset to a versioned catalog")
    parser.add_argument("--region", help="Human-readable region name for the catalog entry")
    args = parser.parse_args()
    if bool(args.bounds) != bool(args.county):
        parser.error("Supply a bounds and county set together, or use the default pilot")
    bounds = args.bounds or PILOT
    west, south, east, north = bounds
    if not (-125 <= west < east <= -66 and 24 <= south < north <= 50 and east - west <= 2 and north - south <= 2):
        parser.error("Supply a CONUS region of at most two degrees by two degrees")
    counties = tuple((state, name.upper(), fips, directory) for state, name, fips, directory in
        (value.split(":") for value in args.county)) if args.county else PILOT_COUNTIES
    if len({county[2] for county in counties}) != len(counties):
        parser.error("Supply each county FIPS code once")
    if args.catalog and args.bounds and not args.region:
        parser.error("Specify --region for a custom cataloged region")
    bundle = compile_bundle(bounds, counties)
    contents = json.dumps(bundle, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()
    args.output.write_bytes(gzip.compress(contents, mtime=0))
    if args.catalog:
        update_catalog(args.catalog, args.output, args.region or "Wichita Falls–Burkburnett, TX and OK", bundle)
    print(f"{len(bundle['blocks'])} inhabited blocks, {len(bundle['schools'])} public schools, "
          f"{len(bundle['hospitals'])} matched hospitals, {len(bundle['unmatched_hospital_ids'])} unmatched CMS addresses")


if __name__ == "__main__":
    main()
