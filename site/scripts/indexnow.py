"""Fingerprint canonical editorial content and build an IndexNow submission."""

import hashlib
from html.parser import HTMLParser
import json
from pathlib import Path
import sys
from urllib.parse import urlsplit
from xml.etree import ElementTree

ORIGIN = "https://hookecho.io"
KEY = "1310c4f86bb9b49ce8996a5d28ac7d33"
FIRST_SUBMISSION = {"/watch/moore-2013/", "/updates/", "/storms/moore-2013/"}
SITEMAP_LOC = "{http://www.sitemaps.org/schemas/sitemap/0.9}loc"
MEDIA_TAGS = {"video", "source", "track"}


class EditorialContent(HTMLParser):
    def __init__(self):
        super().__init__()
        self.canonical = None
        self.parts = []
        self.media = set()
        self.main = self.capture = self.ignore = False

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "link" and attrs.get("rel") == "canonical":
            self.canonical = attrs.get("href")
        if tag == "main":
            self.main = True
        if tag == "title" or (tag == "script" and attrs.get("type") == "application/ld+json"):
            self.capture = True
        if tag in {"script", "style"} and not self.capture:
            self.ignore = True
        if tag == "meta" and attrs.get("name") == "description":
            self.parts.append(attrs.get("content", ""))
        if not self.main:
            return
        if tag == "a":
            self.parts.append(attrs.get("href", ""))
        if tag == "img":
            self.parts.extend((attrs.get("src", ""), attrs.get("alt", "")))
        if tag in MEDIA_TAGS:
            self.media.update(attrs[key] for key in ("src", "poster") if attrs.get(key))

    def handle_data(self, data):
        if self.capture or (self.main and not self.ignore):
            if clean := " ".join(data.split()):
                self.parts.append(clean)

    def handle_endtag(self, tag):
        if tag == "main":
            self.main = False
        if tag in {"title", "script", "style"}:
            self.capture = self.ignore = False


def fingerprints(directory):
    hashes = {}
    for sitemap in sorted(directory.glob("sitemap-[0-9]*.xml")):
        for entry in ElementTree.parse(sitemap).getroot().iter(SITEMAP_LOC):
            path = urlsplit(entry.text).path
            file = directory / path.lstrip("/") / "index.html"
            if not file.is_file():
                continue
            page = EditorialContent()
            page.feed(file.read_text())
            if page.canonical != ORIGIN + path:
                continue
            for asset in sorted(page.media):
                page.parts.append(asset)
                url = urlsplit(asset)
                if not url.netloc or url.netloc == "hookecho.io":
                    media = directory / url.path.lstrip("/")
                    if media.is_file():
                        page.parts.append(hashlib.sha256(media.read_bytes()).hexdigest())
            hashes[path] = hashlib.sha256(json.dumps(page.parts).encode()).hexdigest()
    if not hashes:
        raise ValueError("No canonical pages in build")
    return hashes


def changed_urls(before, after, seed=False):
    changed = {path for path in before.keys() | after.keys() if before.get(path) != after.get(path)}
    if seed:
        changed.update(FIRST_SUBMISSION & after.keys())
    return [ORIGIN + path for path in sorted(changed)]


if __name__ == "__main__":
    if sys.argv[1] == "manifest":
        print(json.dumps(fingerprints(Path(sys.argv[2])), sort_keys=True))
    elif sys.argv[1] == "submission":
        current = json.loads(Path(sys.argv[2]).read_text())
        previous = Path(sys.argv[3])
        baseline = json.loads(previous.read_text()) if previous.is_file() else current
        print(json.dumps({
            "host": "hookecho.io",
            "key": KEY,
            "urlList": changed_urls(baseline, current, seed="--seed" in sys.argv),
        }))
