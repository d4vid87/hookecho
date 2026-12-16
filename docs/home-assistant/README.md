# Local warning light and wall display

[Documentation](../README.md) · [MQTT](../technical-reference.md#over-mqtt)

Use a Home Assistant light and dashboard to show when an official NWS tornado or severe thunderstorm warning polygon covers your HookEcho Home marker. The lamp stays on steadily. The card shows the place, warning name, affected area, and expiration in Home Assistant's time zone. This is a supplemental cue alongside official warning channels.

1. In HookEcho desktop, save a marker at the intended location and mark it **Home**. Under **Settings → Alerts → MQTT / Home Assistant**, configure the broker and turn on **Publish local warning state**. Restart HookEcho and keep it running where it can refresh live warnings. Use one HookEcho desktop publisher for the chosen prefix.
2. Connect Home Assistant's MQTT integration to the same broker. Limit write access to `<prefix>/local_warnings` to the HookEcho publisher.
3. Copy [local-warning-package.yaml](local-warning-package.yaml) into your Home Assistant configuration folder. Change `hookecho/local_warnings` if you chose a different prefix. Replace `light.hookecho_warning_lamp` with the entity ID of the designated lamp. Choose a light configured for steady output.
4. Add the package to `configuration.yaml`, merging into your existing `homeassistant:` and `packages:` keys if present. Check the configuration and restart Home Assistant.

   ```yaml
   homeassistant:
     packages:
       hookecho_local_warning: !include local-warning-package.yaml
   ```

5. Add a Markdown card on your wall dashboard, switch its editor to YAML, and paste [local-warning-card.yaml](local-warning-card.yaml).

The package saves the selected lamp's state and settings when the first warning activates. Overlapping warnings share that saved state. When the final warning disappears in a successful check or reaches its last confirmed expiry, Home Assistant reapplies the saved light scene. A stale feed holds an already active cue until its last known expiry and labels the wall display with the last successful check. A stale or expired snapshot cannot start a new cue. Home Assistant's restored template sensor carries the saved light state across a normal restart.

The desktop normally checks every two minutes, or every four minutes on a metered connection. The card marks the feed stale after five minutes without a successful check. The package checks expiry every 15 seconds. The warning topic comes from desktop's live NWS refresh. A headless `--serve` process on its own still publishes its regular status topics.

To use the wall card alone, omit the `automation:` block from the package. To remove the package during an active cue, restore the lamp manually or wait for the automation to restore it. To stop publishing, turn off **Publish local warning state** and restart HookEcho. To remove the previous retained snapshot from the broker, publish a zero-length retained message to `<prefix>/local_warnings` using your broker's management tools or an MQTT client.
