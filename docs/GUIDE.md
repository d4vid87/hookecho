# HookEcho user guide

[Open live radar](https://app.hookecho.io/) in a desktop or phone browser. The default HookEcho build also uses these controls on desktop and Android. The [interface guide](INTERFACE.md) explains where to find each control.

## Watch a storm near a place

1. Tap **Places** on the bottom toolbar. You can also choose **Controls → Find a location**. Search for a U.S. town, ZIP code, or street address. Include a city and state or ZIP code with a street address. Check the full match before selecting it.
2. Use **Rain** for reflectivity or **Velocity** for motion toward or away from the radar. The mint Sweep marks the active station. Tap a nearby mast or open **Controls → Radar sites** to switch stations.
3. The upper-left card shows the station and scan time. On NEXRAD, **Level II** or **Level III** beside the clock identifies the scan on screen, including while a new source loads.
4. Tap a saved place to center the map. Reopen **Places** to see its warning coverage. Active warnings also appear on the map. Live local radar selects the nearest available NEXRAD site. During replay, the map moves while the station and scan time stay the same.

Street addresses are approximate. If you see **Did you mean?**, check the spelling and select the suggestion to view it before saving. Verify the marker on the map before checking warning coverage.

Live scans older than 15 minutes give way to **Waiting for fresh radar** until a fresh scan arrives. Warnings and the selected location remain visible.

On desktop, hold **Shift** and drag from one corner of an area to the opposite corner. Release to fit the box in the map, or press **Escape** to cancel. The default map pans and zooms within the North American region.

Tap **Play** (the blue triangle) on the bottom toolbar to start the loop. While scans are looping, the button changes to **Pause** (two bars).

By default, live radar loops up to six frames at 10 frames per second, with a two-second hold on the newest scan.

In **Controls**, tap **−** or **+** beside **Frames** to choose how many recent scans to loop. Adjust **Speed** in frames per second. You can also tap either number and type a value. The available scans and device memory can limit the loop. Under **Settings → Playback**, you can switch to a 15, 30 or 60 minute window or change the pause on the newest scan.

## Save and edit places

1. Open **Places** and choose **Use my location** or **Save** beside a search result. To save a point on the map, center it first, then choose **Places → Pin map center**.
2. Choose **Home**, **Work**, **Custom**, **Car**, or **Favorite**. Pick a watch radius preset or enter a value, then tap **Save place**.
3. To update a saved place, tap its **Edit** pencil. Open **Advanced** for coordinates and the video URL. Tap **Save changes** when you're done.

The default **Tile** style frames your Home marker in orange and draws the radius ring in the same color. Open **Places → Map style** to switch to **Halo**, **Pin**, **Minimal**, or **Classic**.

## Switch between 2D and 3D

Choose **3D** at the top of the map to tilt the view. In **Rain**, taller peaks represent stronger radar returns. They do not measure storm altitude. Velocity and other products stay flat on the tilted map. In 3D, use **Controls → Settings → Display** for map tilt and bearing. Choose **2D** to return to a flat, north-up view.

## Change the map and radar colors

Tap **Map & colors** on the bottom toolbar or choose **Controls → Map & colors**.

1. Choose **Map** for the background, **Rain** for precipitation intensity, **Velocity** for motion toward or away from the radar, or **Site** for the selected station marker.
2. Tap a map thumbnail or color strip. A checkmark shows the saved choice. You can try several before tapping **Done**.
3. To reset a single product, choose **Classic GRLevelX** under **Rain** or **Default** under **Velocity**.

Use **Rain** or **Velocity** on the toolbar to switch the product shown on the map. Its color scale updates with your selection.

### Pick a map by landmark

The first six choices in **Map** use the same vector tiles. Switching among them keeps the radar scan, colors and zoom in place.

| Map | What stands out |
| --- | --- |
| **Obsidian** (default) | County and state lines on charcoal, with Interstate and U.S. highway shields at regional zoom |
| **Highway Spine** | Interstates and route shields on a dark blue background |
| **Nocturne** | Larger city and town names with dots marking their locations |
| **Copper** | Warm highway lines and major connecting roads |
| **Tidal** | Rivers, lakes and coasts in blue-green |
| **Frost** | Dark labels and white roads on a pale daytime map |

Zoom in for local streets. Scroll down in **Map** for satellite imagery, topography, and the other backgrounds.

## Read warning information

Current warning polygons stay steady while live radar loops. Tap **Warnings**, select a warning polygon, or tap the banner for your selected place. The local banner tells you whether the place is inside the warning and shows the reported motion when available. A nearby tornado warning may show a quieter banner when the polygon is within 25 miles and the reported motion is toward the place.

**Warning details** shows the storm motion, speed, and local expiration. If a tornado warning and a severe thunderstorm warning both cover the location, the tornado warning appears first. With no motion in the bulletin, the status reads **Storm motion not reported** and the arrow is hidden. **Official bulletin** opens the full warning text in Map Margin. **Show on map** fits the affected area when geometry is available, and **Read aloud** speaks supported bulletins.

For a tornado or severe thunderstorm warning with recent motion data, a ring marks the reported storm position. The dashed line shows where the storm could move if its speed and direction hold. **+15**, **+30** and **+45** count minutes from the report. The line stops at the warning’s expiration if that comes first.

Open **Controls → Settings → Warning preferences** to shorten the default 45-minute projection or switch storm tracks off. The warning outlines stay visible.

## Choose a radar source or elevation

On live NEXRAD radar, tap the combined **Source** and **Tilt** button just to the right of **Controls**. Under **Source**, **Auto** starts with Level III and loads Level II as you zoom in. Select **Level II** or **Level III** to keep one source selected as you zoom. The status reports the source of the displayed image while a different source loads.

Under **Tilt**, tap an angle in the grid. The choices depend on the Level II product and scan. Level III in the local view supplies the base elevation. Archived radar uses the recorded Level II volume, with the published products for that scan.

## See the country or check an outlook

Open **Controls → National Overview** to see the MRMS mosaic, active tornado and severe thunderstorm warnings, and surface features including highs, lows, fronts, and troughs. Tap a warning to frame it on local radar or tap a radar site to open that station. Tap **MRMS** in the local toolbar to show the national mosaic there.

Tap **SPC** to turn on the current SPC convective outlook. The day menu appears beside it. Choose **Day 1**, **Day 2**, or **Day 3**. The active day has a checkmark. Tap **SPC** to turn the overlay off. Turning it back on restores the last selected day in the session. Some outlooks contain an official message and no polygons.

## Compare four radar products

Open **Controls → Analysis**. Reflectivity, velocity, correlation coefficient, and differential reflectivity open at the same location and use linked scan times. Pan or zoom any pane to move them all. Tap **Play** to run the loop. Use **Previous** and **Next** to step through scans.

Tap a pane to select it, then open **Controls → Products** for a different Level II measurement or a Level III field. Choose an angle under **Tilt** on the toolbar to apply it across the four panes where available. **Controls → MRMS** offers estimated hail size and rotation tracks. Use **Controls → Radar tools** for cross-sections, radar values, measurements, and drawing. Open **Controls → Radar** to return to one map.

## Open archived radar

Start with a [historical radar replay](https://hookecho.io/storms/), or open a shared link for an exact radar time. Playback uses the archive scan time, and available warning polygons follow the recording. SPC shows the current operational outlook when enabled. Select **Go live** to return to current radar.

## If the map looks wrong

- Check the displayed station, source, and scan age first.
- Switch to **Rain** if you're looking for precipitation in the **Velocity** view.
- If a product or elevation is unavailable, try another product, elevation, or station.
- If warning coverage is unavailable or incomplete, check your local official warning source.
- If a bug persists, [open a GitHub issue](https://github.com/d4vid87/hookecho/issues). Include your device or browser, radar station, product, and time.

See the [weather data guide](DATA.md) for feeds and timestamps, or the [technical reference](technical-reference.md) for builds, integrations, and the optional full workbench.
