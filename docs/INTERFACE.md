# Radar and Analyst interface

The default HookEcho viewer opens in **Radar**. The bottom toolbar shows icons above their labels. On phones, the tools sit above playback and the radar products. Open **Controls** for additional options.

![The radar map and open Controls drawer in the current browser build](../site/public/shots/hookecho-radar-controls.webp)

| Control | What it does |
| --- | --- |
| **Radar**, **National Overview**, **Analysis** in Controls | Switch between the local map, national MRMS with surface analysis, and linked four-pane storm analysis. |
| **Radar sites** | Find a radar. You can also tap the station code beside the scan time or a station marker on the map. |
| **Places** on the bottom toolbar | Search for an address, town, or ZIP code, use your location, or manage saved places. **Controls → Find a location** opens the same panel. |
| **Source** and **Tilt** | One button just to the right of **Controls** opens both settings. On live NEXRAD radar, select **Auto**, **Level II**, or **Level III**. Tap an available elevation in the tilt grid. |
| **Frames** and **Speed** in Controls | Adjust the live radar loop. It defaults to six frames at 10 frames per second. |
| **Settings → Playback** | Switch to a timed loop or change the two-second hold on the newest scan. |
| **2D** and **3D** above the map | Return to north-up or tilt the map. In Rain, peaks show reflectivity strength. Adjust the angle under **Settings → Display**. |
| **Map & colors** on the toolbar | Choose a background map, rain colors, velocity colors, or a station marker. |
| **Settings → Display** | Open Map & colors, adjust opacity, or reduce motion. Choose **Crisp** to see individual radar gates or **Smooth** to blend neighboring gates. |
| **Settings → Warning preferences** | Choose a storm track length of 15, 30 or 45 minutes (default), hide tracks, or mute the warning tone. |
| **Play** or **Pause** | Tap the blue triangle to start the loop. While it runs, tap the two bars to pause it. |
| **Rain**, **Velocity**, **MRMS** | Select a local product or toggle the national radar mosaic. The highlighted product is selected. |
| **SPC** and the day menu | Toggle outlooks and choose **Day 1**, **Day 2**, or **Day 3**. The checkmark identifies the selected day. |
| **Warnings** | See active warnings first, filter by alert type, or search by event, area or saved place. **Details** opens the bulletin. **Show on map** fits the warning area. |
| **Go live** | Leave archive playback at the current map position. |

Tap **Map & colors** on the toolbar or choose **Controls → Map & colors**. In **Map**, tap a thumbnail to change the background. In **Rain** or **Velocity**, tap a color strip. The checkmark shows your choice. Changes save automatically. To reset a single product, choose **Classic GRLevelX** for Rain or **Default** for Velocity. **Done** closes the picker. Use **Rain** or **Velocity** on the toolbar to change the product on the map.

The back arrow goes up one level in Settings. Press **Escape** to close the drawer.

![Loop length, playback speed, and newest-scan hold settings](../site/public/shots/hookecho-controls-playback.webp)

The selected radar has a mint sweep and a station code. Choose **Map & colors → Site** to switch between Sweep, Beacon, Focus and the original Diamond. Nearby stations appear as white masts with dark outlines. At national scale they appear as dots. Tap a mast or dot to switch stations.

Obsidian is the default map. It shows county boundaries and major Interstate and U.S. highway shields at regional zoom. Zoom in for local roads.

![SPC day picker with choices for Day 1, Day 2, and Day 3](../site/public/shots/hookecho-spc-outlook.webp)

**Analysis** starts with four linked panes for reflectivity, velocity, correlation coefficient, and differential reflectivity. Pan and zoom stay linked across the panes. Play or step scans with the shared toolbar. Open **Controls** from Analysis for the selected pane's products, estimated hail size, rotation tracks, and radar tools. Tap an angle under **Tilt** on the toolbar to change the radar elevation.

![Four linked panes in Analysis with archived KTLX radar](../site/public/shots/hookecho-analysis.webp)

In **Places**, choose **Use my location**, **Pin map center**, or **Save** beside a search result. Pick **Home**, **Work**, **Custom**, **Car**, or **Favorite**, then tap **Save place**. Tap a saved place to view it on the map.

Use the **Edit** pencil to change the name or watch radius. Choose a preset or enter a radius. **Advanced** contains the coordinates and video URL. Tap **Save changes** to finish. You can also open the forecast or remove a place from the editor. **Undo remove** restores the last removed place while the app is open.

**Places → Map style** changes the appearance of saved places. **Tile** is the default. It uses the same orange as **Pin** for the Home marker’s frame and radius ring. You can also choose **Halo**, **Minimal**, or **Classic**.

Read the [user guide](GUIDE.md) for warning, playback, and source selection workflows.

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

Select an alert in Weather Alerts or on the map to read it in Map Margin. The desktop panel sits beside the radar. The phone sheet leaves the map visible above it. Open **Official bulletin** for the source text.

The Radar Zeta playback bar's **pin** button customizes up to four shortcuts. MRMS and SPC remain the defaults. Starred products appear first in the chooser; pinned products unavailable at the current radar remain saved for other sites. The same choices appear in minimal and full playback controls.

An armed map tool has a **Done** button on desktop and phones. Drawing controls include Pen, Eraser, Undo, Redo, Clear and Export; manual storm tracks expose direction, speed, horizon and cone controls in the same compact card. Escape closes the frontmost panel before canceling the tool, and Android Back cancels an armed tool before leaving the app.

Radar appearance offers individual resets for smoothing, precision, range-folded display, blend width, sector fading and the active product's pane palette. Opacity retains its **Reset · 100%** action. These resets leave other settings and other panes alone.

**Map → Offline readiness** brings saved map coverage and browser weather replay packs together. Download a small area before disconnecting, then use **Check saved area** to verify its files. A new map download replaces the previous saved area; interrupted replacements stay incomplete. Saved weather is dated replay, not live radar or new warnings. Browser storage can be cleared by the browser. Map downloads are limited to 3,000 tiles, 50 MB and four concurrent requests.

**Storm chasers** and map beacons can open a chaser's self-published YouTube link when their source record supplies one. An optional YouTube Data API key under **Settings → Integrations** enables broadcast-status checks. Unchecked, failed or expired checks say **unknown**; a recent position alone never means the video is live. Links do not independently verify someone's identity.

### Workbench map detail and hazard polygons

On Dark Streets, the wide overview shows city names and major roads. Interstate shields appear around zoom 6, followed by local street detail as you zoom closer.

**Halo** is the default style for warnings, watches and advisories. The event color fades inward from the boundary, leaving the center clear for radar. A thin white line runs along the edge. It’s solid for warnings, dashed for watches and dotted for advisories. Tornado warnings are red. Emergencies have a double magenta outline and a label.

Adjacent or overlapping advisories share an outer boundary. Zoom in to see faint dividers between advisory types. Advisory names appear at zoom 9. Select an area at any zoom to inspect individual bulletins, or open **Warnings** to browse them.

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
