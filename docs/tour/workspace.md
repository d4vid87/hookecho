# Design your radar workspace

[Field guide](../README.md) · [Open setup](https://app.hookecho.io/?setup) · [Phone layouts](#fit-the-controls-to-your-hand)

A **layout** determines where the controls sit. A **theme** pairs the controls with a map. A **palette** assigns colors to measured values. Try changing one at a time with a replay paused so the weather stays still.

## Find a starting layout

The desktop app and browser both start with **Open sky** and the **Midnight** theme. Hover over the diagram beside **HOOKECHO** to see the current layout. Click the diagram to choose another layout. Each app remembers your choice on this device.

On Linux, Windows and macOS, drag a divider to resize a panel. In a small window, look below the map for the panel tabs. Use the magnifier in the header to find a tool or switch views. In a browser, **Previews** lets you compare screenshots before choosing.

| If you want to… | Try | What moves into reach |
| --- | --- | --- |
| Give the map the entire width | **Open sky** | A single shelf below the radar |
| Keep site and product visible | **Station console** | Station and product panels on the left |
| Read alert text beside a polygon | **Warning desk** | Bulletin, map and scan time |
| Compare motion with intensity | **Linked radar** | Two linked maps when starting from one |
| Step through a historical event | **Case review** | Playback and product controls |
| Measure while following a location | **On location** | Location and map tools |
| Compare overlays | **Layer stack** | Layer order and the selected scale |
| Examine height | **Storm column** | Elevation and section tools |
| Check guidance for one spot | **Point outlook** | Pinned location and forecast |
| Use a wide display | **Panorama** | Playback above the map with station controls alongside |

## Build a station desk

In the desktop app, choose **Station console** and press **E**. The editor opens on the left. Your changes stay on that device.

In the browser, [open the Dallas station desk](https://app.hookecho.io/?dock=station#goto=KFWS,-96.79,32.92,9.84,2019-10-21T02:25:00Z). Select **Station console** from the layout diagram if setup opened a different layout. Press **E** or select the pencil to start a draft.

![Station console in Edit layout with KFWS station, products and scale stacked on the left. The editor on the right offers panels, shortcuts and workspace settings.](editor.webp)

1. In **Panels**, find **Layers**. A check means the panel is already on the desk.
2. Set the target to **Map**, then choose **Right**. Drag the divider until the map and layer names both fit.
3. To save width, drag the new tab onto the **Products** tab strip. Use **Undo** to compare the two arrangements.
4. Select **Save & finish** to keep the result or **Cancel** to discard this draft. Later, **Workspace → Restore this template** resets just this arrangement.

On a tilted map, drag the six dots on the 3D toolbar to move it clear of the storm. Double-click the handle to reset it. Each layout remembers the position. [More editing controls](../GUIDE.md#edit-a-radar-workspace)

## Separate the map from the radar

[Open Hurricane Ian near Fort Myers](https://app.hookecho.io/?dock=focus#goto=KTBW,-82.22,26.717,7.88,2022-09-28T18:00:00Z). Leave the replay paused and select the paint palette icon, **Choose theme**. Compare the coastline and highway shields while watching the same reflectivity bands.

![Three KTBW maps from September 28, 2022 at 18:05 UTC with the same radar palette on black, daylight and aerial backgrounds.](maps.webp)

Start with **Midnight** for OLED black, **Porcelain** for a bright background or **Orbit** for aerial imagery. **Ridge** adds shaded relief. Orbit and Ridge depend on USGS coverage or cached tiles. The other eight choices are **Blue Hour**, **Dusk**, **Graphite**, **Tungsten**, **Glacier**, **Electric**, **Mist** and **Front Page**.

All twelve share road detail at a given zoom. To pair one theme’s controls with another background, select a map thumbnail in **Map & colors → Map**. Choose **Match map** to restore the pairing.

## Choose a product palette

Open the **swatches** icon beside the microphone. In the full-map interface or on a phone, use **Map & colors**.

![Dallas reflectivity with the Rain tab open. A search box and color strips sit below the minimum reflectivity filter.](palettes.webp)

1. With reflectivity on screen, open **Rain**. Search for “classic” and select **Classic GRLevelX**. Check the scale against the map.
2. Switch the panel to **Velocity**. Choose another strip, then **Done**. Select velocity on the radar to see the new colors. Storm-relative velocity shares that choice.
3. Return to **Rain** and pick the first strip to reset only reflectivity. The **Gate filter** changes which returns are visible. Leave it alone when comparing colors.

Choose separate scales for CC, ZDR, spectrum width, differential phase and KDP. Under **Layers**, try hail, echo tops or vertically integrated liquid. NROT and PTDS tables are available for preview and download only. [Palette sources and authors](../../crates/hookecho/data/colortables/wxtools/SOURCES.md)

## Fit the controls to your hand

[Open Dallas on a phone](https://app.hookecho.io/#goto=KFWS,-96.72,32.96,9.22,2019-10-21T02:25:00Z) and tap the logo. On a computer, [choose Mobile in setup](https://app.hookecho.io/?setup) to preview these controls.

![Five mobile browser layouts side by side for the October 2019 Dallas replay.](pocket.webp)

Open each full-size capture to find the control before trying it.

- [**Midnight**](phone-midnight.webp) — drag the playhead below the product scale. This is the phone default.
- [**Arc**](phone-arc.webp) — tap **+** to fan out three shortcuts. Move the fan to the opposite side for your other hand.
- [**Beacon**](phone-beacon.webp) — choose a saved place and adjust its watch radius.
- [**Reel**](phone-reel.webp) — tap a time card to compare adjacent scans.
- [**Tandem**](phone-tandem.webp) — swap the two products or rotate the phone to put them side by side.

Use **More → Edit shortcuts** to pick three tools per layout. Under **More → Touch layout**, edit portrait and landscape separately. [Touch settings](../GUIDE.md#touch-layout) · [Replay and image sources](README.md#capture-record)
