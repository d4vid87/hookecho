# HookEcho user guide

[Open live radar](https://app.hookecho.io/) · [Control reference](INTERFACE.md) · [All documentation](README.md)

Start with [a guided Dallas replay](tour/README.md) or [set up your own workspace](tour/workspace.md). On the desktop web map, choose **Views** below the radar to move between a station, the national mosaic and linked comparisons. On a phone, tap the logo to switch layouts.

| Everyday radar | In the field | Deeper analysis |
| --- | --- | --- |
| [Find a place](#watch-a-storm-near-a-place) | [Follow a cell](#follow-a-cell-and-check-its-surroundings) | [Compare four products](#compare-four-radar-products) |
| [Check a warning](#read-warning-information) | [Draw and measure](#use-map-tools) | [Read a vertical profile](#check-how-a-storm-changes-with-height) |
| [Plan ahead](#plan-with-forecast-tools) | [Change the map](#change-the-map-and-radar-colors) | [Replay an event](#open-archived-radar) |

## Choose your workspace

For the local Presenter and Director desks and clean feed, see [Broadcast Mode](BROADCAST_MODE.md).

[Open workspace setup](https://app.hookecho.io/?setup) or follow these steps the first time you open HookEcho on a device or browser profile.

1. **Layout.** Phones start with **Midnight**. Desktop browsers and native desktop apps start with **Open sky**. For controls across the top in a browser, open the layout icon beside **HOOKECHO** and choose **Full map** after setup.
2. **Theme.** Keep **Midnight** or choose one of twelve maps with matching controls. On desktop and mobile, use **Compare to Midnight** to check the same Dallas scan against the default map.
3. **Location.** Search for an address, city, ZIP code or radar ID, use GPS, or select a saved place or station. The local radar opens and loops recent scans automatically as they load. HookEcho remembers your choices.

### Phone interfaces

Tap the **HookEcho logo ▾** at the top left of the map. Pick a layout to switch immediately. HookEcho remembers the phone layout separately from your desktop choice. [See the five layouts together](../README.md#on-your-phone) or open a screenshot below.

On a larger screen, open [workspace setup](https://app.hookecho.io/?setup) and choose **Mobile** to preview the five phone layouts. Finish setup to use the selected phone controls on that screen. To bring back your saved desktop layout, tap the **HookEcho logo ▾ → Return to desktop**.

| Layout | Try it |
| --- | --- |
| [**Midnight**](tour/phone-midnight.webp) | Tap the product name to switch from rain intensity to velocity. Drag the timeline to scrub, or tap the clock to open the archive. |
| [**Arc**](tour/phone-arc.webp) | Tap **+** to open three shortcuts. Use the two arrows on the opposite edge to move the fan to your other hand. |
| [**Beacon**](tour/phone-beacon.webp) | Choose a saved place, check its alert card and use **Radius** to adjust the area you watch. |
| [**Reel**](tour/phone-reel.webp) | Tap a time or step through scans. On live radar, switch to **Forecast** to play model hours, then tap **Radar** to return. |
| [**Tandem**](tour/phone-tandem.webp) | Compare two linked products. Swap their positions with the arrows, or tap the grid icon for four panes. Rotate the phone for a side-by-side comparison. |

Open **More → Edit shortcuts** to change the three shortcuts for this layout. Choose an existing shortcut to swap positions. **Restore layout shortcuts** returns to that layout’s defaults. In a comparison you edit the Tandem shortcuts. Use **More → Set up workspace** to change the theme or starting location.

### Touch layout

Choose **More → Touch layout** on a phone or **Shortcuts → Touch layout** on a larger screen. Phone, tablet and desktop each remember separate portrait and landscape arrangements. Rotate first to edit that orientation. **Save** keeps all three tabs, **Cancel** discards the draft and **Reset** restores the current tab before you save.

- **Radar** lets you switch to the touch dock on a larger screen. Choose a thumb side and button size, then use the arrows to reorder shortcuts. In single-pane Midnight, you can move playback above the product and put the color scale on either edge. Short screens use the compact controls.
- **Compass** lets you change the panel size, docking side and tool order. You can also open it from the sliders in Field Mode. Narrow screens use a bottom sheet. Changing placement leaves location sharing and GPS permissions alone.
- **More tools** sets the order of the phone sheet. Tools pinned to the dock are skipped when their shortcuts are visible.

In **Storm volume**, open **Display settings → Arrange controls** to move the camera controls, view and product selectors, slice tools, color scale, display panel and echo profile. Choose the scene height and **Save**. In **Split**, drag the divider or focus it and use the arrow keys. In the lightweight fallback viewer, use the toolbar arrow to move the controls between the top and bottom.

### Desktop interfaces

Press **Page Up** or **Z** to zoom in and **Page Down** or **X** to zoom out. Tap for one level around the center of the active map or hold to keep zooming. With [voice commands](voice-commands.md) enabled, hold **M**, say “zoom in” or “zoom out” and release. Add “all the way” to reach the closest or widest view. Linked panes zoom together. Use **W A S D** to pan.

Hold the **right mouse button** and drag left or right to rotate the 2D map around its center. The map stays flat. In Station console, the colored tip of the compass points north. Click the compass or select **2D** to face north again. Left-drag still pans the map.

In **Inset**, choose the product below the station code, beside the radar source and tilt. Read the units and colors on the right edge of the map. Hover or drag along the scale for an exact value. Use the timeline below the map to step, play or restart the loop.

Choose **Replay** for an archived storm or **Archive** to return to live scans. The crosshair beside these controls centers the map on your location. To change the theme, open **Settings → Layout & theme**. Choose **Keep current location** to stay in the same area.

### Customize the top bar

On larger screens, the Clearline toolbar keeps **Radar**, **National**, **Dual** and **Quad** above your shortcuts. A neon green underline marks the active view. The green Play triangle starts the loop. The red Pause bars stop it. Use the arrow at the far right to hide or show the shortcut row without changing your pins.

The default order is **Layers**, **MRMS**, **SPC**, **Places**, **Map & colors**, **Forecast**, **Settings**, **Map tools** and **Field mode**. Web radar adds **Broadcast** beside **Field mode**. Pins that don’t fit continue in **More** in your saved order. Unpinned shortcuts follow, grouped by purpose.

#### Dock radar panels

**Open sky** is the default layout in desktop browsers and native desktop apps. The map spans the window. Use the tabs below it for **Playback**, **Products**, **Station**, **Scale**, **Views** and **Tools**.

On Linux, Windows and macOS, click the diagram beside **HOOKECHO** and choose any of the ten templates below. Try **Station console** for a station and product list beside the map. Drag the dividers to resize panels. Use the header magnifier to switch views or find a tool, product or layer. The palette opens **Map & colors**. The microphone opens **Voice commands**.

In the desktop app, **Full map** opens **Inset**. Use the layout button in the header to switch back. **My workspace** opens your own desk for editing. **My dock** opens a separate personal dock for viewing. Press **E** to edit it. **Radar controls** opens toolbar customization. You can still press **T** and choose **Saved layouts** for your named layouts. Small windows combine panels in one shelf. Enlarge the window to restore the full arrangement.

In the desktop app and browser, the layout icon at the top left shows a diagram of your current template. Hover to see its name. Click the icon to open **Radar layouts**. A check marks the active template. Choose a diagram to switch immediately, or use the arrow keys and press **Enter**. Press **Escape** to close without switching.

For screenshots, choose **Previews** in the picker. In a browser, you can also choose **Shortcuts → Radar templates** from the full map. Filter by **Everyday**, **Analysis** or **Monitoring**. The magnifier opens a larger Dallas replay screenshot. Use the arrow keys to compare previews. Click a card or **Use layout** to start with your current radar.

| Template | Best for |
| --- | --- |
| Open sky | Keep a wide map with one row of tabs underneath. |
| Station console | Change stations, products and filters from the left column. |
| Warning desk | Select a warning and read its bulletin beside the map. |
| Linked radar | Compare two products at the same location with a shared timeline. |
| Case review | Step through a storm and switch between its history and events. |
| On location | Keep places and field tools within reach. Field Mode stays separate. |
| Layer stack | Manage layers on the right with the scale below them. |
| Storm column | Inspect a storm in 3D or open a profile or cross-section. |
| Point outlook | Compare guidance for a pinned location beside playback. |
| Panorama | Keep playback above a wide map and station controls on the right. |

In the browser, select **Tools** for shortcuts. The magnifier at the right end of that tab row searches all tools and products, even when **Products** is selected. When the row is unavailable, look for the magnifier in the header.

**Linked radar** opens reflectivity and radial velocity from a single radar view. It keeps existing multi-pane views intact. Pan or zoom either linked map to follow the same area. Check each pane’s time because the products can be sampled seconds apart. Use the header magnifier to switch to **Quad** or return to one map with **Radar**.

The four icons at the right of the header open **Voice commands** (microphone, **M**), **Radar palettes** (swatches), **Choose theme** (paint palette) and **Edit layout** (pencil, **E**).

On a station map, choose the red **Go to archive** in the header to pick a storm or date. During replay, **Go live** returns to the latest scan without moving the map. **Latest** stops a live loop at the newest scan. **Delayed** means the feed has not confirmed a fresh scan.

Use **Expand radar** on a single radar map to temporarily hide the panels. **Show panels** restores their sizes and tabs. Choose **Full map** in the layout picker to return to your regular radar layout for future visits. **My dock** opens your personal dock. **Shortcuts → Open saved dock** resumes the last workspace.

#### Edit a radar workspace

On a desktop app or in a desktop browser, choose the pencil (**Edit layout**) or press **E**. The current template opens in place. Try adding **Layers** beside the map first.

1. In **Panels**, search for **Layers** and select it. A check means the panel is already on the desk and can be moved.
2. Choose **Map** as the target, then **Right**. Drag the divider to resize. Turn off **Live resize** to update the map only when you release the divider.
3. Choose **Save & finish** to keep the changes. **Undo** and **Redo** step through edits. **Cancel** discards the draft.

If you switch layouts or open **Radar controls** with unsaved changes, choose **Save & leave**, **Discard & leave** or **Keep editing**. Your choice applies to both panel placement and toolbar shortcuts.

- Use **+** beside a tab to target its group. Pick a panel or individual control and choose **Tab** to group it. The radar always has its own panel.
- Drag a tab to an edge to split the view or onto a tab strip to group it. Drag an individual button out of its group to give it a tab. **×** returns that button to its group.
- Use the tab strip menu to pin a tab, float it or move it to a drawer. Click a drawer tab to open or collapse it. The corners icon maximizes a panel. **Restore panels** brings back the others.
- **Shortcuts** shows the full-map toolbar order. Drag rows or use the arrows. Hide a shortcut to keep it out of the toolbar and available in **Tools**. On the full map, press **T** to edit pins. On desktop, drag a shortcut from the list onto the workspace to dock it. In the browser you can also drag a shortcut off the full-map toolbar to float it.
- In **Workspace**, choose **Left** or **Right** to arrange panels on one side. **Restore this template** resets only this arrangement. The same section has saved layouts, map profiles, the tool library, touch controls and charts.
- In National Overview, move **National controls** and **Model playback** like other tabs. If a tab is covered, the controls stay available in the header or on the map.
- For supported map panels such as **Layers** and **Map tools**, drag the open panel’s tab or resize its divider while editing. Use the panel’s own close button to dismiss it. **Alt** + drag still adjusts full-map overlays separately.

Each template remembers its own changes locally. The native app and browser keep separate copies. In the desktop app, use **Workspace → Full map · Inset** for the original floating controls. In edit mode, the grip beside a narrow tab list moves the selected tab. Phones have a separate layout. When space runs out, scroll while editing or use the stacked tabs while viewing. **Storage unavailable · session only** means changes last until you reload or close the tab.

#### Saved layouts and advanced controls

To switch layouts without editing, open **Shortcuts → Saved layouts**. Select a saved copy or choose **Midnight · Factory** to return to the original arrangement. Your station, product and replay stay in place.

In a single 2D Radar view, expand the shortcut row, close any panels, and choose **Shortcuts → Map profile**. You can also press **T** to open Customize. Save or cancel changes to pinned shortcuts first. The editor needs at least 820 × 600 points.

- Drag the station panel, color scale, playback bar or Warnings shortcut. Drag its lower-right square to resize. For precise placement, select a control and use **Move to** and **− / +**. **Alt + arrow keys** move the selected control in eight-point steps.
- **Undo**, **Redo** and **Reset item** affect layout changes. **Cancel** discards the draft. **Save as** creates a named copy. Clear **Use now** to save it for later while keeping your current layout. **Done** locks your changes and asks for a name if you started from Midnight.
- Inside the editor, choose a saved layout and press **Done** to switch. **Restore Midnight → Done** returns to the factory arrangement and keeps your saved copies.

### Arrange panes and charts

- In **Dual** or **Quad**, open **Panes → Edit splits and charts**. Choose **Rows** or **Columns**. Drag the divider or select it and press **Alt + arrow keys**. Dual has a **65/35** preset. Quad lets you adjust both inner dividers separately. A narrow window can limit how far a divider moves.
- Select a pane number and use **Swap** to trade places with the next pane. **Side scale** moves that pane’s color scale to its right edge. Use the corners icon in a pane header to focus it, then press it again to restore the grid. **Panes** also lets you link cameras and times independently.
- From **Shortcuts → Map profile**, choose **Charts → Add chart**. Follow the active pane or choose a numbered pane. Use **Pin readings** on a comparison map to sample one location across products. Without a pin the chart follows its source map’s center. If a numbered pane is missing, reopen a layout with that many panes.
- Choose **Profile**, **History** or **Section**. Drag the panel to move it and the green square to resize it. **Done** saves the starting chart, position, size and pane binding. Outside the editor, use the corners to focus or restore the chart and the chevron to collapse it.
- In **National**, choose **Edit layout** to move or resize the **National controls** and **Model playback** tabs.
- In separate chart drawers such as **Point Sounding**, **VAD wind profile** and **Cross-section**, use the sliders icon to choose a side and width. These choices last for the session.

Custom positions apply when the desktop radar has room. Other modes and panels keep their own controls. Layouts stay in this app or browser profile and are excluded from shared radar links.

[![Dallas replay in Open sky with a band of echoes northeast of the city.](tour/open-sky.webp)](tour/README.md)

*Dallas, October 20, 2019 · [Step through this archive scan](tour/README.md).*

## Watch a storm near a place

1. In Midnight, tap **More → Places**. In Inset, tap **Places**. Search for a business, U.S. town, ZIP code, or street address. Include a city and state or ZIP code with a business name or street address. Check the full match before selecting it.
2. Choose **Reflectivity** for rain intensity or **Radial velocity** for motion toward or away from the radar. A mint sweep marks the active station. Tap a nearby mast or the station code beside the scan time to switch stations.
3. Check the upper-left card for the station, time and age of the scan on screen. On NEXRAD, **Level II** or **Level III** identifies its source. During replay the date replaces the age. If you see **Loading** followed by a station code, the previous station’s scan may still be on screen.
4. Tap a saved place to center the map. Reopen **Places** to see its warning coverage. Active warnings also appear on the map. Live local radar selects the nearest available NEXRAD site. During replay, the map moves while the station and scan time stay the same.

Street addresses are approximate. If you see **Did you mean?**, check the spelling and select the suggestion to view it before saving. Verify the marker on the map before checking warning coverage.

On larger screens, tap the station clock to choose a replay date. Use the arrows to step through scans, the center button to play or pause and the circular arrow to restart the loop. The station panel and the timeline share one playhead. In compact windows, use the timeline for playback.

The station clock describes the scan on screen. **Loop 3 of 6** means the third of six scans is showing. **Buffering** means the next frame is pending. **Delayed** means radar updates need attention. Check the separate MRMS time when the mosaic is on. Warning updates have their own status.

On **Reflectivity**, select the **dBZ** value beside tilt to adjust the display filter. In Midnight, tap the station. A 16 dBZ cutoff hides a 12 dBZ return and keeps a 20 dBZ return. The line on the right-hand scale marks the cutoff.

For wider coverage beyond the selected radar station, turn on **MRMS**. A blank radar image cannot establish that the area is safe.

On desktop, hold **Shift** and drag from one corner of an area to the opposite corner. Release to fit the box in the map, or press **Escape** to cancel. The default map pans and zooms within the North American region.

After you choose a location in setup, live radar starts playing automatically. Tap **Pause** (two bars) to stop the loop, even while it buffers. Tap **Play** (the triangle) to resume or start an archived replay.

By default, live radar loops up to six frames at 10 frames per second, with a two-second hold on the newest scan.

Open **More → Controls** in Midnight or **Settings** in Inset. Tap **−** or **+** beside **Loop length** to choose how many recent scans to replay. Adjust **Speed** in frames per second. You can also tap either number and type a value. The available scans and device memory can limit the loop.

Under **Settings → Playback**, you can switch to a 15, 30 or 60 minute window or change the pause on the newest scan.

## Save and edit places

1. Open **Places** and choose **Use my location** or **Save** beside a search result. To save a point on the map, center it first, then choose **Places → Pin map center**.
2. Choose **Home**, **Work**, **Custom**, **Car**, or **Favorite**. Keep the 20-mile watch radius, choose another preset or enter a distance, then tap **Save place**.
3. To update a saved place, tap its **Edit** pencil. Open **Advanced** for coordinates and the video URL. Tap **Save changes** when you're done.

Tap a radius preset on any saved place’s card to change just that location. The default **Tile** style draws a matching ring around each marker with a radius above zero. Open **Places → Map style** to switch to **Halo**, **Pin**, **Minimal**, or **Classic**.

## Search and arrange layers

Open **Layers → Browse** or type into the search box. Try “hail”, “river”, “lightning”, “fire”, “satellite”, “Canada” or a product code. Star a result to keep it in **Favorites**. Use the up arrow to move a favorite earlier in the list.

**Active** shows what is selected. For supported grids, check the valid time, adjust opacity and choose **Bring forward** to raise a grid within its group above or below radar. **Reset grid order** leaves favorites alone. Some products need a particular radar, zoom level, provider or time. Check the source timestamp before comparing observations with a forecast.

Canada rain and snow use ECCC composites. Choose the selected composite again to return to your radar. NEXRAD cell tracking requires a local station.

## Follow a cell and check its surroundings

In **Radar**, choose a station near the storm and open **Layers → Storm tracks**. Select a cell to check its direction and speed, peak reflectivity in dBZ, estimated hail size, echo top and vertically integrated liquid (VIL). **Follow cell** keeps it centered as new scans arrive.

Use **In view** to see detected cells inside the current map. Cells in loaded tornado or severe thunderstorm warning polygons come first, followed by proximity to the pin or map center. **Peak dBZ** lists the whole station. **My places** ranks tracks by their first estimated entry into a saved radius. A location can be inside the projected path while outside an official warning. Check **Warnings** even when no cell is listed.

Select **Compare four products** to inspect the same area across linked panes.

Open **Estimated arrivals** on a fresh track to check the time windows for saved places, towns and nearby highway crossings. Tap a stop to see where it falls. These estimates assume continued motion. Compare them with the [official bulletin](#read-warning-information).

| In Layers | What to try |
| --- | --- |
| **Surface obs** | Choose **Station plots** to compare wind barbs across a boundary. Tap a station for temperature, dew point, pressure, wind, report time and the original METAR. |
| **Satellite** | Blend GOES **Visible** imagery in daylight, **Infrared** for cloud-top temperatures or **Water vapor** for mid-level moisture. Adjust opacity or choose **Satellite only** to isolate the clouds. |
| **Rotation signatures** | Use Level II scans. Select a letter to compare rotational velocity, sampling time and beam height. |
| **Cameras** | Open a road or weather camera, chaser report or video link saved in Places. Check when the image was captured. |
| **Models** | [Compare model forecasts](#compare-model-forecasts) of radar echoes, precipitation and temperature. |
| **Tropical** | Select an active storm and choose **Show on map**. The cone shows uncertainty in the center’s path. Check the separate wind and surge layers for coverage. |

Check the time on each layer. The three map views remember their own layer choices. In Analysis, select a pane before opening Layers.

## Compare model forecasts

On live radar, tap **Models** in Midnight or **Layers → Models** in Inset. The first time you open it, you’ll see **HRRR reflectivity** six hours into the model run. Pick the question you want to answer.

- **Where could storms form?** Choose **Reflectivity** and step through the forecast hours. HRRR, RRFS and GFS provide simulated composite radar echoes in dBZ. Euro, GEFS mean and EPS mean show estimated surface echoes in dBZ.
- **How much precipitation could fall?** Choose **Precipitation** on any of the six models. Check the time window next to the reading. For example, at +6 h HRRR shows the hour from +5 to +6, while GFS shows all six hours since the run began. The total includes frozen precipitation as its equivalent depth of water.
- **How warm could it get?** Choose **Temperature** for air temperature 2 meters above ground.

**Run** tells you when the model started. **Valid** tells you when the map applies. For example, a 6 AM run at +6 h describes noon. When switching models, compare the valid times and accumulation windows. The slider snaps to the closest supported hour. Reflectivity stays selected across all six models. The ensemble means average multiple forecasts, which can smooth out local peaks. [Check coverage and download sizes](DATA.md#models-and-forecasts).

Set a forecast hour and tap **Play loop**. The map advances through up to six steps from the same run and repeats them from memory. Near the end of a run, the loop includes earlier steps. EPS mean uses three steps to limit downloads. The displayed hour and readings stay on the last available map while the next one loads. **Partial** means a forecast hour was unavailable. The loop ends at the gap. If the very next hour is missing, the loop uses earlier hours up to your selection.

Tap **Pause** to hold the current forecast. Moving the slider, stepping with the arrows or changing models or products stops the loop. Close the panel for a larger view. Use the button on the floating scale to play or pause, or tap the scale to reopen the panel.

If you pan outside the forecast area or set opacity to zero, playback waits and stops requesting new frames. It resumes on the same run when the forecast is visible again. Tap **Pause** to keep it stopped.

Move the map or pin a point to read the forecast. **Overlay observed radar** lets you compare recent scans with the forecast. The radar player controls observations independently. **Hide layer** restores the underlying view.

Warnings stay live. Models pause during archive playback and National Overview’s forecast steps. On larger screens, Radar, National Overview and Analysis remember their choices separately. On phones, Compare keeps the local Radar layers. The forecast follows the active pane.

## Use Map tools

Open **More → Map tools** in Midnight or **Map tools** in Inset. Select the active tool again to return to panning.

- Use **Pen**, **Circle** or **Arrow** to mark a feature. Choose **Fade 15s** for temporary drawings.
- Choose **Measure** and tap two points to see the distance and direction between them.
- Choose **Track**, select 30, 60 or 90 minutes, then tap the storm’s current center and where you expect it to be at that time. The track shows your estimate.
- Choose **Identify** and tap the map for coordinates and nearby features.

## Field mode

**Compass** opens over the active radar pane. In Inset, choose **Settings → Field mode**. In Midnight, choose **More → Controls → Field mode**. On desktop, **Field Mode** is pinned by default. If you removed it, choose **Customize → + Field Mode → Done**. Click the shortcut again to close Compass.

- **Target** starts at the map center. The cyan ring marks the watch radius. The gold diamond marks the target. Use **Set pin** and tap the map to move the reference, or choose **GPS** or a saved place. **Pick target** measures any point, even without GPS. The dial shows the initial bearing from the reference relative to true north. GPS readings expire after two minutes. If a fix is unavailable, use **Set pin** or select a place. **Disconnect GPS** stops tracking.
- When scan-matched storm cells above 50 dBZ are available, Compass starts with the nearest. Choose a gold marker or **Next cell** to select another. Otherwise the radar site is a distance reference. For supported motion, compare the observed center with estimates 5, 10 or 15 minutes after the cell scan. These assume constant motion and cannot predict the arrival of rain or hazards.
- **Watch** checks loaded alert polygons against the reference and radius. Select a match for the bulletin. Check feed status and official warnings. Missing polygons or incomplete coverage can leave hazards off the list.
- **Route** lets a passenger or parked observer add stops on the map and check the first crossing of a loaded warning. Straight segments are measured locally. **Calculate road route** sends stops to your chosen OSRM server. The road estimate uses average speed and cannot establish that a trip is safe.
- **Log** records observations at the reference with the current UTC time, including during replay. Export notes as GeoJSON and recorded GPS tracks as GPX before closing the app. Disconnect GPS to stop recording.
- **Offline** caches supported maps and verifies saved tiles. On the web, pause on the scan you want and save up to six completed scans ending at that point. A successful save replaces the snapshot for that station and UTC date. Reopen it here without a connection. Live alerts require a connection.

## Studio and sharing

Open **Settings** in Inset or **More → Controls** in Midnight, then choose **Studio**. Save a PNG or export a radar loop as a GIF or video. Video support depends on the installed encoder or browser. Wide and vertical loop formats fit the whole map. Match the window to the intended output to minimize padding. Turn on the station and time footer to include a channel credit.

**Follow live** opens the latest available data. Choose **Exact time** for a replay. Copy a link, embed code or scene JSON, or save an HTML page to host yourself. The page loads the viewer from app.hookecho.io and requires a connection. Links include the map center. Review visible pins and labels before sharing images. Desktop users can explicitly send a snapshot to an ntfy.sh topic.

### Desktop broadcast

Choose **Broadcast Mode** from the same controls menu for a separate desk with Preview, Program and a local clean feed. Start with the Dallas rehearsal or use **Studio → Open Broadcast Mode** to bring the selected NEXRAD station into Preview. Output starts disarmed. Choose [Edit layout](BROADCAST_MODE.md#customize-the-broadcast-desk) to swap monitors, drag panels by their title bars, resize them from a corner or reorder tools and products. Presenter and Director remember their own arrangements. Midnight remains the default. See [Broadcast Mode](BROADCAST_MODE.md) for setup and keyboard shortcuts.

For a scheduled show in the existing Studio rundown, stay in **Studio** and follow these steps.

1. Expand **OBS program and rundown**. Copy the local browser source URL into OBS and add a preview. Stage it and wait for it to become ready before taking it live. An unavailable source leaves the previous scene on air.
2. Open **Schedule & local remote** to start after a delay. Keep HookEcho and the browser source running. A start missed by a minute or more requires a manual restart. The private remote link works on this computer. Disconnect it or issue a new link to revoke access.
3. Enable the NWS card to request the live scene’s center forecast. It refreshes every 15 minutes while on air. Saved HRRR briefings retain their original run time. Exact replays exclude the live card.
4. Optionally hold the show for a fresh NWS warning overlapping a saved place or radius. The banner uses public bulletin details. It clears when coverage expires or becomes unavailable. Keep a separate official alert source available.

## Explore a live storm volume

Want to see whether a bright patch on the map continues higher up? The [full web app](https://app.hookecho.io/) combines reflectivity measurements from several antenna angles in the latest completed Level II scan.

1. In **Radar**, choose a nearby NEXRAD station and **Reflectivity** (Rain). Center the storm on the flat map and tap **3D**. For live scans and complete Level II replays, the full web app opens **Lit volume** with the entire 80 × 80 km window around the map center in view.
2. Drag to orbit and pinch or scroll to zoom. Tap an echo to inspect it. **Peak** zooms to the strongest echo and **Fit** restores the opening view. **Top** looks straight down.
3. Choose **Slice** to cut through the selection from west to east. Move **North–south position** to see how the pattern changes on either side. Raise **Minimum return** to isolate stronger echoes.
4. Open **Profile** and select a bar in **Vertical profile** to compare reflectivity, estimated beam height above the radar and the time of the measurement. Open **Source ray** for the antenna angle, range and estimated beam depth.

To use [voice commands](voice-commands.md#storm-volume-on-the-web), hold **M** or the mic beside **Split**, speak, then release. Try “show surface” in **3D**, “next scan” in a replay, or “back to map”. In **Split**, click inside the volume first. Press **Escape** to cancel a recording. After switching products, choose **Undo** within six seconds to restore the previous volume product.

On the map, open **Map tools → Draw 3D area** and drag across a storm to inspect a square 4–80 km across. On wide screens, choose **Split** and drag the divider to keep using the map beside the volume. The volume stays on the area you opened. To rotate a cross-section around a return, select it and choose **Profile → Slice through this echo**. Adjust **Swing** to rotate the cut. For a hand-drawn slice the pivot is its midpoint.

For storm-relative velocity, choose **Use cell motion** or **Use warning motion** when a matching motion estimate is available, then open the volume. Check the motion source in **Display**. Example motion is illustrative. On the velocity map, use **Map tools** to place pins A and B. Compare their separation and beam heights before interpreting the velocity difference. The rotation estimate for opposing velocities is not a measured surface wind.

Open the tilt selector to compare scan times where available. **Compare radars at map center** estimates beam heights for nearby sites. It does not account for terrain blockage.

Choose **Dallas · 2019** to start on the storm in the [Dallas analysis](https://www.youtube.com/watch?v=GWUgM0dxk7c&t=7402s). The 3D view blends nearby measurements, so small gaps can look connected. Tap an echo to see an original reading. Use **Profile** to check for missing levels. Open the sliders icon and choose **Storm view → Core** for the strongest echoes or **Light** to see weaker ones.

For a guided example, choose **Moore · 2013** from the scan list beside the station name. Choose **Draw slice** and drag a line or tap two points at least 1 km apart in the top view. Read the section from A to B. Use **Offset A–B** to move the cut sideways and **Orbit slice** to see where it falls over the storm. Missing samples remain blank in the flat slice.

Switch between **Reflectivity**, **Velocity** and **Correlation** to compare the same section. Each product remembers its threshold for that scan. Check **Source ray** for collection time and height, which can differ across products. Open the sliders icon to change lighting, palette, the ground grid or the low-level echo layer.

 **Outer shell** adds translucent echoes up to 15 dBZ below the core threshold in 3D. Select **Loop scans** once two completed scans have arrived. **Back to live** returns to the newest scan. The viewer keeps up to four volumes in memory and resets the sequence when the radar or target changes or a gap exceeds 30 minutes.

![Archived Dallas storm volume with 14 tilts over the Midnight map.](tour/volume.webp)

*KFWS, October 21, 2019 at 02:25–02:30 UTC. [Compare the full volume with a slice](tour/README.md#cut-through-the-core) and check the beam heights of their strongest returns.*

In reflectivity, each 500 m grid cell keeps its strongest measured return. Gaps can reflect missing coverage. The highest colored cell cannot tell you where the cloud ends. Check the ray times because a storm can move during the scan. [How the volume is built](DATA.md#live-storm-volumes)

**Map** returns to the tilted map. Pan to another area and tap **Volume** on the 3D toolbar to load the latest scan there. A replay with a named, complete Level II file opens that scan. Partial sweeps, linked comparisons and other map products can still use the tilted map. On a native app, use [Storm profile](#check-how-a-storm-changes-with-height) to compare heights at one point.

## Switch between 2D and the tilted map

In all ten [radar templates](#dock-radar-panels), drag the six-dot handle to move the 3D toolbar without entering the layout editor. Each template remembers its own position. Double-click the handle to reset it. With the handle focused, use the arrow keys to move it, **Shift** plus an arrow for larger steps, or **Home** to reset.

To open camera settings and profiles beside the map, choose **Edit layout → Workspace → Dock panel → Save & finish**. Closing the panel gives the space back to the radar. When you use **Expand radar**, the controls float until you choose **Show panels**.

In **Inset**, choose **3D**. If the volume opens, tap **Map** to return to the tilted map and its controls. Tap the angle (**45°** initially) to adjust **Map tilt** and **Bearing**. Tap the compass to face north while keeping your tilt. Close the panel with **×** or press **Esc** to return to the dock. You can also right-drag the map to tilt or turn, or twist two fingers to turn on a touchscreen. **2D** returns to a flat, north-up map.

For a station's **Rain** sweep, peaks start at **Flat**. Tap the angle and choose **Normal** or **High** to raise them. Switching to **2D** and back keeps your choice. **Reset** restores the 45° tilt, north-up bearing and Flat peaks on Rain.

Taller peaks mean stronger radar returns in the selected sweep. They do not measure storm altitude. Other products such as Velocity stay flat on the tilted map.

### Check how a storm changes with height

Choose **Profile** in the dock on a tilted **Rain** map at a NEXRAD station. If prompted, switch **Source** to **Level II**. Pan the map until the crosshair sits over the spot you want to sample. The peaks flatten while you inspect the point and return when you close the profile.

The profile reads the tilts available in the displayed scan. Each row pairs the measured reflectivity in dBZ with the estimated height of the beam above the radar site. Different tilts may have been collected minutes apart. The strongest reading applies only to the sampled heights. Weak returns can appear here even when filtered out on the map. **Gap** means the beam did not sample that point, **Below** means the return was below the radar threshold, and **Folded** means the range was ambiguous.

## Change the map and radar colors

Select **Themes** in the desktop toolbar or the palette icon in a docked workspace. You can also open **Map & colors → Map → Theme**. On a phone, look in **More** for **Map & colors**.

Each theme uses the same road network, highway shields and street detail at each zoom. **Midnight** starts with an OLED black map. Try **Porcelain** or **Front Page** in daylight, **Ridge** for shaded terrain, or **Orbit** for aerial imagery. The last two use USGS tiles and need coverage or a cached map. Changing themes keeps your radar product, warning colors and playback position.

To keep the controls and change just the background, pick a different map thumbnail. **Match map** restores the theme’s map.

Open **Radar palettes** using the swatches icon in any of the ten desktop templates or **Map & colors** in Inset and on phones. Your choices follow you across layouts on this device.

1. Pick **Rain** (reflectivity), **Velocity** (including storm relative), **CC** (correlation coefficient), **ZDR** (differential reflectivity), **SW** (spectrum width), **PHI** (differential phase) or **KDP** (specific differential phase). Type part of a palette name to filter the list. Choosing a tab keeps your current radar product on the map. Choose **Map** for the background, **Site** for the station marker or **Alerts** for alert polygons.
2. Tap a map thumbnail or color strip. A checkmark shows the saved choice. You can try several before tapping **Done**.
3. To reset one product, choose the first color strip in its tab. The defaults are **Ben's BR** for Rain, **SamBV** for Velocity, **Russian CC** for CC, and **WDT CU ZDR** for ZDR.

Under **Layers**, pick **MEHS** for hail, **ET** for echo tops or **VIL** for vertically integrated liquid. The colors apply whenever the corresponding layer is on. Choose **Default colors** to reset it. **NROT** and **PTDS** offer previews and .pal downloads for compatible viewers. HookEcho does not have normalized rotation or tornado debris probability grids.

The [WxTools source list](../crates/hookecho/data/colortables/wxtools/SOURCES.md) links each palette to its original page. The previous colors remain available as **Classic GRLevelX**, **ALPHA-Velo**, **NWS St. Louis CC**, and **Classic ZDR**.

Under **Map & colors → Rain**, adjust **Gate filter** to hide returns below the selected value. Station Rain starts at 16 dBZ. Choose **Off** to remove the cutoff. MRMS has a separate setting that starts off.

Open **Map & colors → Rain → Display range** to see how far the sweep extends. **Full available** shows the available station range. **Up to 230 km** clips the map without changing the scan. Actual coverage varies by product and elevation.

Under **Map & colors → CC** or **ZDR**, **Filter by reflectivity** applies to both products. **Off** keeps the original data visible. **Valid REF** requires a measured reflectivity value. **Match Rain** also applies the station gate filter when enabled. **Custom** sets an independent minimum. Filtering can hide real echoes. **Raw · No matching REF** means that the selected scan lacks a matching reflectivity sweep and the filter could not be applied.

Tap the product name to change the measurement. In **Analysis**, use the pane title. The color scale updates with your selection.

### Adjust alert polygons

Open **Map & colors → Alerts**. The default style for warnings, watches and advisories is **Veil** with **Fill opacity** set to 100%. Tap any of the eleven previews to change the style across all panes.

Use **Fade-out zoom** to choose where the shading disappears, from 4.00 to 16.00. The fade begins one zoom level earlier. By default, it starts at 6.35 and clears at 7.35. Move the slider right to keep shading as you zoom in closer, or left to clear it sooner.

You can also zoom to the detail you want, then tap **Use map** to set the cutoff there.

Outlines and any labels stay visible. Tap inside an outline to read the alert, or open **Warnings**. In Station console, look below the station name. When the Station tab is hidden, use **Warnings** in the top bar. Zoom out to bring back your saved shading.

On desktop, **Warnings** counts each live warning once, even if it covers both the map and a saved place. **None listed** means the current feed lists no warnings in those areas. A dash means a live count is unavailable. During replay, **Archive** opens the alerts for the selected scan.

While **Warnings** shows **Loading…**, alerts can appear before their county boundaries finish loading. **Partial feed** means coverage is incomplete for the map or a saved place. **Backup feed** means HookEcho is using NOAA map data. **Delayed** means the last update failed or is overdue. HookEcho retries automatically.

If you zoom in on an alert beyond your current station’s range, live Radar can suggest a closer station for the center of the map. Tap **Try** to switch stations without moving the map.

Use **Fill opacity** to adjust the shading. Set it to 0% to keep the fill transparent at every zoom. Your notification settings stay the same.

**Broadcast** shows local end times when available. To clear a crowded map, try **Corners** for compact symbols, **Index** for a numbered list, or **Halo** for glowing boundaries without labels. **Clock** shows time remaining at the displayed time. **Spotlight** dims the map outside visible warnings. Choose **Keyline**, **Inlay**, **Thread** or **Chalk** to change the borders and shading.

Your choices are saved on this device. **Reset** restores **Veil**, 100% fill opacity and a fade-out zoom of 7.35 without changing your radar palette or basemap.

### Pick a map by landmark

Choose a theme for a matching map and controls. If you only want to change the map, look for its name under **Map**.

| Theme | Map | What stands out |
| --- | --- | --- |
| **Midnight** (default) | Obsidian | Gray roads and bright labels on OLED black |
| **Blue Hour** | Nocturne | Pale blue highways on deep navy |
| **Dusk** | Dusk | Lavender roads on a plum background |
| **Porcelain** | Frost | Slate roads and dark labels on a cool, light map |
| **Graphite** | Graphite | Neutral gray streets on charcoal |
| **Tungsten** | Copper | Warm amber highways on a dark map |
| **Glacier** | Tidal | Rivers, lakes and coasts in blue-green |
| **Electric** | Electric | Violet roads on indigo |
| **Mist** | Mist | Silver-blue highways on muted blue-gray |
| **Front Page** | Newsprint | Navy highways on warm ivory |
| **Ridge** | Ridge | Roads over shaded terrain |
| **Orbit** | Orbit | Roads over aerial photography |

Zoom in for local streets. **Map** also offers **Highway Spine**, topographic maps and other backgrounds.

## Read warning information

Current warning polygons stay steady while live radar loops. Tap **Warnings**, select a warning polygon, or tap the banner for your selected place. The local banner tells you whether the place is inside the warning and shows the reported motion when available. A nearby tornado warning may show a quieter banner when the polygon is within 25 miles and the reported motion is toward the place.

**Warning details** shows the storm motion, speed, and local expiration. If a tornado warning and a severe thunderstorm warning both cover the location, the tornado warning appears first. With no motion in the bulletin, the status reads **Storm motion not reported** and the arrow is hidden. **Official bulletin** opens the complete text in the same panel. **Show on map** fits the affected area when geometry is available, and **Read aloud** speaks supported bulletins.

For a **Special Weather Statement**, look above the affected areas for the weather topic. Search **Warnings → All** for a word such as “snow” to find relevant statements. When the office supplies no subject, HookEcho uses the hazard or opening sentence if available.

**Pin inside** means the polygon covers the saved point. **Radius overlap, pin outside** means the warning reaches the circle only. Check the update age and any coverage caveat before relying on this list. In the open live viewer, a new warning overlapping any saved radius can play the eight-second EAS attention tone once. Set a place’s radius to zero for point-only coverage. Watches and advisories stay silent. Use **Controls → Settings → Warning preferences → Mute warning tone** to turn off the sound. [Notification options](https://hookecho.io/docs/alerts-and-notifications/) vary by device.

For a tornado or severe thunderstorm warning with recent motion data, a ring marks the reported storm position. The dashed line shows where the storm could move if its speed and direction hold. **+15**, **+30** and **+45** count minutes from the report. The line stops at the warning’s expiration if that comes first.

Open **Controls → Settings → Warning preferences** to shorten the default 45-minute projection or switch storm tracks off. The warning outlines stay visible.

### Leave radar on a second screen

Choose **Controls → Monitor mode** in live Radar or National Overview. The card cycles through alerts in view every ten seconds. Tap a title for details, use **Follow** to center each alert, or pan to stop following. **Exit** restores the map controls.

## Choose a radar source or elevation

On live NEXRAD radar, tap the station in Midnight and choose **Source & tilt**. In Inset, tap the source or angle next to the product name. Under **Source**, **Auto** starts with Level III and loads Level II as you zoom in. Select **Level II** or **Level III** to keep one source selected as you zoom. The status reports the source of the displayed image while a different source loads.

Under **Tilt**, tap an angle in the grid. The choices depend on the Level II product and scan. Level III in the local view supplies the base elevation. Archived radar uses the recorded Level II volume, with the published products for that scan.

## See the country or check an outlook

Tap **More → National** in Midnight or **National** on the top bar in Inset to see the MRMS mosaic, active tornado and severe thunderstorm warnings, and surface features including highs, lows, fronts, and troughs. Tap a warning to frame it on local radar or tap a radar site to open that station. On local radar, tap **More → MRMS** in Midnight or **MRMS** in Inset to show the national mosaic there.

When you enter **National Overview** from Radar or Analysis, **Live radar** opens with **Jet stream** and **Fronts & pressure** on. Open **Weather legend** to identify each front, trough and pressure center. Arrows follow the GFS wind analysis at 250 hPa. The display starts at 70 knots, with brighter lines for faster winds. Each layer shows its own analysis time. Switch either layer off to simplify the map. Forecast playback hides these controls. Returning to **Live radar** restores your choices.

Check the individual timestamps on the mosaic, surface analysis and upper winds before comparing them.

On desktop web, choose **HRRR**, **Euro**, **GFS**, **RRFS**, **GEFS** or **EPS** below the map. Reflectivity starts playing as frames load. HRRR, GFS and RRFS provide simulated composite reflectivity. Euro, GEFS and EPS show **Estimated reflectivity** in dBZ from surface rates. GEFS averages over 3 or 6 hours. Tap the product name above the map for details.

Use **Pause** to hold a frame or **All hours** to browse the full forecast. Hours count from the run time. For example, +3 h from a 9 AM run is valid at noon. Open **Model settings** for precipitation totals or temperature. Selecting a model on the playback bar starts reflectivity again. **Live radar** returns to the MRMS mosaic at the same location and zoom.

For the shorter HRRR timeline, choose **Short loop** on desktop web or **HRRR forecast** on compact controls. Choose **+3h**, **+6h**, **+9h**, **+12h** or **+18h** to stop at a forecast hour. Warnings stay live.

Tap **SPC** to turn on the current SPC convective outlook. The day menu appears beside it. Choose **Day 1**, **Day 2**, or **Day 3**. The active day has a checkmark. Tap **SPC** to turn the overlay off. Turning it back on restores the last selected day in the session. Some outlooks contain an official message and no polygons.

## Plan with Forecast tools

Tap **More → Forecast tools** in Midnight or **Forecast** on the top bar in Inset. Choose the map center, a saved place or an Analysis pin and check the coordinates. The latest guidance runs independently of radar playback. A briefing labeled **Replay** uses the selected historical time.

- **When can I head out?** Open **Local forecast → Hourly** to compare rain chances, wind and gusts. In **Plan**, set a duration and weather limits to find consecutive hours that meet them.
- **What else could affect this location?** Check **Hazard outlooks** for flood, winter, fire and tropical guidance. In **Flood**, confirm the gauge is on the river you need.
- **Is the storm changing?** Choose **Storm trends**, check the selected storm’s distance and tap **Center map**. The next-hour odds follow that storm. They cannot tell you whether it will reach a particular address.
- **How consistent is the guidance?** Open **Forecast briefing** to compare SPC outlooks or HRRR runs. Choose **Ensembles & AI** to examine the spread of model forecasts.
- **What is the environment around the storm?** Choose **Storm environment** for linked dew point, storm energy, helicity and infrared maps. Compare valid times, then **Restore radar panes**. **Atmospheric profile** opens a point sounding for the selected location.

See the [forecast tools guide](https://hookecho.io/docs/forecast-tools/) for worked examples.

## Compare four radar products

In Open sky, choose **Views → Quad**. In Midnight, tap **Compare → Four panes**. In Inset, tap **Quad** at the top. Reflectivity, radial velocity, correlation coefficient and differential reflectivity open at the same location with linked scan times. Pan or zoom any pane to move all four maps. Tap a pane’s title to read short descriptions and choose another product. Tap the corner brackets to enlarge that pane, then tap them again to restore the grid.

![Four Dallas maps with reflectivity, velocity, correlation coefficient and differential reflectivity.](tour/quad.webp)

*Compare the pane clocks. The radar can sample velocity and reflectivity seconds apart, even in a linked view.*

Choose **Dual** to see reflectivity and velocity side by side or **Quad** to compare all four products.

Hover over a point to preview readings across the panes. Hold **Alt** while hovering for details from the original scan. Tap an empty spot on the map to pin that location. To sample inside a warning, choose **Pin readings** in the top bar (**Pin** on small screens), then tap the location. Use **Play**, **Previous**, or **Next** to see how the readings change there. Tap the amber **×** at the top to clear the pin.

**Filtered** means a reading falls outside the display limits. **No data** means the product has no value at that point.

Choose an angle under **Tilt** to apply it across the panes where available. Open **Controls → Products** for Level III fields or **Controls → MRMS** for estimated hail size and rotation tracks. **Controls → Radar tools** offers cross-sections, measurements, and drawing. Tap **Radar** to return to the local map.

## Open archived radar

In Midnight, tap the clock beside the product name or choose **More → Archive**. In Inset, choose **Replay** beside **Live** in the top bar. Under **Storm archive**, choose a storm to jump straight to its station and time. Search the 12 featured events by location, hazard, radar ID or UTC date. For a different storm, select its radar station on the map first. Under **Jump to a scan**, enter the UTC date (YYYY-MM-DD) and time (HH:MM), then choose **Open [station] replay**. The nearest available scan opens paused. Press **Play** to loop recent scans from that day. These are shortcuts to historical data and require an available archive source. You can also start with a [historical radar replay](https://hookecho.io/storms/) or open a shared link for an exact radar time. Playback uses the archive scan time, and available warning polygons follow the recording. SPC shows the current operational outlook when enabled. Select **Archive** on desktop or **Go live** on a phone to return to current radar.

## If the map looks wrong

- Check the displayed station, source, and scan age first.
- Switch to **Rain** if you're looking for precipitation in the **Velocity** view.
- If a product or elevation is unavailable, try another product, elevation, or station.
- If warning coverage is unavailable or incomplete, check your local official warning source.
- If a bug persists, [open a GitHub issue](https://github.com/d4vid87/hookecho/issues). Include your device or browser, radar station, product, and time.

See the [weather data guide](DATA.md) for feeds and timestamps, or the [technical reference](technical-reference.md) for builds, integrations, and the optional full workbench.
