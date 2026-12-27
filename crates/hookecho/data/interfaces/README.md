# Interface previews

These JPEGs show the desktop and phone interfaces at the [Moore, Oklahoma replay](https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z). They appear in the interface gallery and layout picker only. The radar, warnings and station observations are archival. The Office marker is an example.

The matching files for Sweep, Almanac, Pulse, Dispatch, Lookout, Prism, Ascent and Original are `sweep`, `brief`, `pulse`, `dispatch`, `places`, `scope`, `column` and `current`. Use the Signal theme, a 1392 × 960 viewport and a 600 px wide JPEG. Check the scan time and wait for the relevant panels to load before capturing.

The Mobile tab uses portrait captures of Cove, Arc, Beacon, Reel and Tandem. Save each as a 393 px wide JPEG with its lowercase layout name. Use the Signal theme, dismiss browser prompts and include the full phone controls.

Radar data from NOAA NEXRAD, archived warnings and METARs via Iowa Environmental Mesonet, map © OpenMapTiles and OpenStreetMap contributors.

## Console controls

`console.jpg` is the supplied control artwork, separate from the gallery previews.
The sheet uses three rows of seven 112 × 112 cells, with fixed indices in `artwork::Tile`.
The two projection halves and the lightning strip are displayed at their original
aspect ratios. Station values, playback state and control hit areas are rendered
by the app. The web build hashes and caches this sheet with the interface art.

`wordmark.jpg`, `live.jpg` and `archive.jpg` use the same offline cache as the
sheet. Clearline keeps the wordmark at its original aspect ratio and fades its
black background into the current theme. The time control draws its own text
and icons in place of the legacy Live and Archive images.
