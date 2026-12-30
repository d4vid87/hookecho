# Interface previews

The desktop JPEGs show the interfaces at the [Moore, Oklahoma replay](https://app.hookecho.io/#goto=KTLX,-97.458,35.383,10.85,2013-05-20T20:31:10Z). They appear in the interface gallery and layout picker only. The radar, warnings and station observations are archival. The Office marker is an example.

The matching files for Sweep, Almanac, Pulse, Dispatch, Lookout, Prism, Ascent and Original are `sweep`, `brief`, `pulse`, `dispatch`, `places`, `scope`, `column` and `current`. Use the Midnight theme, a 1392 × 960 viewport and a 600 px wide JPEG. Check the scan time and wait for the relevant panels to load before capturing.

The Mobile tab uses portrait captures of Midnight, Arc, Beacon, Reel and Tandem from the KRTX archive on December 16, 2026 at 1:37 PM PST. The web selector pairs them with the same KRTX scan in the Inset preview. Save each as a 393 px wide JPEG with its lowercase layout name. Use the Midnight theme, dismiss browser prompts and include the full phone controls.

Radar data from NOAA NEXRAD, archived warnings and METARs via Iowa Environmental Mesonet, map © OpenMapTiles and OpenStreetMap contributors.

## Console controls

`console.jpg` is the supplied control artwork, separate from the gallery previews.
The sheet uses three rows of seven 112 × 112 cells, with fixed indices in `artwork::Tile`.
The lightning strip is displayed at its original aspect ratio. The app draws
the 2D and 3D labels, station values, playback state and control hit areas.
The web build hashes and caches the sheet with the interface art.

The radar header pairs `../mark.png` with white HOOKECHO text. The web build
also caches the mark for the FlexLayout header. The old combined wordmark
is no longer included in the web build.
