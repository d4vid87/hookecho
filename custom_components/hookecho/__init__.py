"""HookEcho integration: poll a local `hookecho --serve` for conditions and alerts."""

from __future__ import annotations

import logging
from collections import Counter

import aiohttp
from homeassistant.config_entries import ConfigEntry
from homeassistant.const import Platform
from homeassistant.core import HomeAssistant, callback
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed

from .const import CONF_HOST, CONF_PORT, DOMAIN, KEY_NAME, UPDATE_INTERVAL, indexed_spots, status_url

_LOGGER = logging.getLogger(__name__)

PLATFORMS = [Platform.SENSOR, Platform.BINARY_SENSOR, Platform.CAMERA]


class HookEchoCoordinator(DataUpdateCoordinator):
    """Fetches `/status.json` and hands out one dict per location, keyed by marker identity."""

    def __init__(self, hass: HomeAssistant, host: str, port: int, entry_id: str) -> None:
        super().__init__(
            hass, _LOGGER, name=DOMAIN, update_interval=UPDATE_INTERVAL
        )
        self.entry_id = entry_id
        self.host = host
        self.port = port
        self._session = async_get_clientsession(hass)

    async def _async_update_data(self) -> dict[str, dict]:
        try:
            async with self._session.get(
                status_url(self.host, self.port),
                timeout=aiohttp.ClientTimeout(total=30),
            ) as resp:
                resp.raise_for_status()
                return indexed_spots(await resp.json(content_type=None))
        except Exception as err:  # noqa: BLE001 — any failure is one failed poll
            raise UpdateFailed(f"hookecho at {self.host}:{self.port}: {err}") from err

    def watch_locations(self, entry, add, factory):
        """Register new locations once, retaining unavailable entities on removal."""
        known = set()
        registry = er.async_get(self.hass)

        @callback
        def discover():
            entities = []
            counts = Counter(row[KEY_NAME] for row in self.data.values())
            for key, data in self.data.items():
                if key in known:
                    continue
                for entity in factory(key):
                    # Preserve automation references when upgrading a named entity.
                    name = data[KEY_NAME]
                    if counts[name] == 1:
                        old = f"hookecho_{name}_{entity.sensor_key}"
                        platform = entity.registry_domain
                        old_id = registry.async_get_entity_id(platform, DOMAIN, old)
                        new_id = registry.async_get_entity_id(platform, DOMAIN, entity.unique_id)
                        if old_id and not new_id and registry.async_get(old_id).config_entry_id == entry.entry_id:
                            registry.async_update_entity(old_id, new_unique_id=entity.unique_id)
                    entities.append(entity)
                known.add(key)
            if entities:
                add(entities)

        discover()
        entry.async_on_unload(self.async_add_listener(discover))


async def async_setup_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    coordinator = HookEchoCoordinator(
        hass, entry.data[CONF_HOST], entry.data[CONF_PORT], entry.entry_id
    )
    await coordinator.async_config_entry_first_refresh()
    hass.data.setdefault(DOMAIN, {})[entry.entry_id] = coordinator
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    return True


async def async_unload_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    unloaded = await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
    if unloaded:
        hass.data[DOMAIN].pop(entry.entry_id)
    return unloaded
