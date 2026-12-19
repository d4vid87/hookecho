"""Offline checks of the advisory gate using synthetic OSV responses."""
import io
import json
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import dependencies as gate


class AdvisoryTests(unittest.TestCase):
    package = ("crates.io", "example", "1.2.3")

    def scan(self, active, *ids):
        response = {"results": [{"vulns": [{"id": identifier} for identifier in ids]}]}
        with (
            patch.object(gate, "inventory", return_value={self.package: active}),
            patch.object(gate.urllib.request, "urlopen", return_value=io.BytesIO(json.dumps(response).encode())),
            redirect_stdout(io.StringIO()) as output,
        ):
            code = gate.main()
        return code, output.getvalue()

    def test_maintenance_does_not_hide_another_advisory(self):
        maintenance = "RUSTSEC-2025-0134"
        self.assertEqual(self.scan(True, maintenance)[0], 0)
        code, report = self.scan(True, maintenance, "TEST-1")
        self.assertEqual(code, 1)
        self.assertIn("Maintenance crates.io example", report)
        self.assertIn("Affected crates.io example", report)
        self.assertIn("1 blocking matches", report)

    def test_locked_only_findings_stay_visible(self):
        code, report = self.scan(False, "TEST-1")
        self.assertEqual(code, 0)
        self.assertIn("Locked only crates.io example", report)

    def test_partial_results_are_not_a_clean_scan(self):
        for rows in [[], [{}, {}], [{"next_page_token": "more"}]]:
            with self.subTest(rows=rows), patch.object(
                gate.urllib.request, "urlopen", return_value=io.BytesIO(json.dumps({"results": rows}).encode())
            ), self.assertRaisesRegex(RuntimeError, "Incomplete"):
                gate.query([self.package])

    def test_network_failure_retries_then_propagates(self):
        with (
            patch.object(gate.urllib.request, "urlopen", side_effect=TimeoutError) as fetch,
            patch.object(gate.time, "sleep"),
            self.assertRaises(TimeoutError),
        ):
            gate.query([self.package])
        self.assertEqual(fetch.call_count, 3)
