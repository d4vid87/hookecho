"""Private editorial queue and public, revisioned incident records."""
import hashlib
import hmac
import json
import math
import re
import sqlite3
import time
from contextlib import contextmanager
from datetime import datetime, timezone
from urllib.parse import urlsplit

HOUR = 3600
MIB = 1024 * 1024
KINDS = {"image/jpeg": 10 * MIB, "image/png": 10 * MIB, "video/mp4": 25 * MIB, "video/webm": 25 * MIB}
SLUG = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
SCAN = re.compile(r"[A-Z][A-Z0-9]{3}")


class Invalid(ValueError):
    pass


def timestamp(value):
    try:
        parsed = datetime.fromisoformat(value)
        if parsed.utcoffset() is not None and 2000 <= parsed.year <= 2100:
            return parsed.astimezone(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
    except (AttributeError, TypeError, ValueError):
        pass
    raise Invalid("Enter a date and time with a time zone.")


def now_utc():
    return timestamp(datetime.now(timezone.utc).isoformat())


def clean_report(report, *, submitted=False):
    if not isinstance(report, dict):
        raise Invalid("Report fields are required.")
    limits = {"title": 100, "place": 100, "credit": 100, "description": 2000}
    clean = {}
    for key, limit in limits.items():
        value = report.get(key)
        if not isinstance(value, str) or not 0 < len(value.strip()) <= limit:
            raise Invalid(f"Enter {key} (up to {limit} characters).")
        clean[key] = value.strip()
    clean["occurred"] = timestamp(report.get("occurred"))
    if submitted and clean["occurred"] > now_utc():
        raise Invalid("Capture time is in the future.")
    if submitted and report.get("consent") is not True:
        raise Invalid("Permission to publish is required.")
    for key, low, high in (("lat", 24, 50), ("lon", -125, -66)):
        value = report.get(key)
        if type(value) not in (float, int) or not math.isfinite(value) or not low <= value <= high:
            raise Invalid("Enter the approximate location in the contiguous U.S.")
        clean[key] = round(value, 2)
    if site := report.get("site"):
        if not isinstance(site, str) or not SCAN.fullmatch(site):
            raise Invalid("Enter a valid radar station.")
        clean["site"] = site
    if report.get("archive_at"):
        clean["archive_at"] = timestamp(report["archive_at"])
    return clean


class Editorial:
    def __init__(self, directory, rate_key, quota=512 * MIB):
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.database = directory / "incidents.sqlite3"
        self.key = rate_key.encode()
        self.quota = quota
        with self.connect() as db:
            db.execute("PRAGMA journal_mode=WAL")
            db.executescript("""
              CREATE TABLE IF NOT EXISTS reports (
                id INTEGER PRIMARY KEY, details TEXT NOT NULL, known TEXT NOT NULL,
                received INTEGER NOT NULL, visitor TEXT NOT NULL, digest TEXT NOT NULL,
                kind TEXT, media BLOB, incident TEXT, relation TEXT, related INTEGER,
                withdrawn INTEGER NOT NULL DEFAULT 0, consent INTEGER NOT NULL DEFAULT 1
              );
              CREATE TABLE IF NOT EXISTS revisions (
                id INTEGER PRIMARY KEY, report INTEGER NOT NULL, at TEXT NOT NULL,
                reason TEXT NOT NULL, details TEXT NOT NULL
              );
              CREATE TABLE IF NOT EXISTS context (
                id INTEGER PRIMARY KEY, incident TEXT NOT NULL, kind TEXT NOT NULL,
                title TEXT NOT NULL, occurred TEXT NOT NULL, known TEXT NOT NULL,
                link TEXT NOT NULL, expires TEXT
              );
              CREATE TABLE IF NOT EXISTS program (
                output INTEGER PRIMARY KEY CHECK(output=1), scene TEXT NOT NULL
              );
              CREATE TABLE IF NOT EXISTS context_retired (
                context INTEGER PRIMARY KEY, at TEXT NOT NULL
              );
              CREATE INDEX IF NOT EXISTS incident_reports ON reports (incident);
              CREATE INDEX IF NOT EXISTS recent_tips ON reports (visitor, received);
            """)
        self.database.chmod(0o600)

    @contextmanager
    def connect(self):
        connection = sqlite3.connect(self.database)
        connection.row_factory = sqlite3.Row
        try:
            with connection:
                yield connection
        finally:
            connection.close()

    def check_intake(self, db, visitor, size):
        first = int(time.time()) - HOUR
        per_ip = db.execute("SELECT count(*) FROM reports WHERE visitor=? AND received>?", (visitor, first)).fetchone()[0]
        hourly = db.execute("SELECT count(*) FROM reports WHERE received>?", (first,)).fetchone()[0]
        used = db.execute("SELECT coalesce(sum(length(media)),0) FROM reports").fetchone()[0]
        if per_ip >= 3 or hourly >= 60 or used + size > self.quota:
            raise Invalid("The submission queue is full. Try again later.")

    def visitor(self, origin):
        return hmac.digest(self.key, origin.encode(), "sha256").hex()

    def submit(self, report, media, kind, visitor, *, verified=False):
        clean = clean_report(report, submitted=True)
        clean.pop("archive_at", None)
        clean.pop("site", None)
        if kind not in KINDS or not 0 < len(media) <= KINDS[kind]:
            raise Invalid("Unsupported media or file is too large.")
        visitor = self.visitor(visitor)
        with self.connect() as db:
            self.check_intake(db, visitor, len(media))
        if not verified:
            from media import normalize
            kind, derivative = normalize(kind, media)
        else:
            derivative = media
        digest = hashlib.sha256(media).hexdigest()
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            self.check_intake(db, visitor, len(derivative))
            return db.execute(
                "INSERT INTO reports (details,known,received,visitor,digest,kind,media) VALUES(?,?,?,?,?,?,?)",
                (json.dumps(clean), now_utc(), int(time.time()), visitor, digest, kind, derivative),
            ).lastrowid

    def inbox(self):
        with self.connect() as db:
            rows = db.execute(
                "SELECT id,details,known,kind FROM reports WHERE incident IS NULL AND withdrawn=0 AND media IS NOT NULL ORDER BY id DESC LIMIT 100"
            ).fetchall()
        return [dict(json.loads(row["details"]), id=row["id"], known=row["known"], kind=row["kind"]) for row in rows]

    def reject(self, report):
        with self.connect() as db:
            result = db.execute("UPDATE reports SET media=NULL,withdrawn=1 WHERE id=? AND incident IS NULL AND withdrawn=0", (report,))
            if result.rowcount != 1:
                raise Invalid("Submission is unavailable for review.")

    def publish(self, report, incident, relation, related=None, archive=None):
        if not isinstance(incident, str) or len(incident) > 80 or not SLUG.fullmatch(incident):
            raise Invalid("Use a short incident slug with lowercase letters, numbers and hyphens.")
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT * FROM reports WHERE id=? AND incident IS NULL AND withdrawn=0", (report,)).fetchone()
            if not row:
                raise Invalid("Submission is unavailable for review.")
            source = db.execute("SELECT * FROM reports WHERE id=? AND incident=? AND withdrawn=0", (related, incident)).fetchone()
            if relation not in ("original", "independent", "repost", "survey"):
                raise Invalid("Choose how the report relates to the incident.")
            if relation != "original" and not source:
                raise Invalid("Select an already published source in this incident.")
            duplicate = db.execute("SELECT id FROM reports WHERE digest=? AND incident=? AND withdrawn=0 AND relation!='repost'", (row["digest"], incident)).fetchone()
            if relation != "repost" and duplicate:
                raise Invalid(f"This file is already published as report {duplicate['id']}. Link it as a repost.")
            if relation == "repost" and source["relation"] == "repost":
                related = source["related"]
            details = row["details"]
            if archive:
                details = json.dumps(dict(json.loads(details), **archive))
            db.execute("UPDATE reports SET incident=?,relation=?,related=?,details=?,media=CASE WHEN ?='repost' THEN NULL ELSE media END WHERE id=?",
                       (incident, relation, related if relation != "original" else None, details, relation, report))
            db.execute("INSERT INTO revisions (report,at,reason,details) VALUES (?,?,?,?)",
                       (report, now_utc(), "Published", details))

    def correct(self, report, update):
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT details FROM reports WHERE id=? AND incident IS NOT NULL AND withdrawn=0", (report,)).fetchone()
            if not row:
                raise Invalid("Published report is unavailable.")
            reason = update.get("reason")
            if not isinstance(reason, str) or not 0 < len(reason.strip()) <= 250:
                raise Invalid("Enter a public reason for the correction.")
            before = json.loads(row["details"])
            fields = dict(before, **{key: update[key] for key in ("title", "place", "credit", "description", "occurred", "lat", "lon") if key in update})
            clean = clean_report(fields)
            if any(clean[key] != before[key] for key in ("lat", "lon", "occurred")):
                clean.pop("archive_at", None)
                clean.pop("site", None)
            details = json.dumps(clean)
            db.execute("UPDATE reports SET details=? WHERE id=?", (details, report))
            db.execute("INSERT INTO revisions (report,at,reason,details) VALUES (?,?,?,?)", (report, now_utc(), reason.strip(), details))

    def withdraw(self, report, reason):
        if not isinstance(reason, str) or not 0 < len(reason.strip()) <= 250:
            raise Invalid("Enter a public reason for withdrawal.")
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT details FROM reports WHERE id=? AND incident IS NOT NULL AND withdrawn=0", (report,)).fetchone()
            if not row:
                raise Invalid("Published report is unavailable.")
            # Remove prior descriptions and positions when the consent supporting their publication ends.
            details = json.dumps({"title": "Report withdrawn"})
            db.execute("UPDATE reports SET media=NULL, withdrawn=1, details=? WHERE id=? OR (relation='repost' AND related=?)",
                       (details, report, report))
            db.execute("UPDATE revisions SET details=? WHERE report=? OR report IN (SELECT id FROM reports WHERE relation='repost' AND related=?)", (details, report, report))
            db.execute("INSERT INTO revisions (report,at,reason,details) VALUES (?,?,?,?)", (report, now_utc(), reason.strip(), details))

    @staticmethod
    def public_row(row):
        return dict(json.loads(row["details"]), id=row["id"], known=row["known"],
                    incident=row["incident"], relation=row["relation"], related=row["related"],
                    kind=row["kind"], withdrawn=bool(row["withdrawn"]))

    def public(self, report):
        with self.connect() as db:
            row = db.execute("SELECT id,details,known,incident,relation,related,kind,withdrawn FROM reports WHERE id=? AND incident IS NOT NULL", (report,)).fetchone()
        return self.public_row(row) if row else None

    def incident(self, slug):
        with self.connect() as db:
            rows = db.execute("SELECT id,details,known,incident,relation,related,kind,withdrawn FROM reports WHERE incident=? ORDER BY known,id", (slug,)).fetchall()
        reports = [self.public_row(row) for row in rows]
        return sorted(reports, key=lambda report: (report.get("occurred", report["known"]), report["known"]))

    def history(self, report):
        with self.connect() as db:
            rows = db.execute("SELECT at,reason,details FROM revisions WHERE report=? ORDER BY id DESC", (report,)).fetchall()
        return [dict(at=row["at"], reason=row["reason"], details=json.loads(row["details"])) for row in rows]

    def media(self, report, private=False):
        with self.connect() as db:
            row = db.execute("SELECT kind,media,related,relation FROM reports WHERE id=? AND withdrawn=0 AND (incident IS NOT NULL OR ?)", (report, private)).fetchone()
            if row and row["relation"] == "repost":
                row = db.execute("SELECT kind,media FROM reports WHERE id=? AND withdrawn=0 AND incident IS NOT NULL", (row["related"],)).fetchone()
            return (row["kind"], row["media"]) if row and row["media"] else None

    def add_context(self, payload):
        incident, title, kind, link = (payload.get(key) for key in ("incident", "title", "kind", "link"))
        if not isinstance(incident, str) or len(incident) > 80 or not SLUG.fullmatch(incident):
            raise Invalid("Enter a valid incident slug.")
        if not isinstance(title, str) or not 0 < len(title.strip()) <= 160:
            raise Invalid("Enter a short source title.")
        if kind not in ("Radar indication", "Official warning", "Field observation", "Damage survey"):
            raise Invalid("Choose a source category.")
        try:
            source = urlsplit(link)
        except (AttributeError, ValueError):
            raise Invalid("Enter a valid public source link.") from None
        if not isinstance(link, str) or len(link) > 1000 or source.scheme != "https" or source.username or source.password or source.port:
            raise Invalid("Enter a valid public source link.")
        if kind == "Official warning" and (not source.hostname or
                not (source.hostname == "weather.gov" or source.hostname.endswith(".weather.gov"))):
            raise Invalid("Official warnings require an NWS source link.")
        if not source.hostname:
            raise Invalid("Enter a valid public source link.")
        occurred = timestamp(payload.get("occurred"))
        known = timestamp(payload.get("known"))
        expires = timestamp(payload["expires"]) if payload.get("expires") else None
        if occurred > known or known > now_utc() or expires and expires <= occurred:
            raise Invalid("Check the occurrence, first-known and expiration times.")
        with self.connect() as db:
            exists = db.execute("SELECT 1 FROM reports WHERE incident=?", (incident,)).fetchone()
            if not exists:
                raise Invalid("Publish a field report for this incident first.")
            db.execute("INSERT INTO context (incident,kind,title,occurred,known,link,expires) VALUES(?,?,?,?,?,?,?)",
                       (incident, kind, title.strip(), occurred, known, link, expires))

    def context(self, slug):
        with self.connect() as db:
            return [dict(row) for row in db.execute("""
                SELECT context.*, context_retired.at AS retired FROM context
                LEFT JOIN context_retired ON context.id=context_retired.context
                WHERE context.incident=? ORDER BY occurred,id
            """, (slug,))]

    def retire_context(self, entry):
        if type(entry) is not int or not 0 < entry < 10**13:
            raise Invalid("Enter the evidence entry number.")
        with self.connect() as db:
            result = db.execute(
                "INSERT OR IGNORE INTO context_retired(context,at) SELECT id,? FROM context WHERE id=?",
                (now_utc(), entry),
            )
            if result.rowcount != 1:
                raise Invalid("Evidence is already retired or unavailable.")

    def last_update(self, slug):
        with self.connect() as db:
            return db.execute("""
                SELECT max(at) FROM (
                  SELECT known AS at FROM reports WHERE incident=?
                  UNION ALL SELECT revisions.at FROM revisions JOIN reports ON reports.id=revisions.report WHERE reports.incident=?
                  UNION ALL SELECT known FROM context WHERE incident=?
                  UNION ALL SELECT context_retired.at FROM context_retired JOIN context ON context_retired.context=context.id WHERE context.incident=?
                )
            """, (slug, slug, slug, slug)).fetchone()[0]

    def program(self):
        with self.connect() as db:
            row = db.execute("SELECT scene FROM program WHERE output=1").fetchone()
        return json.loads(row["scene"]) if row else None

    def take_program(self, snapshot):
        scene = snapshot.get("scene")
        if not isinstance(scene, str) or len(scene) > 48_000 or not re.fullmatch(r"[A-Za-z0-9_-]+", scene):
            raise Invalid("Paste a HookEcho program snapshot.")
        import base64
        decoded = json.loads(base64.urlsafe_b64decode(scene + "=" * (-len(scene) % 4)))
        if not isinstance(decoded, dict) or decoded.get("version") != 1 or not isinstance(decoded.get("workspace"), dict):
            raise Invalid("Unsupported HookEcho program snapshot.")
        published = {"scene": scene}
        if camera := snapshot.get("camera"):
            if not isinstance(camera, dict):
                raise Invalid("Invalid camera.")
            url, credit = camera.get("url"), camera.get("credit")
            parts = urlsplit(url)
            if not isinstance(url, str) or len(url) > 1200 or parts.scheme != "https" or parts.query or parts.fragment or parts.username or parts.password or not parts.hostname or "." not in parts.hostname or not parts.path.endswith((".mp4", ".m3u8")):
                raise Invalid("The camera must use a public HTTPS URL.")
            if not isinstance(credit, str) or not 0 < len(credit) <= 160:
                raise Invalid("Camera credit is required.")
            published["camera"] = {"url": url, "credit": credit}
        if forecast := snapshot.get("forecast"):
            if not isinstance(forecast, list) or len(forecast) != 2 or not all(isinstance(v, str) and len(v) <= 1000 for v in forecast):
                raise Invalid("Invalid forecast card.")
            published["forecast"] = forecast
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT scene FROM program WHERE output=1").fetchone()
            published["revision"] = json.loads(row["scene"])["revision"] + 1 if row else 1
            db.execute("INSERT OR REPLACE INTO program(output,scene) VALUES(1,?)", (json.dumps(published),))
        return published["revision"]

    def purge_old_tips(self):
        with self.connect() as db:
            db.execute("DELETE FROM reports WHERE incident IS NULL AND received < ?", (int(time.time()) - 7 * 24 * HOUR,))
            db.execute("UPDATE reports SET visitor='' WHERE visitor!='' AND received < ?", (int(time.time()) - 24 * HOUR,))
