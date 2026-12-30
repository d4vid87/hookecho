---
title: Radar on the web
description: Choose a viewer for your screen, save a workspace in your browser or put a radar loop on a dashboard.
order: 3
---

## Pick a viewer

Use the full app if you want to drag the map between towns, revisit a historic event or look at several radar products at once. It draws the map with WebGL 2.

Open the viewer on the device where you plan to use it. Pick a station and try a few frames of playback. If you see a blank canvas or the browser keeps reloading, test the same station in Lite.

On a new desktop profile, **Open sky** puts controls beneath the map. Choose **Views** for a regional map or a linked pair. The **Edit layout** pencil lets you rearrange the controls. On a phone, [Midnight](/docs/on-your-phone/) puts shortcuts along the bottom edge. Both start with the Midnight theme.

## Older devices

[Open Lite](https://app.hookecho.io/lite/) for a simpler display that works without WebGL. Choose a NEXRAD station, one of three zoom settings and either reflectivity or velocity. The loop holds six scans. Tornado, severe thunderstorm and flash flood warnings can appear in view.

For free panning, forecast models, archived dates or linked maps, switch to the [full viewer](https://app.hookecho.io/). For a kitchen display, try the [Family Hub configuration](/docs/troubleshooting/#small-screens) first.

## Browser data

Use a town or ZIP code if you prefer to leave location access off. Check the marker before you save a place. Layout choices and places belong to this browser profile. Clearing site storage or ending a private session can remove them.

Some weather requests pass through a HookEcho proxy. The [feed directory](https://github.com/d4vid87/hookecho/blob/main/docs/DATA.md) describes the sources. To get alerts after you close a tab, check [notification options](/docs/alerts-and-notifications/#delivery) for your browser.

## Embed radar

Reserve a rectangle with enough height to read the timestamp. This example adapts to the width of a dashboard column. The embedded viewer hides surrounding controls and scales back rendering when it leaves the screen.

```html
<iframe
  title="Local weather radar"
  src="https://app.hookecho.io/?embed"
  style="display:block;width:100%;aspect-ratio:16/10;border:0"
  loading="lazy">
</iframe>
```

For a specific station or historical date, append a [location fragment](https://github.com/d4vid87/hookecho/blob/main/docs/technical-reference.md#deep-links) after `?embed`. Put the event date next to an archived frame so visitors know when it happened.
