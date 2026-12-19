"""Exercise the real coordinator against a minimal in-memory HA registry."""
import importlib.util
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch


def load_integration():
    path = Path(__file__).resolve().parents[1] / "custom_components/hookecho/__init__.py"
    spec = importlib.util.spec_from_file_location("hookecho_test", path)
    integration = importlib.util.module_from_spec(spec)
    modules = {name: Mock() for name in (
        "aiohttp", "homeassistant", "homeassistant.config_entries", "homeassistant.const",
        "homeassistant.helpers", "homeassistant.helpers.aiohttp_client",
    )}
    modules[spec.name] = integration
    modules["homeassistant.core"] = SimpleNamespace(HomeAssistant=object, callback=lambda f: f)
    modules["homeassistant.helpers.update_coordinator"] = SimpleNamespace(
        DataUpdateCoordinator=object, UpdateFailed=RuntimeError,
    )
    with patch.dict(sys.modules, modules):
        spec.loader.exec_module(integration)
    return integration


class LocationTests(unittest.TestCase):
    def setUp(self):
        self.ha = load_integration()

    def test_marker_identity_survives_rename_and_duplicate_names(self):
        rows = [{"name": "Home", "marker_id": marker} for marker in ("a", "b")]
        self.assertEqual(set(self.ha.indexed_spots(rows)), {"id:a", "id:b"})
        rows[0]["name"] = "Cabin"
        self.assertEqual(self.ha.indexed_spots(rows)["id:a"]["name"], "Cabin")
        self.assertEqual(set(self.ha.indexed_spots([{"name": "Home"}])), {"name:Home"})

    def test_rejects_ambiguous_or_malformed_reports(self):
        for report in [None, {}, [None], [{"name": 1}], [{"name": "A"}] * 2,
                       [{"name": "A", "marker_id": "x"}, {"name": "B", "marker_id": "x"}]]:
            with self.subTest(report=report), self.assertRaises(ValueError):
                self.ha.indexed_spots(report)

    def test_discovery_migrates_only_owned_entities_and_does_not_duplicate(self):
        coordinator = Mock()
        coordinator.data = {"id:a": {"name": "Home"}, "id:b": {"name": "Work"}}
        registry = self.ha.er.async_get.return_value
        registry.async_get_entity_id.side_effect = lambda domain, integration, uid: {
            "hookecho_Home_temp": "sensor.home", "hookecho_Work_temp": "sensor.work",
        }.get(uid)
        registry.async_get.side_effect = lambda key: SimpleNamespace(
            config_entry_id="mine" if key == "sensor.home" else "another")
        entry = Mock(entry_id="mine")
        added = []

        def factory(key):
            return [SimpleNamespace(unique_id=key, registry_domain="sensor", sensor_key="temp")]

        self.ha.HookEchoCoordinator.watch_locations(coordinator, entry, added.extend, factory)
        discover = coordinator.async_add_listener.call_args.args[0]
        coordinator.data = {}
        discover()
        coordinator.data = {"id:a": {"name": "New name"}, "id:c": {"name": "Cabin"}}
        discover()
        discover()
        self.assertEqual([e.unique_id for e in added], ["id:a", "id:b", "id:c"])
        registry.async_update_entity.assert_called_once_with("sensor.home", new_unique_id="id:a")
        entry.async_on_unload.assert_called_once_with(coordinator.async_add_listener.return_value)
