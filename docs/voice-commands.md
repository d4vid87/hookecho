# Push-to-talk on radar

Press **M** or select the microphone icon to open **Voice commands**. Download the optional English
pack once, then allow microphone access. On Android, hold again after granting permission.
Hold **M** or the mic, wait for **Listening**, speak one command, and release. Each recording
ends after five seconds. On the web you can also choose **Tap to start**, then **Stop**.

Say just the product name, like “velocity” or “reflectivity”. HookEcho switches the
active pane as soon as recognition finishes and shows what it heard. Choose **Undo**
within six seconds to restore the previous product when the same tilt is available
and you were viewing a standard radar product. Hold **M** again for a new command.

In the regular viewer, say **Radar**, **National**, **Dual**, **Quad**, **2D** or **3D**
to switch immediately. In National Overview, say “Radar” to return to the station
before issuing product or scan commands. With the map focused, use **W A S D**
to pan up, left, down and right. Hold to keep moving or combine two keys diagonally.
Press **Page Up** or **Z** to zoom in and **Page Down** or **X** to zoom out.
Tap for one level or hold to keep zooming and release to stop.
These map shortcuts stay inactive while you type in a search field.

Press Escape during recording to discard it. For commands that show a review,
choose **Apply** or **Cancel**. Changing panes or stations invalidates a pending
command. In the optional full workbench, **M** still mutes alerts and **A** uses
the configured shortcut. Use the mic button there.

| Say | Action |
| --- | --- |
| “Play radar”, “pause radar”, “next scan”, “previous scan” | Use the active station timeline. |
| “Reflectivity”, “velocity”, “storm relative velocity” | Select REF, VEL or SRV. |
| “Show correlation coefficient”, “show spectrum width” | Select CC or SW. |
| “Show Z D R”, “show K D P”, “show Phi D P” | Select differential reflectivity, specific differential phase or differential phase. |
| “Tilt up”, “tilt down”, “tilt zero point five” | Select an available elevation using the same pane rules as the tilt picker. |
| “Open station K F W S”, “open station Kilo Foxtrot Whiskey Sierra” | Look up the station in the local catalog. |
| “Radar view”, “National Overview”, “Dual view”, “Quad view” | Switch views. “Wipe” is available on Prism. |
| “Zoom in”, “zoom out” | Immediately zoom one level around the center of the active map, including National Overview. Linked panes zoom together. |
| “Zoom in all the way”, “zoom out all the way” | Zoom to the closest or widest view available in the active map. “Maximum zoom” and “minimum zoom” also work. |
| “Go to 3D mode”, “2D” | Use the same projection controls as the map. On supported single-station web scans, 3D can also open Storm volume. |
| “Open Places”, “Add place” | Open Places or start a new editable pin at the map center. |
| “Save this place as Home”, “Save pin as School” | Review the name and coordinates, then **Apply** to save the map center or a pinned reading. Pick a unique name. A label of Home leaves the designated home unchanged. |
| “Add Dallas Texas” | Fill in Places. Check the text before choosing **Search**, then save a matching result. |
| “Go to Home” | Open a unique saved place. Use “go to saved place National” if a name overlaps a view. |
| “Show warnings”, “open layers”, “open storm volume” | Open the corresponding panel or supported volume. |
| “Cancel”, “stop listening” | Discard this command when recognition finishes. |

## Storm volume on the web

Hold **M** or the mic beside **Split** in Storm volume. It uses the same English pack
and microphone permission as the map. In Split, focus the volume to use its shortcut.
Say **Back to map** to close the volume and use map commands again.

| Say | Action |
| --- | --- |
| “Top view” or “2D”, “3D”, “Slice”, “Draw a slice” | Change the volume view or start drawing a transect. Draw the line with the pointer. |
| “Velocity”, “rotation”, “storm relative velocity”, “reflectivity”, “correlation”, “Z D R”, “K D P”, “spectrum width” | Switch the volume product and offer **Undo** for six seconds. The radar map keeps its product. |
| “First scan”, “previous scan”, “next scan”, “latest scan” | Use the volume scan arrows when available. |
| “Play”, “pause” | Loop or pause two or more live volumes. Use the scan commands in an archive. |
| “Peak”, “zoom in”, “zoom out”, “fit” | Move the volume camera. |
| “Height one”, “height two times”, “height three times” | Set vertical exaggeration to 1×, 2× or 3× in 3D or Slice. |
| “Show surface”, “hide surface”, “show outer shell”, “hide outer shell” | Control the 3D isosurface or the reflectivity shell. |
| “Show profile”, “hide profile”, “show trends”, “hide trends” | Open or close the corresponding analysis panel. |
| “Split”, “expand volume” | View the map alongside the volume or restore the full volume window. |

The controls available depend on the scan, product, screen size and saved layout.
Unavailable commands leave the map alone. Press **Escape** during recording to cancel.

## Privacy and troubleshooting

TinyASR runs locally. HookEcho keeps recordings and transcripts in memory for the
interaction and sends neither to a speech service. There is no background wake word.
Voice never submits a place search automatically. Choosing **Search** shares
the query with the existing geocoding service. The app still fetches radar data normally. A blocked microphone leaves the radar unchanged.
Check the input device and site or system permission. Web capture requires HTTPS or localhost,
AudioWorklet, WebAssembly SIMD and browser storage. If a single word is missed, try
“play radar” instead of “play”. If a station ID is misheard, spell it with the phonetic
alphabet or say its full city name, such as “open station Dallas Fort Worth”. HookEcho
needs an exact, unique station match.

The 33.7 MiB English pack is independent of radar settings. Choose **Remove English pack**
on the web or **Voice pack & licenses** on native builds to delete the local files.
See [TinyASR and Silero credits](../vendor/tinyasr/UPSTREAM.md).

## Development

The web build runs `bash scripts/web/voice-build.sh` to stage the separate worker, licenses
and verified pack. Native builds download the pack on request and use CPAL for audio.
Run `cargo test --release -p hookecho-voice -- --include-ignored` after staging the pack
and `cargo test -p hookecho --lib lean_chrome::voice` for integration checks.
With the built `web/` directory served on localhost, run
`HOOKECHO_BASE_URL=http://127.0.0.1:8765/ node scripts/web/voice-commands.mjs`.
Chromium substitutes the bundled test clip for the microphone. The release check uses a
recorded KFWS sweep on the map and small synthetic grid replies in Storm volume.
To check both against the Dallas archive, serve the build with the HookEcho proxy and pass
`scripts/web/fixtures/show-storm-relative-velocity.wav` as the script argument.
For a different clip, use mono PCM with “show storm
relative velocity” in the first three seconds and silence through at least four seconds.

The synthetic [test clip](../scripts/web/fixtures/show-storm-relative-velocity.wav) was
generated with [Piper Amy](../packaging/piper/README.md) (MycroftAI,
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)), resampled to 16 kHz,
and padded with silence. The clip is for tests only and retains that license.
