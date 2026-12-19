"""Is anything warned here right now — the thing an automation actually triggers on."""

from __future__ import annotations

from homeassistant.components.binary_sensor import (
    BinarySensorDeviceClass,
    BinarySensorEntity,
)
from homeassistant.config_entries import ConfigEntry
from homeassistant.core import HomeAssistant
from homeassistant.helpers.entity_platform import AddEntitiesCallback

from . import HookEchoCoordinator
from .const import (
    DOMAIN,
    KEY_ALERT_ESCALATION,
    KEY_ALERT_EVENT,
    KEY_ALERT_UNTIL,
    KEY_ALERTS,
    KEY_ALERTS_COMPLETE,
)
from .sensor import HookEchoEntity


async def async_setup_entry(
    hass: HomeAssistant, entry: ConfigEntry, async_add_entities: AddEntitiesCallback
) -> None:
    coordinator: HookEchoCoordinator = hass.data[DOMAIN][entry.entry_id]
    coordinator.watch_locations(
        entry, async_add_entities, lambda spot: [HookEchoAlertActive(coordinator, spot)]
    )


class HookEchoAlertActive(HookEchoEntity, BinarySensorEntity):
    """On while an NWS alert covers, or comes within the watch radius of, this location."""

    registry_domain = "binary_sensor"
    _attr_name = "alert"
    _attr_device_class = BinarySensorDeviceClass.SAFETY

    def __init__(self, coordinator: HookEchoCoordinator, spot: str) -> None:
        super().__init__(coordinator, spot)
        self.identify("alert_active")

    @property
    def available(self) -> bool:
        # Known alerts remain actionable with partial coverage. Older servers omit this field.
        return super().available and (self.is_on or self.spot.get(KEY_ALERTS_COMPLETE, True))

    @property
    def is_on(self) -> bool:
        return bool(self.spot.get(KEY_ALERTS))

    @property
    def extra_state_attributes(self) -> dict:
        alerts = self.spot.get(KEY_ALERTS) or []
        worst = alerts[0] if alerts else {}
        return {
            "event": worst.get(KEY_ALERT_EVENT),
            "until": worst.get(KEY_ALERT_UNTIL),
            # 0 plain, 1 considerable, 2 destructive/observed, 3 tornado emergency or PDS.
            "escalation": worst.get(KEY_ALERT_ESCALATION),
            "count": len(alerts),
            "coverage_complete": self.spot.get(KEY_ALERTS_COMPLETE),
        }
