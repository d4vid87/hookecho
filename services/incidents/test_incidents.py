import tempfile
import unittest
from pathlib import Path

from incidents import Editorial, Invalid


class EditorialTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.editorial = Editorial(Path(self.directory.name), "context-key")
        self.report = dict(
            title="Church damage", place="Birmingham", credit="Camera owner",
            occurred="2026-12-06T22:55:00Z", lat=33.52, lon=-86.81,
            description="Damage observed from a public street.", consent=True,
        )

    def test_approval_correction_duplicate_and_withdrawal(self):
        first = self.editorial.submit(self.report, b"one", "image/jpeg", "visitor", verified=True)
        duplicate = self.editorial.submit(self.report, b"one", "image/jpeg", "other", verified=True)
        self.assertIsNone(self.editorial.public(first))
        self.assertIsNone(self.editorial.media(first))
        self.editorial.publish(first, "birmingham-storm", "original")
        with self.assertRaises(Invalid):
            self.editorial.publish(duplicate, "birmingham-storm", "independent", first)
        self.editorial.publish(duplicate, "birmingham-storm", "repost", first)
        self.editorial.correct(first, {"place": "North Birmingham", "reason": "Corrected location"})
        self.assertEqual(self.editorial.public(first)["place"], "North Birmingham")
        self.assertEqual(len(self.editorial.incident("birmingham-storm")), 2)
        self.assertEqual(len(self.editorial.history(first)), 2)
        self.editorial.withdraw(first, "Consent withdrawn")
        self.assertIsNone(self.editorial.media(first))
        self.assertIsNone(self.editorial.media(duplicate))
        self.assertTrue(self.editorial.public(first)["withdrawn"])

    def test_invalid_coordinates_consent_and_quotas(self):
        with self.assertRaises(Invalid):
            self.editorial.submit(dict(self.report, lat=float("nan")), b"x", "image/jpeg", "visitor", verified=True)
        with self.assertRaises(Invalid):
            self.editorial.submit(dict(self.report, consent=False), b"x", "image/jpeg", "visitor", verified=True)
        for _ in range(3):
            self.editorial.submit(self.report, b"sample", "image/jpeg", "visitor", verified=True)
        with self.assertRaises(Invalid):
            self.editorial.submit(self.report, b"sample", "image/jpeg", "visitor", verified=True)

    def test_public_http_media_and_text_timeline(self):
        import base64
        import json
        import shutil
        import struct
        import threading
        import urllib.error
        import urllib.request
        import zlib
        from server import Server

        if not shutil.which("ffmpeg"):
            self.skipTest("media test requires ffmpeg")
        signature = b"\x89PNG\r\n\x1a\n"

        def chunk(kind, payload):
            return (struct.pack(">I", len(payload)) + kind + payload +
                    struct.pack(">I", zlib.crc32(kind + payload)))

        upload = signature + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 2, 0, 0, 0))
        upload += chunk(b"tEXt", b"redact\0private location string")
        upload += chunk(b"IDAT", zlib.compress((b"\0" + b"\xff\x80\x20" * 16) * 16)) + chunk(b"IEND", b"")
        server = Server(0, self.editorial, "editor-key", True, False, None)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        base = f"http://127.0.0.1:{server.server_port}"

        def request(path, body=None, headers=None):
            return urllib.request.urlopen(urllib.request.Request(base + path, body, headers or {}), timeout=10)

        encoded = base64.b64encode(json.dumps(self.report).encode()).decode()
        receipt = json.load(request("/api/submit", upload, {"Content-Type": "image/png", "X-HookEcho-Report": encoded}))
        number = receipt["id"]
        with self.assertRaises(urllib.error.HTTPError) as rejected:
            request(f"/media/{number}")
        self.assertEqual(rejected.exception.code, 404)
        rejected.exception.close()
        auth = {"Authorization": "Bearer editor-key", "Content-Type": "application/json"}
        review = {"id": number, "action": "publish", "relation": "original", "incident": "birmingham-storm"}
        self.assertEqual(request("/api/review", json.dumps(review).encode(), auth).status, 200)
        derivative = request(f"/media/{number}").read()
        self.assertTrue(derivative.startswith(b"\xff\xd8"))
        self.assertNotIn(b"private location string", derivative)
        self.assertIn(b"Search KBMX archive near capture time", request(f"/report/{number}").read())
        context = {"action": "context", "incident": "birmingham-storm", "kind": "Official warning",
                   "title": "NWS tornado warning", "link": "https://api.weather.gov/alerts/test",
                   "occurred": "2026-12-06T22:50:00Z", "known": "2026-12-06T22:51:00Z"}
        request("/api/review", json.dumps(context).encode(), auth)
        timeline = request("/incident/birmingham-storm").read()
        self.assertLess(timeline.index(b"NWS tornado warning"), timeline.index(b"Church damage"))
        request("/api/review", json.dumps({"action":"retire", "context_id":1}).encode(), auth)
        self.assertIn(b"Retired", request("/incident/birmingham-storm").read())
        withdraw = {"id": number, "action": "withdraw", "reason": "Consent withdrawn"}
        request("/api/review", json.dumps(withdraw).encode(), auth)
        with self.assertRaises(urllib.error.HTTPError) as withdrawn:
            request(f"/media/{number}")
        withdrawn.exception.close()
