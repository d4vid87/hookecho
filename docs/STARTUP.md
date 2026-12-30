# HookEcho startup selector

## Entry and first paint

The [website entry](../site/src/pages/index.astro) uses an inline `location.replace` in the document head to open [the app’s setup route](https://app.hookecho.io/?setup). A visit to hookecho.io always asks how to open the radar. The selector is the first interactive screen. There is no introductory animation to dismiss and Back does not bounce through a landing page. The app origin retains the user's existing settings, saved places, location permissions and offline installation.

The redirect carries through `#scene=` and `#goto=` fragments. Existing weather dashboard, appliance and download bookmarks still reach their destinations. With JavaScript off the site shows the welcome heading, a short instruction and links to setup, downloads, the guide and GitHub.

Opening app.hookecho.io directly starts setup for a fresh profile. After setup, the same app bookmark opens the saved radar. The explicit setup route reopens the draft. Embedded radars, direct bulletins and program output keep their dedicated entry points.

[The app shell](../web/index.src.html) starts the setup import alongside the radar engine download. The Layout screen accepts selections before WebAssembly finishes. Theme and Location get their data from the engine as it becomes available. A pending choice survives that handoff. If the React entry fails to load, the existing built-in setup flow can still run. The selector has its own full-page React dialog and CSS grid. FlexLayout takes over once a template is opened.

## Screen regions and controls

1. **Header.** The full-color mark and white HOOKECHO wordmark anchor the left. The numbered progress bar is centered. A filled green square marks the current step, a check marks completed steps and a thin rule connects them. Select a completed step to go back. The neon yellow [Star on GitHub](https://github.com/d4vid87/hookecho) link sits beside Cancel, uses `target="_blank" rel="noopener noreferrer"` and leaves the draft intact. Neither action floats over the form.
2. **Welcome.** The exact heading is **Welcome to HOOKECHO**. A green prompt and block cursor frame it. A one-line introduction explains that this opens free, open-source NEXRAD radar. A small pixel cloud and yellow bolt sit to the right on wider screens. The prompt, cursor and artwork are decorative.
3. **Layout.** Desktop and Mobile form a two-button switch. The native layout menu provides direct access, with previous and next buttons for browsing. New desktop setups start with Station console. The counter includes ten templates. Returning users with a saved template see it selected. Each choice updates the description and archive preview. After setup, choose **Layouts → Full map** to use the full-map toolbar. Press **T** there to edit shortcuts. Setup preserves existing pins.
4. **Archive monitor.** **Station console** is marked **Default** above the layout picker. It puts station controls and products on the left, with playback below the map. Midnight is its default theme. All ten desktop choices show full screenshots of the KFWS Dallas replay, each with its own offline thumbnail. The monitor header carries the station, **Archive preview**, Warnings and an enlarge button. The initial caption reads **Station console / Midnight** and “Default layout with station and product controls on the left.” Mobile uses five KRTX phone captures. Enlarge opens the same screenshot in a separate dialog. Preview locations are independent of the startup location.
5. **Theme.** Choose from twelve maps with matching controls. The two-column picker previews each with the same archived KFWS scan. Midnight starts selected on a new device. **Compare to Midnight** temporarily displays the default map without changing the draft. Enlarge opens the displayed map. Radar palettes and warning colors stay independent.
6. **Mobile.** Midnight, Arc, Beacon, Reel and Tandem are phone layouts. All five support the same twelve themes. Select **Choose theme** and then **Choose location**. Back returns to the previous step.
7. **Location.** Typing filters station IDs and cities locally. Submit a city, ZIP, business or street address for the existing geocoder. Select a match, saved place or station to open radar. **Use my location** explicitly requests GPS access. Errors leave the draft open to retry. Saved setups can keep the current location and new visitors following a radar link can retain its destination. Cancel discards the draft. Choosing a valid location commits the settings and opens the radar.
8. **Footer.** Weather effects can be paused independently of setup. Guide and the bright red Download link open separately.

The desktop menu reads the [existing template catalog](../scripts/web/bundler/templates.tsx) directly. It presents Station console, Open sky, Warning desk, Linked radar, Case review, On location, Layer stack, Storm column, Point outlook and Panorama. It hands the existing ID to the workspace, preserving each template's saved edits. No docking tree is copied into setup.

## Visual system

| Role | Value | Use |
| --- | --- | --- |
| Background | `#020603` | Near-black page with a restrained green radial glow |
| Surfaces | `#060C08`, `#0B150E` | Opaque panels and inputs |
| Foreground | `#EDF5EF`, `#ACBDB0` | Headings and supporting text |
| Phosphor | `#62FF74` on `#0E2A14` | Active choice, step marker, prompt and check |
| Action | `#FFE66B` with `#0E1204` | Primary button and keyboard outline |
| Links | `#EDFF00`, `#FF4545` | GitHub button fill and Download text |
| Lines | `#294131`, `#54765C` | Decorative separators and input edges |

Use SFMono-Regular, Consolas, Liberation Mono or the system monospace fallback. No font download is needed. The welcome heading scales from 32 to 55 px on desktop, the step heading from 21 to 26 px. Body and actions use 14–15 px, labels and captions 12–13 px. Phone inputs use 16 px. The white brand uses a bold sans serif.

The main area has a 1200 px maximum width and two columns in a 0.55 to 1 ratio with an 18–34 px gap. Panel padding ranges from 18–32 px, with 12 px on the narrowest phones. Use 1 px rules, 12 px panel corners, two 20 px green corner marks and a 6 px control radius. Controls are generally 43–50 px high. The preview remains clean of weather effects.

At 900 px and below, progress moves under the brand and actions. On narrow screens the theme preview sits above the choices. The other steps put the form first. Below 600 px wide, or on touch screens under 600 px tall and 1000 px wide, the app uses its phone path. Desktop stays visible but unavailable on handsets. The header keeps the star and Cancel side by side even at 320 px. Short desktop windows use a more compact header and vertical spacing.

## Interaction and accessibility

- Hover turns the edge and text green. The primary action lightens to `#FFF197`. Pressing dims a control to 85% opacity. A layout change eases the description and preview into position over 180–190 ms with 3 px of travel. Theme selection transitions over 130 ms. Location reports progress or an actionable error.
- Selected controls have green borders, a darker green fill and pressed state. Theme choices add a check. Disabled controls use muted text and native disabled semantics. Keyboard focus uses a 2 px yellow outline with a 3 px offset.
- Tab and Shift+Tab traverse the active dialog. Use arrows in the native select, Enter or Space on buttons and Enter to search. Escape closes the enlarged preview first. In setup it backs up one step or cancels at Layout. Each step focuses its heading. Closing setup returns focus to the radar.
- The modal isolates the map from pointer input and keyboard navigation. The active step uses `aria-current="step"`. Toggle buttons expose `aria-pressed`. The preview caption is a polite live region. Search and opening progress use status messages. Coverage errors use alerts. The star link announces the new tab. Browser magnification is available during setup.
- Calculated sRGB contrast ratios on the opaque panels are 17.77:1 for primary text and 10.02:1 for secondary text. Selected green on dark green is 11.82:1. Primary button text on yellow is 15.16:1. Input borders on the control fill are 3.66:1.

## Components, CSS and weather cost

The complete [React components](../scripts/web/bundler/startup.tsx) and [stylesheet](../scripts/web/bundler/startup.css) are the implementation reference. The [Rust bridge](../crates/hookecho/src/app/lean_chrome/setup/web.rs) supplies themes, saved places and station coordinates. The [shared transaction](../crates/hookecho/src/app/lean_chrome/setup.rs) validates coverage and saves the confirmed choice.

- `mount` opens the dialog and connects the temporary form to the engine. `Startup` owns progress, draft choices, visibility and focus.
- `Preview` owns the enlarged screenshot dialog. `Location` filters stations, searches and requests GPS. Request IDs discard stale results.
- `Storm` is static pixel art. `Weather` contains one repeating rain layer and two inline SVG bolt paths. The layer is behind the controls, hidden from assistive technology and ignores pointer events.

The following CSS excerpt shows the timing. The full CSS includes the inline rain tile, scanlines and visibility rules.

```css
.su-rain { animation: su-fall 6s steps(64, end) infinite; }
@keyframes su-fall { to { transform: translateY(320px); } }
.su-weather svg { opacity: 0; animation: su-flash 18s ease-out 4s infinite; }
.su-weather svg + svg { animation-delay: 13s; }
@keyframes su-flash {
  0%, 3%, 100% { opacity: 0; }
  .65% { opacity: .15; }
}
.su[data-paused="true"] .su-weather *,
.su[data-paused="true"] h1 i { animation: none; }
@media (prefers-reduced-motion: reduce) {
  #he-setup .su * { animation: none; transition: none; }
  #he-setup .su :is(.su-weather, .su-motion) { display: none; }
}
```

The 322 × 320 px inline SVG tile repeats across one translated layer. Its position changes about 10.7 times a second. The bolts alternate every nine seconds and peak at 15% opacity for a fade lasting 540 ms in total. Only the small paths brighten. The cursor changes opacity twice per 1.8 seconds. A visibility-change listener stops the animations when the document is hidden. Reduced motion removes rain, lightning, blinking and transitions. These are CSS transform and opacity changes with no per-frame JavaScript, particle allocation, external effects assets, video, canvas or WebGL. The radar engine still renders the actual radar.

## Release checks

Run `bash scripts/web/build.sh` and serve the generated web directory. Set `HOOKECHO_BASE_URL` to the local root URL and `CHROME_BIN` to Chromium. Run the following from the repository root.

```sh
npm --prefix scripts/web/bundler run typecheck
node scripts/web/workspace-setup.mjs
node scripts/web/startup-selector.mjs
node scripts/web/workspace-themes.mjs
node scripts/web/radar-templates.mjs
node scripts/web/offline-shell.mjs --lightweight
npm --prefix site run build
npm --prefix site run test:site
npm --prefix site run test:demo
```

The theme check verifies all twelve Dallas previews and the selected map and controls. It also switches themes during a linked replay and reopens a manual map override. The offline check verifies the twelve theme thumbnails and ten layout thumbnails are cached. Full screenshots load on demand.

Publish the app bundle and its service worker before the website entry so the destination already has the selector. Verify the root and the direct app bookmark separately with fresh and returning browser profiles.
