---
title: Build a radar view
description: Choose the right scan for the job, layer observations over it and keep two maps aligned as a storm moves.
order: 6
---

## Choose a feed

In **Open sky**, select **Station** below the map. In Station console or Inset, go straight to the station card. Open **Source** on desktop or **Source & tilt** in Midnight. Pick **Auto** for a first look at a live U.S. site. It starts with a processed Level III product and can switch to Level II as you zoom in and a volume arrives.

To move to a different site, tap a mast or a dot on the map. Look for the green sweep at the selected location. Check **Scale** below the map in Open sky, on the left in Station console or use the legend at the right in Inset.

Read the source on the displayed frame. Changing a preference requests new data, so the frame on screen may still be from the previous source.

## Map display

Use **2D** to judge position against roads. Tilt the map to see an oblique view of the sweep. For a measurement through several elevations, use a [complete 3D volume](/docs/storm-analysis/#cut-a-slice) in the web app.

Select **Palettes** on desktop or **More → Map & colors** on your phone. Compare the same product against two backgrounds. Try **Highway Spine** to trace a commute or **Nocturne** to pick out towns. Select a color strip for the radar product and recheck the legend.

If a shower disappears, lower the **Rain → Gate filter** threshold. Use **Display range → Full available** to check for returns beyond a distance cutoff. Station and MRMS layers have independent filters.

Under **CC** or **ZDR**, the **Filter by reflectivity** switch affects both. **Valid REF** requires a measured return. **Match Rain** also respects your rain cutoff. Choose **Custom** for a separate threshold or **Off** to inspect the unfiltered field. A missing reference sweep can prevent the viewer from applying the rule.

## Layers

Open **Layers** and add one source at a time. Compare its observation time with the radar clock.

- **Storm tracks** lets you select a cell for peak reflectivity, estimated hail, echo top and vertically integrated liquid. **Follow cell** moves the map with it. **Estimated arrivals** projects its current motion past places, towns and highway crossings. A turn or split can change the result.
- **Rotation signatures** labels up to four areas for comparison. Select a letter and compare its time, height and speed with the preceding scan. Check the [velocity pattern](/docs/storm-analysis/#test-rotation) yourself.
- **Cameras** can provide a street-level check. Open the feed and check its last image time. A transmitter can keep reporting a position after video stops.
- **Surface obs** lets you inspect individual stations. Select **Station plots** for wind barbs or tap a station for its raw METAR report.
- **Satellite** adds visible light by day, infrared for cloud temperatures or water vapor for moisture patterns. Try **Satellite only** to isolate the imagery.
- **Tropical** opens hurricane guidance. Select a storm and choose **Show on map**. The cone follows possible center positions. Open the 34, 50 and 64 knot wind fields separately and check available surge guidance. Count hours from the advisory.

## Mark the map

With **Map tools**, measure the distance from the leading edge of a line to a town. Draw a line along that edge, then advance a frame. The gap between your sketch and the next echo shows how far it moved. Use **Identify** for the feature under a point and **Track** for a motion estimate.

In **Measure**, select the first point and move the pointer to preview distance and bearing before placing the second point. For a projected path, choose **Track**, pick 30, 60 or 90 minutes and mark the current and expected future centers. This draws your estimate. Use **Storm tracks** for automated estimates.

Select a drawing tool again to resume panning. **Fade 15s** clears temporary marks during a presentation. Keep drawings separate from official warning boundaries. Open a warning on the map to read the issuing office’s area and expiration.

## Playback

Open **Tools** in Open sky, **Settings** in Inset or **More → Controls** in Midnight. Under **Settings → Playback**, shorten the loop to focus on recent changes or lengthen it to follow a developing line. Adjust speed and the hold on the newest scan so you can recognize when the loop restarts.

Choose 15, 30 or 60 minutes for a timed loop. Changing **Loop length** with the plus or minus buttons switches to a fixed number of scans. The two modes can cover different amounts of time as the radar changes its scan strategy.

For a display you leave running, enter **Controls → Monitor mode** in live local or national radar. The clock continues to advance between scans. The alert card cycles every ten seconds. **Follow** centers successive alerts in the original search area. Pan to disengage or press **Esc** to leave.

## Regional view

Choose **National Overview** to see the MRMS mosaic across stations. Add surface analysis for fronts, or turn on **SPC** and select the appropriate outlook day from 1 through 3. Select a radar site to resume local sampling.

Open **Weather legend** to decode pressure markers and fronts. The **Jet stream** overlay traces GFS winds of at least 70 knots at 250 hPa. Arrows follow the wind and brighter segments indicate higher speeds. Check both the model time and the surface chart time.

For future hours, try HRRR, Euro or GFS under **Models**. A +3 hour frame from a 09 UTC run represents 12 UTC. Pause the loop, open **All hours** and choose a common valid time before comparing runs. **Live radar** restores the observed mosaic.

## Linked panes

Pick **Dual** for two measurements or **Quad** for four. In Midnight use **Compare**. Drag one map and check that the others move with it. Select a title to change just that pane’s product.

Try rain and velocity on the same low elevation first. Add CC and ZDR once you have a feature to follow. [Practice with an archived supercell](/docs/storm-analysis/) or switch back to **Radar** for a single map.
