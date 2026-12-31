"""Check locked Rust versions, Android declarations and browser engines against OSV."""

import json
import re
import subprocess
import time
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# RustSec reports end-of-maintenance as well as vulnerabilities. Keep these
# notices visible. A different advisory for the same package still fails CI.
MAINTENANCE = {
    "RUSTSEC-2023-0089",  # atomic-polyfill
    "RUSTSEC-2025-0141",  # bincode
    "RUSTSEC-2025-0134",  # rustls-pemfile
    "RUSTSEC-2026-0192",  # ttf-parser
    "RUSTSEC-2026-0370", "RUSTSEC-2026-0371", "RUSTSEC-2026-0372",  # zvariant and zbus
    "RUSTSEC-2026-0543", "RUSTSEC-2026-0555", "RUSTSEC-2026-0559",  # chrono and chrono-tz
}


def inventory():
    packages = {}
    for directory in (ROOT, ROOT / "scripts/strikes-relay"):
        lock = tomllib.loads((directory / "Cargo.lock").read_text(encoding="utf8"))
        tree = subprocess.check_output(
            ["cargo", "tree", "--locked", "--workspace", "--target", "all",
             "--prefix", "none", "--format", "{p}", "--color", "never"],
            cwd=directory, encoding="utf8",
        )
        selected = set(re.findall(r"^([\w-]+) v(\S+)", tree, re.MULTILINE))
        if not selected:
            raise RuntimeError("Empty Cargo dependency tree")
        for package in lock["package"]:
            name, version = package["name"], package["version"]
            if "source" not in package and not (ROOT / "vendor" / name).is_dir():
                continue
            key = ("crates.io", name, version)
            packages[key] = packages.get(key, False) or (name, version) in selected

    android = ROOT / "android"
    app = (android / "app/build.gradle.kts").read_text(encoding="utf8")
    for name, version in re.findall(r'"([\w.-]+:[\w.-]+):([\d.]+)"', app):
        packages["Maven", name, version] = True
    plugins = (android / "build.gradle.kts").read_text(encoding="utf8")
    for plugin, name in {
        "com.google.gms.google-services": "com.google.gms:google-services",
        "com.android.application": "com.android.tools.build:gradle",
        "org.jetbrains.kotlin.android": "org.jetbrains.kotlin:kotlin-gradle-plugin",
        "org.jetbrains.kotlin.plugin.compose": "org.jetbrains.kotlin:compose-compiler-gradle-plugin",
    }.items():
        version = re.search(r'id\("' + re.escape(plugin) + r'"\) version "([^"]+)"', plugins)
        if not version:
            raise ValueError(f"Missing plugin version for {plugin}")
        packages["Maven", name, version[1]] = True
    voice = (ROOT / "scripts/web/piper-runtime.sh").read_text(encoding="utf8")
    for name, version in re.findall(r"registry.npmjs.org/(.+?)/-/[^/']+?-(\d+\.\d+\.\d+)\.tgz", voice):
        packages["npm", name, version] = True
    for name, version in re.findall(r"cdn.jsdelivr.net/npm/(@[^@]+)@([\d.]+)/", voice):
        packages["npm", name, version] = True
    if sum(key[0] == "npm" for key in packages) < 3:
        raise ValueError("Browser voice engine versions missing")
    return packages


def query(batch):
    body = {"queries": [{"package": {"ecosystem": e, "name": n}, "version": v}
                        for e, n, v in batch]}
    request = urllib.request.Request("https://api.osv.dev/v1/querybatch",
                                     data=json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                rows = json.load(response)["results"]
            if len(rows) != len(batch) or any(row.get("next_page_token") for row in rows):
                raise RuntimeError("Incomplete OSV response")
            return rows
        except (urllib.error.URLError, TimeoutError):
            if attempt == 2:
                raise
            time.sleep(2 ** attempt)


def main():
    packages = inventory()
    keys = sorted(packages)
    failures = 0
    for start in range(0, len(keys), 500):
        batch = keys[start:start + 500]
        for key, result in zip(batch, query(batch), strict=True):
            for advisory in result.get("vulns", []):
                identifier = advisory["id"]
                if not packages[key]:
                    status = "Locked only"
                elif identifier in MAINTENANCE:
                    status = "Maintenance"
                else:
                    status = "Affected"
                    failures += 1
                print(status, *key, f"https://osv.dev/vulnerability/{identifier}")
    print(f"Checked {len(keys)} package versions with {failures} blocking matches")
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
