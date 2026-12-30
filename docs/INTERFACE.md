# HookEcho control reference

[Documentation](README.md) · [User guide](GUIDE.md) · [Forecasts](#forecasts-and-planning) · [Optional workbench](#optional-full-workbench)

## Find a control

**On a phone**, tap the logo at the top left to [switch between five interfaces](GUIDE.md#phone-interfaces). **Midnight** opens by default. Tap the station for the display filter, the cube for 3D, the crosshair for GPS or **Compare** for linked panes. **Layers** includes storm tracks, surface observations, satellite and tropical weather. **More** includes National, archive playback, forecast tools, map tools, colors and shortcut editing.

In [Midnight](shots/showcase/phone-midnight.webp), tap **Rain intensity** to switch products, **Models** for forecasts or the clock for archived scans. Open **More → Edit shortcuts** to change the three tools for this layout. **More → Set up workspace** reopens phone setup.

### Larger screens

The desktop web app starts with **Station console** and the **Midnight** theme. Choose a station or product on the left and control playback below the map. Choose **Radar palettes** in the header to change the colors for each radar product.

The **Layout map** icon beside **HOOKECHO** shows the current template. Hover to see its name, or open the icon to choose one of ten layouts. A check marks the active template. Use the arrow keys and **Enter** to switch, or choose **Previews** to compare screenshots.

The **Inset** layout uses the Clearline toolbar. Select **Radar**, **National**, **Dual** or **Quad** to change views. A neon green underline marks the active view. The green Play triangle starts the loop. The red Pause bars stop it. Hover over a control for its purpose. The GPS control sits beside the time controls. In replay, **Archive** returns to live radar. The date beside **Replay** uses the station panel’s time setting. **Warnings** shows the feed status when space allows. Use the far-right arrow to hide or show shortcuts. The product selector sits below the station code. Read the scale on the right and control playback along the bottom. In 3D, the Dock has its own controls above playback.

| Action | On the map | Keyboard |
| --- | --- | --- |
| Pan | Drag with the left mouse button. | **W A S D** |
| Zoom in or out | Use **+** or **−**, or say “zoom in” or “zoom out” with Voice. | **Page Up** or **Z** in, **Page Down** or **X** out |
| Rotate the 2D map | Right-drag left or right. Select **2D** to face north. | — |
| Rearrange shortcuts | Choose [Customize](GUIDE.md#customize-the-top-bar) at the right of the shortcut row. | **T** |

![Top bar editor with pinned tools and shortcut order controls](shots/showcase/shortcuts.webp)

The [desktop setup](https://app.hookecho.io/?setup) starts with **Station console** and **Midnight**. Use **Themes** to switch between 12 basemaps with matching controls. Choose **Keep current location** to stay in the same area. To change pinned shortcuts after setup, choose **Edit layout → Shortcuts**.

These positions assume the default pins. Look in **More** for unpinned shortcuts or pins that no longer fit the window.

| Control | What it does |
| --- | --- |
| **Radar**, **National**, **Dual**, **Quad** on the top bar | Switch between the local map, national radar and forecasts, and linked two- or four-pane storm analysis. |
| **National Overview** on desktop web | Choose HRRR, Euro, GFS, RRFS, GEFS or EPS to start a reflectivity loop. **Live radar** restores observed MRMS. Warnings stay live. |
| **National radar timeline** | Step through the past hour of radar, return to **Now**, then explore short motion estimates and hourly HRRR forecasts. |
| **Compare** in National Overview | Check the earlier three-hour HRRR forecast against radar for the latest complete hour. |
| **Layers** on the top bar | Add storm tracks, surface observations, satellite imagery, model forecasts or tropical guidance. On larger screens, Radar, National Overview and Analysis remember their switches separately. On phones, Compare shares the local Radar layers. |
| **Forecast** on the top bar | Open the local forecast, hazard outlooks, storm trends, atmospheric profile, ensembles, storm environment or briefing. Tap again to close. |
| **Pin readings** in the Analysis top bar | Tap **Pin** on a small screen. Select a point on any map to compare readings across panes, including inside a warning. Tap the amber **×** to clear the pin. |
| **Fronts & pressure** and **Jet stream** in Live radar | Show or hide surface features and upper-level winds independently. Each has its own analysis time. |
| **Weather legend** in Live radar | Match the map symbols to descriptions of fronts, troughs, pressure centers and jet stream speeds. |
| **Play loop** in the HRRR short loop | Cycle through the available hours from one run. Tap **Pause** or select +3, +6, +9, +12, or +18 hours to stop. |
| **GPS crosshair** | Center the map on your device. |
| **Replay** | Search the storm archive or jump to a UTC date and time. Select **Replay** again to choose a different scan. |
| **Live** or **Archive** | **Live** means the map follows the latest station scans. Select **Archive** during replay to resume live updates. Check the scan age on the map to see when the radar last updated. |
| **Product** below the station code | In local Radar, choose Reflectivity (REF), Radial velocity (VEL), Particle similarity (CC) or Drop shape (ZDR). In Analysis, use each pane’s title. |
| **Station clock** | Open the archive to choose a date and time. |
| **Station playback** | Step back or forward, play or pause, or use the circular arrow to restart the selected loop. The timeline below the map follows the same scan. |
| **Station code** beside the scan time | Search for a radar or tap a station marker on the map. |
| **dBZ** scale on the station card | On Reflectivity, tap the scale to open **Map & colors → Rain**. Stripes show the range below the station cutoff. When MRMS is on, the scale still opens the station setting. Switch to **MRMS** in the same menu to adjust the mosaic separately. |
| **Places** | Search for a business, address, town or ZIP code, use your location, or manage saved places. |
| **Source** and **Tilt** in the station card | Either control opens both settings. On live NEXRAD radar, select **Auto**, **Level II**, or **Level III**. Tap an available elevation in the tilt grid. |
| **Settings** on the shortcut row | Open Controls to adjust **Loop length** and **Speed**. Play or pause beside the timeline or tap the status beside the station clock. The default is six frames at 10 frames per second. |
| **Settings → Monitor mode** | Cycle through alerts on live Radar or National Overview. Use **Follow** to center the map, **Temperature** for station readings and **Exit** to return. |
| **Settings → Playback** | Switch to a timed loop or change the two-second hold on the newest scan. |
| **2D** and **3D** above the map | From a flat NEXRAD Reflectivity map in the full web app, **3D** opens the [storm volume](#live-storm-volume-controls) for live and complete archived scans. **Map** returns to the tilted map. **2D** faces north and flattens the map. |
| **Tilt** above the map in native apps | Tap the angle in the dock for tilt, bearing and reset. Optional **Intensity peaks** show echo strength on one sweep. [Profile](GUIDE.md#check-how-a-storm-changes-with-height) compares Level II reflectivity at estimated beam heights. Both tools also work on the tilted web map. |
| **Map & colors** | Choose a map, station marker, alert style, fill opacity, fade-out zoom, or colors for Rain, Velocity, CC, and ZDR. |
| **Map Tools** | Draw, measure distance and bearing, project a storm track or identify nearby landmarks. Tap **Map Tools** again to close the palette. |
| **Field Mode** | Open Compass on the active radar pane. Tap again to close it. |
| **Settings → Display** | Open Map & colors, adjust opacity, or reduce motion. Choose **Crisp** to see individual radar gates or **Smooth** to blend neighboring gates. |
| **Settings → Warning preferences** | Choose a storm track length of 15, 30 or 45 minutes (default), hide tracks, or mute the warning tone. |
| **Play** or **Pause** | Tap the triangle to start the loop. While it runs, tap the two bars to pause it. |
| **MRMS** | Toggle the national radar mosaic. The station card shows **Loading MRMS**, then the mosaic’s observation time. If loading fails, tap **Retry**. |
| **SPC** and the day menu | Toggle outlooks and choose **Day 1**, **Day 2**, or **Day 3**. The checkmark identifies the selected day. |
| **Warnings** | See active warnings first, filter by alert type, or search by event, statement topic, area or saved place. **Details** opens the bulletin. **Show on map** fits the warning area. |
| **Go live** on phones | Leave archive playback at the current map position. |

## Layers and tropical forecasts

Open **Layers** to inspect [storm tracks, rotation signatures, cameras, surface observations and satellite imagery](GUIDE.md#follow-a-cell-and-check-its-surroundings). **Map tools → Track** projects your own estimate. The dashed line on a warning uses motion from the issuing office.

Open **Layers → Models** to [compare model forecasts](GUIDE.md#compare-model-forecasts). Start with simulated HRRR reflectivity, or choose precipitation or temperature. The scale shows the selected forecast hour, valid time and a reading for your pin or map center. Use **Play loop** beside the forecast slider or the play button on the floating scale. Tap the scale to change the model or turn on **Overlay observed radar**.

Open **Layers → Tropical** to see National Hurricane Center tracks and forecast cones. Select a storm and tap **Show on map** to fit the current center and forecast points in view while keeping your radar station. Arrows show the direction of travel. The shaded cone shows uncertainty in the center's path.

The eye label shows the current wind and pressure when available. Color badges identify hurricane categories (**Cat**), tropical storms (**TS**) and tropical depressions (**TD**). **+12 h** means 12 hours after the advisory. Hover over a forecast point for its reported time and wind in knots when available. Zoom in to see more labels on a small screen.

You can also read the advisory, open the forecast discussion, choose a **34**, **50** or **64 kt** wind field or turn on **Potential storm surge** where available. Tropical starts off. Live guidance pauses during replay and HRRR forecasts.

## Map and radar appearance

Open **Palettes** in the workspace header or **Map & colors** in the main toolbar. In **Map**, tap a thumbnail to change the background. Under **Rain**, **Velocity**, **CC**, **ZDR**, **SW**, **PHI** or **KDP**, search by name and tap a color strip. A checkmark shows the saved choice. Open **Layers** for [hail, echo tops and vertically integrated liquid](GUIDE.md#change-the-map-and-radar-colors). **Done** closes the picker. Change the product below the station code.

In **Analysis**, **CC** changes the Particle similarity colors and **ZDR** changes the Drop shape colors. To reset one product, select **Ben's BR** for Rain, **SamBV** for Velocity, **Russian CC** for CC, or **WDT CU ZDR** for ZDR.

The back arrow goes up one level in Settings. Press **Escape** to close the drawer.

![Controls drawer with radar loop settings and access to Layout and theme](shots/showcase/controls.webp)

In **Map & colors → Alerts**, choose one of eleven styles for warnings, watches and advisories. **Fill opacity** controls the shading strength. **Fade-out zoom** sets the zoom level where shading disappears, from 4.00 to 16.00. **Reset** restores **Veil** with 100% fill opacity and a fade-out zoom of 7.35. These settings affect the map only.

The selected radar has a mint sweep and a station code. Choose **Map & colors → Site** to switch between Sweep, Beacon, Focus and the original Diamond. Nearby stations appear as white masts with dark outlines. At national scale they appear as dots. Tap a mast or dot to switch stations.

Obsidian is the default map. At zoom 6, interstates appear in pale blue and major U.S. highways in gray. Red and blue shields repeat along long stretches of interstate. Zoom in for county boundaries, connecting roads, neighborhood streets and local street names.

![Map and colors options for alert polygon styles and fill](shots/showcase/colors.webp)

## Linked Analysis controls

**Analysis** opens four panes for reflectivity, velocity, correlation coefficient and differential reflectivity. Pan, zoom and playback stay linked. Check each pane’s timestamp for differences in acquisition time.

For a quick comparison from **Inset**, tap **Dual** or **Quad** above the map. Choose **Radar** to return to one map.

| Analysis control | What it does |
| --- | --- |
| Pane title | Read a short description of each product and choose one for that pane. |
| Corner brackets | Enlarge one pane or restore the four maps. |
| Hover over a map | Preview readings at the same point in all four panes. Hold **Alt** for details from the original scan. |
| Tap an empty point on a map | Pin the location while you play or step through scans. Tap the amber **×** above the maps to clear it. |
| **Pin readings** or **Pin** | Sample the next point you tap, even inside a warning or on a marker. |
| **Tilt** | Change the elevation across panes where available. |
| **Controls** | Access more products, estimated hail size, rotation tracks, and radar tools. |

**Filtered** means the value is outside the display limits. **No data** means the reading is missing at that point.

![Four linked panes in Analysis with archived KTLX radar](shots/showcase/analysis.webp)

## Live storm volume controls

In the [full web app](https://app.hookecho.io/), center a storm in live **Radar → Reflectivity** at a NEXRAD station and choose **3D**. If the map is already tilted, use **Volume** in the lower-left dock. [Follow a storm through the volume](GUIDE.md#explore-a-live-storm-volume).

| Control | What to look for |
| --- | --- |
| **3D** | **Lit volume** opens by default. Drag to orbit. Zoom with the wheel or **+** and **−**. **Height** at **1×** keeps horizontal and vertical scales equal. **2×** and **3×** stretch the display for inspection. Tap **Isosurface** to trace the filtered boundary. |
| **Top** | Look down on the highest visible sample in each column. Stronger echoes can sit underneath. |
| **Scan source** | Return to the map scan or choose Dallas, Moore, El Reno or Bridge Creek. Each historical shortcut opens one complete scan. |
| **Reflectivity / Velocity / Correlation** | Compare products on the same scan and section. Use the threshold below to show stronger returns, faster radial speeds or lower correlation. |
| **Peak / Low** | Select the strongest return, fastest radial speed or lowest correlation in the volume or slice. **Inside** means another cell blocks the view. |
| **Slice** | Cut west to east through the selected return. **North–south position** moves the section in 500 m steps. |
| **Draw slice** | Mark A and B in the top view. Move the line in parallel with **Offset A–B**. Switch between **Orbit slice** and **Flat slice** to see context or measure the section. |
| **Display settings** | Choose a reflectivity preset under **Storm view** or adjust lighting, palette, low-level echoes, grid and shell opacity. The faint footprint uses the lowest sampled cell per column up to 2 km above radar. It stays visible below the filter and cannot be picked. |
| **Minimum return** | Hide weaker cells in the volume. Dimmed bars in the profile show filtered measurements. Select one to lower the threshold to that value. |
| **Profile → Vertical profile** | Select a bar to see its value, estimated beam height above the radar and ray time in UTC. A gap marks a grid cell with no measurement. |
| **Source ray** | Inspect the original radar sample, including its elevation, azimuth, slant range, gate index and estimated beam depth. |
| **Refresh** or **Retry** | Check for a completed scan. A failed refresh can leave the last good volume on screen. Check its age. |
| **Map** or **Escape** | Return to the tilted map. Pan, then reopen **Volume** to move the 80 km window. |

![East–west slice through the archived Moore storm and the selected column’s profile](shots/showcase/volume-slice.webp)

*[Archive example](VOLUME_VALIDATION.md#interactive-archive-preview) · Moore, May 20, 2013. In this slice 3 km south of center, the strongest return is 67 dBZ at an estimated 5.75 km above the radar. Compare it with the [peak in the whole volume](GUIDE.md#explore-a-live-storm-volume).*

In live use the map can already show part of the next scan. [Read about timing and coverage](DATA.md#live-storm-volumes).

## Places and alerts

In **Places**, choose **Use my location**, **Pin map center**, or **Save** beside a search result. Pick **Home**, **Work**, **Custom**, **Car**, or **Favorite**, then tap **Save place**. Tap a saved place to view it on the map.

Every saved place has its own watch radius. Tap **20 mi**, choose another preset or enter a value on its card to update it immediately. Use the **Edit** pencil to rename the place or change its type. **Advanced** contains the coordinates and video URL. Tap **Save changes** to finish. You can also open the forecast or remove a place from the editor. **Undo remove** restores the last removed place while the app is open.

**Places → Map style** changes the appearance of saved places. **Tile** is the default. For any positive watch radius, the ring matches the marker’s color. You can also choose **Halo**, **Pin**, **Minimal**, or **Classic**.

Select a warning, watch, advisory or statement on the radar or in **Warnings**. The bulletin opens beside the radar on desktop and from the bottom on phones. It lists the times supplied by the issuer in chronological order. A bulletin can expire before the hazard ends. Open **Official bulletin** for the original text.

For a **Special Weather Statement**, the alert list and panel show the weather office’s subject above the affected areas. If the subject is missing, HookEcho looks for the hazard or opening sentence in the bulletin. **Read aloud** reads the weather before the list of areas.

A **Backup** badge means the U.S. polygons come from [NOAA’s map service](DATA.md#warnings-outlooks-and-reports). Some areas may be missing. Full bulletins and warning tones resume when the primary feed recovers. Check [weather.gov](https://www.weather.gov/) for official updates.

Where alerts overlap, use **overlapping alerts** to switch bulletins in the same panel. If you tapped a storm cell or weather station under an alert, choose it under **Layers at this point**. Close the panel with **×** or **Escape** to return to the map.

See the [user guide](GUIDE.md#read-warning-information) for the in-app warning tone, coverage at a point and coverage within a radius.

## Forecasts and planning

In **Places**, tap **Forecast** beside a saved place or a search result. For an unsaved spot, center the map and choose **Forecast → Local forecast** from the top bar. In Analysis you can pin a location first. Check the displayed location, time zone and source before comparing forecasts.

| Tab | What to look for |
| --- | --- |
| **Today** | Observed or forecast conditions, the next change, radar estimates and the peak hourly precipitation chance. Check the time beside that percentage. It applies to one hour. |
| **Hourly** | The next 24 hours, with separate wind and gust values where available. A dash indicates a missing value. |
| **Week** | Expand a period for details. Day and night forecasts can have different precipitation chances. |
| **Plan** | Select a duration and limits for temperature, gusts and precipitation. The planner checks consecutive forecast hours over the next two days. Check official warnings separately. |

On a saved place, scroll down in **Plan** to enable a personal forecast reminder. Choose one trigger per place and a lead time of 1, 3, 6 or 12 hours. The triggers are a freeze at 32°F or below, heat at 95°F or above, gusts of at least 35 mph or an hourly precipitation chance of at least 60%. Optional quiet hours run from 10 PM to 7 AM at the place. If its time zone is unknown, reminders with quiet hours enabled pause until the time zone is available.

Reminders run while the app is open and use available forecast data. Uncheck the reminder to cancel. Warning notifications have separate settings.

**Model spread** shows the range of available complete model totals. Choose **Get 24-hour precipitation odds** for National Blend percentiles and threshold probabilities where supported. Check the interval on each result. These totals include liquid equivalent from snow and ice.

## Reading the forecast maps

In **National Overview**, earlier steps use observed MRMS radar. The +15 and +30 minute projections estimate how tracked echoes might move from the last scan. The HRRR hours count from the model run time. Read the valid times when crossing between these sources. A missing scan or an untracked area cannot establish dry conditions. Warnings stay on the live clock.

Use **Compare** to check an earlier HRRR forecast against radar near its valid time. The app estimates the distance between echo centers only where both maps have adequate coverage and enough echoes.

Tap **Forecast** on the top bar. Choose a saved place, the map center or an Analysis pin at the top of the drawer. Check the displayed coordinates. The guidance uses the latest data independently of radar playback, except when the briefing shows **Replay**.

- **Hazard outlooks** includes flood, winter, fire and tropical guidance. In **Flood**, select a gauge and tap the chart for the reading at that time. Check the river name because the nearest gauge may be in a different watershed.
- **Storm trends** starts with the nearest tracked storm. Check the distance and direction or choose **Center map**. The chart shows how the next-hour odds have changed for that storm. These odds do not measure the chance of a hit at your address.
- **Atmospheric profile** opens Point Sounding. Choose HRRR or RRFS and step through forecast hours. Compare the temperature and wind profiles with available observations, then scroll to the parcel guide and indices.
- **Ensembles & AI** compares GEFS, IFS and AI-based AIFS guidance. Select the quantity, model and forecast hour. The shaded band shows the middle 80% of available members. To verify a temperature forecast, save a case before the event, reopen it afterward and look for a matching station report. One case cannot establish model skill.
- **Storm environment** links the maps for dew point, storm energy, helicity and infrared imagery. The headers show center readings until you move the pointer over a map or pin a point. Check each pane's valid time. On the CAPE scale, blue-gray includes zero. Brighter infrared shades represent colder temperatures. **No data** means the sample is unavailable. Choose **Restore radar panes** to return to the four radar products.
- **Forecast briefing** opens the Storm Prediction Center outlook for the selected location. To change the location, enter a U.S. city or ZIP code, choose **Find** and select a result. Switch between Days 1–3 to compare outlooks. The local temperature and precipitation chart always covers the next 24 hours in live mode. Choose **Compare HRRR runs here** to check arrival windows, or **Add to comparison** for each of up to five places. Replay uses the selected time, hides live hourly guidance and shows when archived guidance is unavailable.

## Optional full workbench

The following controls describe the full workbench, available in a build without the default `lightweight-viewer` Cargo feature. See [build options](technical-reference.md#optional-full-workbench). The workbench includes the December 4, 2026 Station Inspector and more layouts and overlays.

### Workbench controls

Open the map menu to inspect the selected station. Four choices lead to the controls used with that radar.

| Station Inspector | What opens |
| --- | --- |
| **Station radar** | Radar products, elevation tilts, history and playback. |
| **Compare products** | Pane and product controls for comparing the radar returns. |
| **Around this station** | Weather alerts, map overlays, custom locations, storm chasers, sensors and chase tools. |
| **Other views & tools** | Worldwide radar, national overview, analysis, notifications, display and radar settings, and help. |

**Ctrl+S** focuses global search. **Space** plays or pauses radar.

The Radar Zeta playback bar's **pin** button customizes up to four shortcuts. MRMS and SPC remain the defaults. Starred products appear first in the chooser; pinned products unavailable at the current radar remain saved for other sites. The same choices appear in minimal and full playback controls.

An armed map tool has a **Done** button on desktop and phones. Drawing controls include Pen, Eraser, Undo, Redo, Clear and Export; manual storm tracks expose direction, speed, horizon and cone controls in the same compact card. Escape closes the frontmost panel before canceling the tool, and Android Back cancels an armed tool before leaving the app.

Radar appearance offers individual resets for smoothing, precision, range-folded display, blend width, sector fading and the active product's pane palette. Opacity retains its **Reset · 100%** action. These resets leave other settings and other panes alone.

**Map → Offline readiness** brings saved map coverage and browser weather replay packs together. Download a small area before disconnecting, then use **Check saved area** to verify its files. A new map download replaces the previous saved area; interrupted replacements stay incomplete. Saved weather is dated replay, not live radar or new warnings. Browser storage can be cleared by the browser. Map downloads are limited to 3,000 tiles, 50 MB and four concurrent requests.

**Storm chasers** and map beacons can open a chaser's self-published YouTube link when their source record supplies one. An optional YouTube Data API key under **Settings → Integrations** enables broadcast-status checks. Unchecked, failed or expired checks say **unknown**; a recent position alone never means the video is live. Links do not independently verify someone's identity.

### Workbench map detail and hazard polygons

On Dark Streets, the wide overview shows city names and major roads. Interstate shields appear around zoom 6, followed by local street detail as you zoom closer.

Alert shading fades over the zoom level leading up to **Fade-out zoom**. By default, it starts fading at 6.35 and disappears at 7.35 and closer. Zoom out to restore your saved shading. Outlines and labels stay visible even at 0% fill opacity.

In **Broadcast**, warnings have solid outlines with a fine light center line. Watches have dashed outlines and advisories have dotted outlines. A light tint marks the affected area. Tornado warnings are red. Emergencies have a double magenta outline.

Each color-coded label points to its area and shows the bulletin expiration time when available. The map uses your clock setting and adds the date for times at least a day away. Zoom in to see more individual labels and faint dividers between adjacent advisories. Select an area at any zoom to inspect individual bulletins, or open **Warnings** to browse them.

SPC mesoscale discussions have a translucent lavender rim just inside the boundary, leaving the center clear for radar. Zoom in for individual labels and tropical forecast timestamps.

Radar sites remain selectable as small dots at wide zooms. A fine ring and station ID identify the selected site. Enable **Live scan boundary** to see the reach of its loaded scan in place of the focus ring.

Outline meshes are cached per pane and viewport. New feeds, camera changes, scale changes and display-density changes invalidate the cache. Offscreen rings are rejected before projecting their vertices; source polygons and hit testing retain their original detail.

### Build a workbench analysis view

1. Select **Layout → Analysis** from the playback dock. On the first entry, the current radar map becomes pane 1.
2. Use the analysis toolbar to select a preset or choose 1, 2, or 4 panes.
3. Click the pane to edit. Its label tells you which pane is active; radar product and overlay changes target it.
4. Enable **Maps** or **Time** to link pane positions or timeline selection. Open **Inspector** to view values and actual source times.
5. Select **Layout → Radar** to restore the previous single-map view. Select **Layout → Analysis** again to resume the analysis arrangement.

The app remembers each mode's site, camera, product, overlays, thresholds (including disabled thresholds), active pane, links, and selected live or archive time for the current session. It does not keep extra inactive renderers or downloads running. Save a workspace in Tools if you need the arrangement after restarting. Ordinary single-pane workspaces open in Radar; multi-pane and explicitly analyst workspaces open in Analyst. Older workspace files remain readable.

Workspaces and recovery retain each pane's storm-relative motion and raw/dealiased velocity choice. **Undo workspace action** also restores the forecast products, outlook filters and time-link settings replaced by an incoming scene link.

Choose **Compare raw / corrected velocity** from the product menu or search to open two linked NEXRAD panes, paused on the same archive scan. Each pane identifies its processing, and the product menu can change that pane to Raw, Corrected or App default. Correction uses the radar's measured Nyquist limit; missing or mixed limits leave correction unavailable rather than estimating a value from observed winds.

Displayed scan times follow the image actually painted on the map. A requested product missing from a partial scan is labeled unavailable; another measurement is never substituted under that product's label.

To send the arrangement to someone else, open **Share** or search for **Share live view** / **Share this exact time**. Both links include every visible pane, its products and layers, and camera/time links. Live opens with current data; exact-time opens paused at the displayed timestamps. The link uses the web app even when copied from desktop. Archives must still be available from their original source. Saved places, credentials, placefiles, custom palettes and user-defined radar products are not included; the Share page explains any unavailable choice.

On a phone, layout choices remain available in the compact controls and sections open in a sheet. The menu header stays fixed while content scrolls, and the pane picker lets you move between analyst panes.

For the first scan and playback controls, start with the [user guide](GUIDE.md). The [website guide](https://hookecho.io/docs/radar-and-analyst/) covers the same workflow for browser users.
