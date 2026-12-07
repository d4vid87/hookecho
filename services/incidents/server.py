"""Run the reports and editorial endpoints on a dedicated loopback origin."""
import base64
from datetime import datetime, timedelta, timezone
import hmac
import ipaddress
import json
import math
import os
import re
import threading
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlencode, urlsplit
from urllib.request import urlopen
from xml.etree import ElementTree

from incidents import Editorial, Invalid, KINDS, SLUG, now_utc

ASSETS = Path(__file__).parent
ROOT = ASSETS.parent.parent
PROGRAM = ROOT / "web"
RADARS = tuple(site for site in json.loads((ROOT / "site/src/data/nexrad-sites.json").read_text()) if site["network"] == "nexrad")
MAX_JSON = 8192
FORM = """<h1>Submit a weather report</h1>
<p>Send a photo or short clip you have permission to share. An editor reviews each report before publication. Use an approximate public location.</p>
<form id="report">
<label>Title<input name="title" maxlength="100" required></label>
<label>Nearest town and state<input name="place" maxlength="100" required></label>
<label>Approximate latitude<input name="lat" type="number" step="any" min="24" max="50" required></label>
<label>Approximate longitude<input name="lon" type="number" step="any" min="-125" max="-66" required></label>
<label>Capture time (UTC)<input name="occurred" type="datetime-local" required></label>
<label>Credit to display<input name="credit" maxlength="100" required></label>
<label>What did you observe?<textarea name="description" maxlength="2000" required></textarea></label>
<label>Photo or clip<input name="file" type="file" accept="image/jpeg,image/png,video/mp4,video/webm" required></label>
<p>Photos up to 10 MiB. Clips up to 30 seconds and 25 MiB.</p>
<label class="inline"><input name="consent" type="checkbox" required> I have permission to publish this media under the displayed credit.</label>
<button>Submit for review</button><p id="status" role="status"></p>
</form><script src="/submit.js" defer></script>"""
EDITOR = """<h1>Review reports</h1>
<form id="review">
<label>Editor token<input name="token" type="password" autocomplete="off" required></label>
<button name="action" value="list">Load inbox</button>
<div id="inbox"></div>
<label>Report number<input name="id" type="number" min="1"></label>
<label>Incident URL slug<input name="incident" maxlength="80"></label>
<label>Relationship<select name="relation"><option>original</option><option>independent</option><option>repost</option><option>survey</option></select></label>
<label>Related report number<input name="related" type="number" min="1"></label>
<label class="inline"><input name="verify_archive" type="checkbox" checked> Look up the closest available radar volume before publishing</label>
<label>Corrected fields as JSON<textarea name="update" placeholder='{"place":"North Birmingham"}'></textarea></label>
<label>Public reason for correction or withdrawal<input name="reason" maxlength="250"></label>
<button name="action" value="publish">Publish report</button>
<button name="action" value="reject">Reject pending report</button>
<button name="action" value="correct">Publish correction</button>
<button name="action" value="withdraw">Withdraw published report</button>
<details><summary>Add incident evidence or a warning</summary>
<label>Source title with place and hazard<input name="context_title" maxlength="160"></label>
<label>Source type<select name="kind"><option>Radar indication</option><option>Official warning</option><option>Field observation</option><option>Damage survey</option></select></label>
<label>Source link<input name="link" type="url"></label>
<label>Occurred (ISO time with zone)<input name="occurred"></label>
<label>First known (ISO time with zone)<input name="known"></label>
<label>Warning expiration (ISO time with zone)<input name="expires"></label>
<button name="action" value="context">Add to incident timeline</button>
<label>Evidence entry number<input name="context_id" type="number" min="1"></label>
<button name="action" value="retire">Retire cancelled or superseded evidence</button>
</details>
<details><summary>Publish HookEcho program</summary>
<label>Program snapshot from the desktop app<textarea name="program"></textarea></label>
<button name="action" value="program">Take published program live</button>
<p><a href="/program">Open project program output</a></p>
</details>
<p id="status" role="status"></p>
</form><script src="/editor.js" defer></script>"""


def page(title, body):
    return f'<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>{escape(title)} · HookEcho</title><link rel="stylesheet" href="/reports.css"><main><a href="/">HookEcho field reports</a>{body}</main></html>'.encode()


def nearest_site(report):
    weight = math.cos(math.radians(report["lat"])) ** 2
    return min(RADARS, key=lambda site:
               (site["lat"] - report["lat"]) ** 2 + (site["lon"] - report["lon"]) ** 2 * weight)["id"]


def radar_archive(report):
    """Verify archive availability at the closest site before offering a dated volume link."""
    site = nearest_site(report)
    capture = datetime.fromisoformat(report["occurred"])
    spread = timedelta(minutes=10)
    stamp = re.compile(rf"/{site}(\d{{8}}_\d{{6}})_V(?:06|08)(?:\.gz)?$")
    prefixes = {(capture + timedelta(minutes=minute)).strftime(f"%Y/%m/%d/{site}/{site}%Y%m%d_%H")
                for minute in (-10, 0, 10)}
    found = []
    try:
        for prefix in prefixes:
            query = urlencode({"list-type": "2", "prefix": prefix, "max-keys": "180"})
            with urlopen("https://unidata-nexrad-level2.s3.amazonaws.com/?" + query, timeout=3) as response:
                body = response.read(128 * 1024 + 1)
            if len(body) > 128 * 1024:
                continue
            for key in ElementTree.fromstring(body).iterfind(".//{*}Key"):
                if match := stamp.search(key.text or ""):
                    source_at = datetime.strptime(match[1], "%Y%m%d_%H%M%S").replace(tzinfo=timezone.utc)
                    if abs(source_at - capture) <= spread:
                        found.append(source_at)
    except (ValueError, OSError, ElementTree.ParseError):
        return None
    if found:
        selected = min(found, key=lambda at: (abs(at - capture), at))
        return {"site": site, "archive_at": selected.isoformat(timespec="seconds").replace("+00:00", "Z")}
    return None


def report_card(report, standalone=False):
    number = report["id"]
    heading = escape(report["title"])
    if not standalone:
        heading = f'<a href="/report/{number}">{heading}</a>'
    if report["withdrawn"]:
        return f"<article><h2>{heading}</h2><p>This report was withdrawn.</p></article>"
    relations = {"original": "Field report", "independent": "Independent report", "repost": "Repost", "survey": "Damage survey"}
    related = f' · <a href="/report/{report["related"]}">Source report</a>' if report["related"] else ""
    location = escape(report["place"])
    coordinates = f'{report["lat"]:.2f}°, {report["lon"]:.2f}°'
    map_link = "https://www.openstreetmap.org/?" + urlencode({"mlat": report["lat"], "mlon": report["lon"]}) + "#map=10/" + f'{report["lat"]}/{report["lon"]}'
    media = ""
    if standalone and report["relation"] != "repost":
        if report["kind"] == "video/mp4":
            media = f'<video controls preload="none" src="/media/{number}" aria-label="{escape(report["description"], quote=True)}"></video>'
        elif report["kind"]:
            media = f'<img loading="lazy" src="/media/{number}" alt="{escape(report["description"], quote=True)}">'
    locator = ""
    if standalone:
        # A local schematic never sends a reader's request to a third-party map service.
        x = (report["lon"] + 125) / 59 * 440 + 20
        y = (50 - report["lat"]) / 26 * 184 + 20
        locator = f'<figure><svg viewBox="0 0 480 224" width="280" role="img" aria-label="Approximate position in the contiguous U.S."><image href="/locator.svg" width="480" height="224"/><circle cx="{x:.1f}" cy="{y:.1f}" r="7" fill="#ffcb63" stroke="#101923" stroke-width="2"/></svg><figcaption>Approximate location · {coordinates} · U.S. Census Bureau boundaries</figcaption></figure>'
    radar = ""
    if standalone:
        site = report.get("site") or nearest_site(report)
        target = report.get("archive_at", report["occurred"])
        link = "https://app.hookecho.io/#goto=" + ",".join(
            (site, str(report["lon"]), str(report["lat"]), "9", target, "REF"))
        label = f"Open {site} volume near {target}" if "archive_at" in report else f"Search {site} archive near capture time"
        radar = f' · <a href="{escape(link)}">{escape(label)}</a>'
    return f'''<article><h2>{heading}</h2>
<p>{location} · {relations[report["relation"]]}{related}</p>
<dl><dt>Captured</dt><dd><time>{report["occurred"]}</time></dd><dt>Received</dt><dd><time>{report["known"]}</time></dd></dl>
<p>{escape(report["description"])}</p>{media}<p>Credit · {escape(report["credit"])}</p>{locator}
<p><a href="{escape(map_link)}">Open locator map</a>{radar}</p></article>'''


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port, editorial, token, intake, trusted_proxy, origin, *, bind="127.0.0.1"):
        self.editorial = editorial
        self.token = ("Bearer " + token).encode() if token else b""
        self.intake = intake
        self.trusted_proxy = trusted_proxy
        self.origin = origin
        self.connections = threading.BoundedSemaphore(16)
        self.uploads = threading.BoundedSemaphore(2)
        super().__init__((bind, port), Handler)

    def process_request(self, request, address):
        if not self.connections.acquire(blocking=False):
            self.shutdown_request(request)
            return
        try:
            super().process_request(request, address)
        except BaseException:
            self.connections.release()
            raise

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.connections.release()


class Handler(BaseHTTPRequestHandler):
    server_version = "HookEcho Reports"

    def setup(self):
        self.request.settimeout(12)
        super().setup()

    def log_message(self, _format, *_args):
        # Do not log IPs, private report IDs or tokens.
        pass

    def send_body(self, status, body, kind="text/html; charset=utf-8", program=False):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "private, no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        if program:
            self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'self' https://app.hookecho.io; connect-src 'self' https:; media-src https: blob:; worker-src blob:; frame-src https://app.hookecho.io; frame-ancestors 'none'; base-uri 'none'")
        else:
            self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' blob:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'")
        self.end_headers()
        self.wfile.write(body)

    def json(self, status, payload):
        self.send_body(status, json.dumps(payload).encode(), "application/json")

    def editor(self):
        auth = self.headers.get("Authorization", "").encode("utf-8")
        return bool(self.server.token and hmac.compare_digest(self.server.token, auth))

    def do_GET(self):
        path = urlsplit(self.path).path
        db = self.server.editorial
        if path == "/program":
            return self.send_body(200, (PROGRAM / "program.html").read_bytes(), program=True)
        if path == "/program.js":
            return self.send_body(200, (PROGRAM / "program.js").read_bytes(), "text/javascript")
        if path == "/program-state.json":
            return self.json(200, {"current": db.program()})
        if path == "/":
            return self.send_body(200, page("Field reports", "<h1>Field reports</h1><p><a href='/submit'>Submit a report</a></p>"))
        if path == "/submit":
            return self.send_body(200 if self.server.intake else 503,
                                  page("Submit a report", FORM if self.server.intake else "<p>Submissions are paused.</p>"))
        assets = {"/submit.js": "text/javascript", "/editor.js": "text/javascript", "/reports.css": "text/css", "/locator.svg": "image/svg+xml"}
        if path in assets:
            return self.send_body(200, (ASSETS / path[1:]).read_bytes(), assets[path])
        if path == "/editor" and self.server.token:
            return self.send_body(200, page("Review reports", EDITOR))
        if path == "/api/inbox" and self.editor():
            return self.json(200, db.inbox())
        match = re.fullmatch(r"/(report|media|api/preview)/([1-9][0-9]{0,12})", path)
        if match:
            route, number = match[1], int(match[2])
            if route == "report" and (report := db.public(number)):
                history = "".join(f'<li><time>{rev["at"]}</time> · {escape(rev["reason"])}' +
                                  (f' · Previously recorded as {escape(rev["details"]["place"])}'
                                   if rev["details"].get("place") != report.get("place") and "place" in rev["details"] else "") +
                                  "</li>" for rev in db.history(number))
                body = report_card(report, True) + f'<p><a href="/incident/{report["incident"]}">Incident timeline</a></p><h2>Revision history</h2><ol>{history}</ol>'
                return self.send_body(200, page(report["title"], body))
            if route == "media" or route == "api/preview" and self.editor():
                if media := db.media(number, private=route == "api/preview"):
                    kind, content = media
                    return self.send_body(200, content, kind)
        slug = path.removeprefix("/incident/")
        if path.startswith("/incident/") and len(slug) <= 80 and SLUG.fullmatch(slug):
            if reports := db.incident(slug):
                title = slug.replace("-", " ").capitalize()
                context = db.context(slug)
                timeline = [(report.get("occurred", report["known"]), report_card(report)) for report in reports]
                for event in context:
                    at = event["occurred"]
                    cutoff = event["expires"]
                    expires = f' · Ends {cutoff}' if cutoff else ""
                    retired = f' · Retired {event["retired"]}' if event["retired"] else ""
                    link = escape(event["link"], quote=True)
                    card = f'<article><h2>{escape(event["title"])}</h2><p>{escape(event["kind"])} · Occurred {at} · First known {event["known"]}{expires}{retired} · Entry {event["id"]}</p><a href="{link}">View source</a></article>'
                    timeline.append((at, card))
                current = [event for event in context if event["kind"] == "Official warning" and event["expires"] and not event["retired"] and event["expires"] > now_utc()]
                warning = "".join(f'<li><a href="{escape(event["link"], quote=True)}">{escape(event["title"])}</a> · Ends {event["expires"]}</li>' for event in current)
                banner = f"<h2>Published warning bulletins</h2><ul>{warning}</ul>" if warning else ""
                updated = db.last_update(slug)
                return self.send_body(200, page(title, f"<h1>{escape(title)}</h1><p>Evidence updated {updated}</p>{banner}<h2>Evidence timeline</h2>" + "".join(card for _, card in sorted(timeline))))
        self.send_body(404, page("Page unavailable", "<h1>Page unavailable</h1>"))

    def read_body(self, ceiling):
        try:
            size = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            size = 0
        if self.headers.get("Transfer-Encoding") or not 0 < size <= ceiling:
            raise Invalid("The request is empty or exceeds its size limit.")
        data = self.rfile.read(size)
        if len(data) != size:
            raise Invalid("The transfer did not finish.")
        return data

    def do_POST(self):
        self.close_connection = True
        path = urlsplit(self.path).path
        db = self.server.editorial
        if self.headers.get("Origin") not in (None, self.server.origin):
            return self.json(403, {"error": "Open the submission or editor page directly."})
        try:
            if path == "/api/submit":
                if not self.server.intake:
                    return self.json(503, {"error": "Submissions are paused."})
                kind = self.headers.get("Content-Type", "")
                encoded = self.headers.get("X-HookEcho-Report", "")
                if kind not in KINDS or not 0 < len(encoded) <= MAX_JSON:
                    raise Invalid("Choose a supported file and fill out the report.")
                fields = json.loads(base64.b64decode(encoded, validate=True))
                if not self.server.uploads.acquire(blocking=False):
                    return self.json(429, {"error": "The queue is busy. Try again shortly."})
                try:
                    ip = self.client_address[0]
                    if self.server.trusted_proxy:
                        ip = str(ipaddress.ip_address(self.headers.get("CF-Connecting-IP", "")))
                    db.purge_old_tips()
                    report = db.submit(fields, self.read_body(KINDS[kind]), kind, ip)
                finally:
                    self.server.uploads.release()
                return self.json(201, {"id": report})
            if path == "/api/review":
                if not self.editor():
                    return self.json(401, {"error": "Enter the editor token."})
                request = json.loads(self.read_body(64 * 1024))
                if not isinstance(request, dict):
                    raise Invalid("Review fields are required.")
                if request.get("action") == "context":
                    db.add_context(request)
                    return self.json(200, {"incident": request["incident"]})
                if request.get("action") == "retire":
                    db.retire_context(request.get("context_id"))
                    return self.json(200, {"incident": request.get("incident")})
                if request.get("action") == "program":
                    snapshot = request.get("snapshot")
                    if not isinstance(snapshot, dict):
                        raise Invalid("Paste the program snapshot.")
                    return self.json(200, {"revision": db.take_program(snapshot)})
                number = request.get("id")
                if type(number) is not int or not 0 < number < 10**13:
                    raise Invalid("Enter a report number.")
                action = request.get("action")
                if action == "publish":
                    archive = None
                    if request.get("verify_archive") is True:
                        pending = next((item for item in db.inbox() if item["id"] == number), None)
                        if pending:
                            archive = radar_archive(pending)
                    db.publish(number, request.get("incident"), request.get("relation"), request.get("related"), archive)
                elif action == "reject":
                    db.reject(number)
                elif action == "correct":
                    db.correct(number, request)
                elif action == "withdraw":
                    db.withdraw(number, request.get("reason"))
                else:
                    raise Invalid("Choose a review action.")
                return self.json(200, {"id": number})
            return self.json(404, {"error": "Route unavailable."})
        except Invalid as error:
            return self.json(400, {"error": str(error)})
        except (ValueError, OverflowError, TimeoutError):
            return self.json(400, {"error": "Could not read the request."})


if __name__ == "__main__":
    state = Path(os.environ["HOOKECHO_REPORTS_DIRECTORY"])
    key = os.environ["HOOKECHO_REPORTS_RATE_KEY"]
    token = os.environ.get("HOOKECHO_REPORTS_EDITOR_TOKEN", "")
    assert len(key) >= 32 and (not token or len(token) >= 32)
    intake = os.environ.get("HOOKECHO_REPORTS_INTAKE") == "1"
    if intake and not token:
        raise SystemExit("Configure the editor token before opening intake.")
    Server(int(os.environ.get("HOOKECHO_REPORTS_PORT", "8089")), Editorial(state, key), token,
           intake, os.environ.get("HOOKECHO_REPORTS_CF_PROXY") == "1",
           os.environ.get("HOOKECHO_REPORTS_ORIGIN", "http://127.0.0.1:8089"),
           bind=os.environ.get("HOOKECHO_REPORTS_BIND", "127.0.0.1")).serve_forever()
