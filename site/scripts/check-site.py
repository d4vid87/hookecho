"""Run after npm run build: verify the shared design and local navigation."""
from html.parser import HTMLParser
import json
from pathlib import Path
import re
from urllib.parse import parse_qs, unquote, urljoin, urlsplit
from xml.etree import ElementTree


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids, self.links, self.classes, self.frames, self.media = set(), [], [], [], []
        self.sharing = []
        self.favicons = []
        html = path.read_text(encoding="utf-8")
        self.feed(html)
        mark = "/stormfront/mark.svg"
        assert self.favicons == [mark], f"Incorrect favicon: {path}"
        logos = re.findall(r'<span class="he-wordmark"[^>]*>(.*?)</span>', html, re.S)
        assert logos and all(f'src="{mark}"' in logo and logo.strip().endswith("HOOKECHO")
                             for logo in logos), f"Missing or inconsistent wordmark: {path}"

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.add(attrs["id"])
        if tag == "link" and attrs.get("rel") == "icon":
            self.favicons.append(attrs.get("href"))
        if tag == "html":
            self.classes = attrs.get("class", "").split()
            self.palette = attrs.get("data-palette")
            self.design = attrs.get("data-design")
        if tag == "meta" and attrs.get("name") == "robots":
            self.robots = attrs.get("content", "")
        if tag == "a" and attrs.get("href"):
            self.links.append(attrs["href"])
            if "data-dfw-share" in attrs:
                self.sharing.append(attrs)
        if tag == "iframe":
            self.frames.append(attrs.get("src", ""))
        if tag == "button" and attrs.get("data-image"):
            self.media.append(attrs["data-image"])
        if tag in {"img", "video", "source", "track"}:
            self.media.extend(attrs[key] for key in ("src", "data-src", "poster") if attrs.get(key))
            self.media.extend(item.strip().split()[0] for item in attrs.get("srcset", "").split(",") if item.strip())
        if tag == "meta" and (attrs.get("property") == "og:image" or attrs.get("name") == "twitter:image"):
            self.media.append(attrs.get("content", ""))
        if "data-features" in attrs:
            for feature in json.loads(attrs["data-features"]):
                self.media.append(feature["poster"])
                if feature.get("src"):
                    self.media.append(feature["src"])


dist = Path(__file__).resolve().parents[1] / "dist"
worker = (dist / "_worker.js").read_text(encoding="utf-8")
download_list = re.search(r"const DOWNLOAD_FILES = \[(.*?)\];", worker, re.S)
assert download_list, "Missing worker download allowlist"
download_files = set(re.findall(r'"([^"]+)"', download_list.group(1)))
radar_cases = json.loads((dist / "radar-education.json").read_text(encoding="utf-8"))
pages = {p.relative_to(dist).as_posix(): Page(p) for p in dist.rglob("*.html")}
assert pages, "Build the site before checking it"
# Each chapter in the search dialog must resolve to a real section in the built guides.
entries = json.loads((dist / "docs/search.json").read_text(encoding="utf-8"))
indexed = set()
for entry in entries:
    url = urlsplit(entry["url"])
    name = url.path.lstrip("/") + "index.html"
    assert url.fragment in pages[name].ids, f"Broken chapter result: {entry['url']}"
    assert entry["text"].strip(), f"Empty chapter: {entry['url']}"
    indexed.add(name)
assert indexed == {name for name in pages if name.startswith("docs/") and name != "docs/index.html"}
checked = 0
for filename, page in pages.items():
    # The five original studies remain a separate comparison archive.
    if filename.startswith("directions/"):
        continue
    if filename in {"index.html", "weather/index.html", "download/index.html"}:
        expected = {"index.html": "setup", "weather/index.html": "stormfront", "download/index.html": "midnight"}[filename]
        assert page.design == expected, f"Missing {expected} design: {filename}"
        assert "noindex" not in getattr(page, "robots", ""), f"Page must be indexable: {filename}"
        assert not any(href.startswith("/designs/") for href in page.links), f"Preview navigation on {filename}"
        assert "/docs/storm-analysis/" in page.links, f"Missing analysis navigation: {filename}"
        if filename == "index.html":
            assert {"https://app.hookecho.io/?setup", "https://github.com/d4vid87/hookecho",
                    "/download/"} <= set(page.links), "Missing setup fallback destinations"
            entry = (dist / filename).read_text(encoding="utf-8")
            assert "location.replace('https://app.hookecho.io/?setup'" in entry
            assert "stormVolume" not in entry and "WebGL" not in entry
        if filename == "download/index.html":
            links = {href.removeprefix("/download-file/") for href in page.links if href.startswith("/download-file/")}
            assert page.palette == "midnight", "Download must use Midnight"
            assert {"/stormfront/mark.svg", "/learn/field-radar.webp"} <= set(page.media)
            assert {"/docs/install/", "/docs/install/#container", "/docs/install/#build-locally"} <= set(page.links)
            assert links == download_files, "Download page must offer all supported packages"
            assert {"p-windows", "p-linux", "p-mac", "p-android"} <= page.ids, "Missing platform deep links"
            assert "https://app.hookecho.io/" in page.links, "Missing direct link to live radar"
    elif not filename.startswith("designs/"):
        if filename.startswith("docs/"):
            markup = (dist / filename).read_text(encoding="utf-8")
            assert page.palette == "midnight" and "docs-midnight" in page.classes, filename
            assert "/stormfront/mark.svg" in page.media, f"Missing app mark: {filename}"
            assert {"/learn/night-watch.webp", "/stormfront/radar-terminal.svg"} <= set(page.media), filename
            assert not any(img.startswith("/shots/") for img in page.media), filename
            assert "hookecho:palette-preview" not in markup and "palette-preview" not in markup, filename
            if filename == "docs/storm-analysis/index.html":
                for plate in ("ref", "vel", "cc", "zdr", "high", "section"):
                    assert f"/learn/{plate}.webp" in page.media, f"Missing radar view: {plate}"
            if filename == "docs/install/index.html":
                packages = {link.removeprefix("/download-file/") for link in page.links if link.startswith("/download-file/")}
                assert packages == download_files, "Install guide must link to all packages"
        else:
            assert "site-signal" in page.classes, f"Missing Signal design: {filename}"
            assert page.palette == "carbon", f"Missing default Carbon palette: {filename}"
        assert "/docs/storm-analysis/" in page.links, f"Missing analysis navigation: {filename}"
    checked += 1
    for href in page.links:
        url = urlsplit(urljoin("https://preview.local/" + filename, href))
        if url.netloc != "preview.local" or url.scheme != "https":
            continue
        target = unquote(url.path).lstrip("/")
        if target.startswith("download-file/"):
            assert target.removeprefix("download-file/") in download_files, f"Unknown download on {filename}: {href}"
            continue
        if target == "go/replay/card":
            assert (dist / "replay-card.js").is_file(), f"Missing share card handler on {filename}: {href}"
            continue
        if target.startswith("go/education-"):
            parts = target.split("/")
            assert len(parts) == 4, f"Malformed archive link on {filename}: {href}"
            _, kind, placement, slug = parts
            assert kind in {"education-tip", "education-replay"} and placement in {"bluesky", "mastodon", "lesson", "card", "rss"}, f"Unknown education route on {filename}: {href}"
            assert slug in radar_cases, f"Unknown archive case on {filename}: {href}"
            assert radar_cases[slug]["link"].startswith("https://app.hookecho.io/#goto="), f"Invalid archive destination: {slug}"
            continue
        if not target or target.endswith("/"):
            target += "index.html"
        elif not (dist / target).is_file() and (dist / target / "index.html").is_file():
            target += "/index.html"
        assert (dist / target).is_file(), f"Broken link on {filename}: {href}"
        if url.fragment and target in pages:
            assert unquote(url.fragment) in pages[target].ids, f"Broken anchor on {filename}: {href}"
    for source in page.media:
        if source == "/replay-card.jpg":
            assert (dist / "education/moore-2013.jpg").is_file(), "Missing initial share card image"
            continue
        url = urlsplit(urljoin("https://preview.local/" + filename, source))
        if url.scheme != "https" or url.netloc not in {"preview.local", "hookecho.io"}:
            continue
        assert (dist / unquote(url.path).lstrip("/")).is_file(), f"Missing media on {filename}: {source}"

for css in dist.rglob("*.css"):
    for source in re.findall(r'url\(["\']?(/(?:shots|showcase|stormfront)/[^)"\']+)', css.read_text(encoding="utf-8")):
        assert (dist / unquote(urlsplit(source).path).lstrip("/")).is_file(), f"Missing background media in {css.name}: {source}"

assert any(src.startswith("https://app.hookecho.io/?embed#goto=") for src in pages["weather/index.html"].frames), "Weather must embed the actual HookEcho radar"
for filename in ("weather/index.html", "radar/kfws/index.html"):
    assert any(link.startswith("https://app.hookecho.io/#goto=") and link.endswith(",launch")
               for link in pages[filename].links), f"Missing first-visit radar launch on {filename}"
watch_path = "watch/moore-2013/index.html"
watch_url = "https://hookecho.io/watch/moore-2013/"
assert watch_path in pages, "Missing the dedicated Moore watch page"
watch_html = (dist / watch_path).read_text(encoding="utf-8")
assert 'rel="canonical" href="' + watch_url + '"' in watch_html
video = json.loads(re.search(r'<script type="application/ld\+json">([^<]+)</script>', watch_html)[1])
assert video["@type"] == "VideoObject" and urlsplit(video["contentUrl"]).path.endswith("/moore-2013-single.mp4")
assert "transcript" in pages[watch_path].ids and 'kind="captions"' in watch_html
assert video["contentUrl"] in {urljoin(watch_url, media) for media in pages[watch_path].media}
sitemap_ns = {"sm": "http://www.sitemaps.org/schemas/sitemap/0.9", "video": "http://www.google.com/schemas/sitemap-video/1.1"}
video_sitemap = ElementTree.parse(dist / "sitemap-video.xml")
assert video_sitemap.findtext("sm:url/sm:loc", namespaces=sitemap_ns) == watch_url
assert video_sitemap.findtext("sm:url/video:video/video:content_loc", namespaces=sitemap_ns) == video["contentUrl"]
assert ElementTree.parse(dist / "sitemap-index.xml").find(".//sm:loc[.='https://hookecho.io/sitemap-video.xml']", sitemap_ns) is not None
assert "/rss.xml" in pages["updates/index.html"].links
assert ElementTree.parse(dist / "rss.xml").find("channel/item/link[.='https://hookecho.io/watch/moore-2013/?from=rss']") is not None
assert "/watch/moore-2013/" in pages["storms/moore-2013/index.html"].links
assert radar_cases["moore-2013"]["watch"] == "/watch/moore-2013/"

obs_links = [link for link in pages["embed/index.html"].sharing if link["data-dfw-share"] == "obs"]
assert {link["href"] for link in obs_links} == {
    "https://app.hookecho.io/?embed#goto=KFWS,-97.3031,32.5731,8",
    "https://mystormdesk.com/display/dfw/?view=conditions",
}, "OBS links must open the recommended KFWS embed and StormDesk conditions"
assert all(link.get("draggable") == "true" for link in obs_links)

classroom_paths = {"/" + watch_path.removesuffix("index.html")}
classroom_paths.update(f"/storms/{slug}/" for slug in radar_cases)
for filename, page in pages.items():
    classroom_links = [link for link in page.sharing if link["data-dfw-share"] == "classroom"]
    path = "/" + filename.removesuffix("index.html")
    if path not in classroom_paths:
        assert not classroom_links, f"Unexpected Classroom share on {filename}"
        continue
    assert len(classroom_links) == 1 and "classroom-exercise" in page.ids, f"Missing classroom exercise or share link on {filename}"
    link = classroom_links[0]
    destination = urlsplit(link["href"])
    assert (destination.scheme, destination.netloc, destination.path) == ("https", "classroom.google.com", "/share")
    assert parse_qs(destination.query) == {"url": ["https://hookecho.io" + path]}
    assert "noreferrer" in link.get("rel", "").split()

print(f"Verified homepage design, local links, download routes, and media across {checked} pages.")
