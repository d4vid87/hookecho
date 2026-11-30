import tempfile
import unittest
from pathlib import Path

from indexnow import changed_urls, fingerprints


class IndexNowTest(unittest.TestCase):
    def test_changed_canonicals_include_additions_updates_and_removals(self):
        before = {"/removed/": "1", "/updated/": "1", "/same/": "1"}
        after = {"/added/": "1", "/updated/": "2", "/same/": "1"}
        self.assertEqual(changed_urls(before, after), [
            "https://hookecho.io/added/", "https://hookecho.io/removed/", "https://hookecho.io/updated/",
        ])

    def test_fingerprints_ignore_asset_bundles_and_identify_changed_watch_media(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "sitemap-0.xml").write_text(
                '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
                '<url><loc>https://hookecho.io/</loc></url></urlset>'
            )
            page = directory / "index.html"
            markup = (
                '<link rel="canonical" href="https://hookecho.io/">'
                '<main data-astro-cid-original><h1>Replay</h1><video src="/clip.mp4"></video></main>'
                '<script src="/_astro/original.js"></script>'
            )
            page.write_text(markup)
            media = directory / "clip.mp4"
            media.write_text("original")
            before = fingerprints(directory)
            page.write_text(markup.replace("original", "rebuilt"))
            self.assertEqual(before, fingerprints(directory))
            media.write_text("updated")
            self.assertEqual(changed_urls(before, fingerprints(directory)), ["https://hookecho.io/"])


if __name__ == "__main__":
    unittest.main()
