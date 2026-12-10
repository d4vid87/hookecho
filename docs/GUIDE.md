# HookEcho user guide

[Open live radar](https://app.hookecho.io/) in a desktop or phone browser. The default HookEcho build also uses these controls on desktop and Android. The [interface guide](INTERFACE.md) explains where to find each control.

## Watch a storm near a place

1. Open **Controls → Find a location** to use your current location or search by U.S. street address, town, or ZIP code. If location access is blocked, select a saved place or search for one.
2. Use **Rain** for reflectivity or **Velocity** to see motion toward or away from the selected radar. Tap a station marker or open **Controls → Radar sites** to switch sites.
3. The upper-left status shows the displayed station, scan time, age, and radar source. The newest scan appears first. Play or pause with the toolbar button. Choose a loop window or frame count, set the speed, or change the hold on the newest scan under **Controls → Settings → Playback**.
4. Choose **Save** on a search result or **Save place** for the location you’re checking. Give it a name and choose **Set as Home** to display its watch radius. Select a saved place to open live radar there and check its warning coverage.

Street-address matches are approximate. Check the marker against your intended location before using it to check warning coverage.

Live scans older than 15 minutes give way to **Waiting for fresh radar** until a fresh scan arrives. Warnings and the selected location remain visible.

On desktop, hold **Shift** and drag from one corner of an area to the opposite corner. Release to fit the box in the map, or press **Escape** to cancel. The default map pans and zooms within the North American region.

The playback control is a green triangle while the loop runs and yellow pause bars when it is stopped. Its tooltip says what clicking will do.

## Change the map and radar colors

Open **Controls → Settings → Display** to select a basemap and change the **Rain intensity palette** or **Velocity palette**. Choose **Default** in either palette menu to restore its original colors. The color scale follows the active radar product and palette.

## Read warning information

Current warning polygons stay steady while live radar loops. Tap **Warnings**, select a warning polygon, or tap the banner for your selected place. The local banner tells you whether the place is inside the warning and shows the reported motion when available. A nearby tornado warning may show a quieter banner when the polygon is within 25 miles and the reported motion is toward the place.

**Warning details** shows the storm motion, speed, and local expiration. If a tornado warning and a severe thunderstorm warning both cover the location, the tornado warning appears first. With no motion in the bulletin, the status reads **Storm motion not reported** and the arrow is hidden. **Official bulletin** opens the full warning text in Map Margin. **Show on map** fits the affected area when geometry is available, and **Read aloud** speaks supported bulletins.

## Choose a radar source or elevation

Open **Controls → Settings → Radar detail** on a live NEXRAD site. **Auto** starts with Level III and loads Level II after zooming in. Select **Level II** or **Level III** to keep one source selected as you zoom. The status reports the source of the displayed image while a different source loads.

Choose **Elevation** to see the tilts available for the selected Level II product and scan. Level III in the local view supplies the base elevation. Archived radar uses the recorded Level II volume, with the published products for that scan.

## See the country or check an outlook

Open **Controls → National Overview** to see the MRMS mosaic, active tornado and severe thunderstorm warnings, and surface features including highs, lows, fronts, and troughs. Tap a warning to frame it on local radar or tap a radar site to open that station. Tap **MRMS** in the local toolbar to show the national mosaic there.

Tap **SPC** to turn on the current SPC convective outlook. The day menu appears beside it. Choose **Day 1**, **Day 2**, or **Day 3**. The active day has a checkmark. Tap **SPC** to turn the overlay off. Turning it back on restores the last selected day in the session. Some outlooks contain an official message and no polygons.

## Compare four radar products

Open **Controls → Analysis**. Reflectivity, velocity, correlation coefficient, and differential reflectivity open at the same location and use linked scan times. Pan or zoom any pane to move them all. Use the playback button to run the loop. **‹ Scan** and **Scan ›** step in either direction.

Tap a pane to select it, then open **Controls → Products** for a different Level II measurement or a Level III field. **Controls → Settings → Radar detail → Elevation** applies the selected tilt across the four panes, subject to each product's available elevations. **Controls → MRMS** offers estimated hail size and rotation tracks. Use **Controls → Radar tools** for cross-sections, radar values, measurements, and drawing. Open **Controls → Radar** to return to one map.

## Open archived radar

Start with a [historical radar replay](https://hookecho.io/storms/), or open a shared link for an exact radar time. Playback uses the archive scan time, and available warning polygons follow the recording. SPC shows the current operational outlook when enabled. Select **Go live** to return to current radar.

## If the map looks wrong

- Check the displayed station, source, and scan age first.
- Switch to **Rain** if you're looking for precipitation in the **Velocity** view.
- If a product or elevation is unavailable, try another product, elevation, or station.
- If warning coverage is unavailable or incomplete, check your local official warning source.
- If a bug persists, [open a GitHub issue](https://github.com/d4vid87/hookecho/issues). Include your device or browser, radar station, product, and time.

See the [weather data guide](DATA.md) for feeds and timestamps, or the [technical reference](technical-reference.md) for builds, integrations, and the optional full workbench.
