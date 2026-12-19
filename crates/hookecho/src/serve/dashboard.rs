//! Built-in dashboard for servers without a web root.

use super::Server;

/// The page `/` serves when there is no `--web-root`: a dashboard rather than a list of links.
///
/// Everything on it comes from the endpoints below it — the radar render, the conditions and the
/// alerts — and it refreshes itself, so a spare monitor on the wall stays current without anyone
/// touching it.
///
/// The rows are built from `/status.json` in the browser with `textContent`, never by pasting
/// JSON into HTML: a spot name is whatever the user typed into the marker dialog, and this page
/// is served from the same origin as the token'd endpoints.
///
// ponytail: one page, no framework, no build step — it is served as a string literal from the
// binary. If it ever wants charts, it wants `--web-root` and the real app instead.
pub(super) fn index(server: &Server) -> String {
    // The nearest radar to home, so the picture is of somewhere the user cares about.
    let home = server
        .spots
        .iter()
        .find(|s| s.home)
        .or_else(|| server.spots.first());
    let site = match home {
        Some(spot) => crate::geo::nearest_site_id(spot.lon, spot.lat).unwrap_or_default(),
        None => "KTLX".to_string(),
    };
    let radar_links = if !site.is_empty() && wxdata::sites::is_nexrad(&site) {
        format!(r#"<a href="/cells.json?site={site}">cells</a> · <a href="/loop.gif?site={site}">loop</a> · "#)
    } else {
        String::new()
    };
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r##"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>HookEcho</title>
<!-- No icon to serve, and without this the browser asks for /favicon.ico on every load and logs
     the 404 it gets. -->
<link rel="icon" href="data:,">
<style>
:root {{ color-scheme: dark; }}
body {{ margin:0; font:15px/1.5 system-ui,sans-serif; background:#0e1116; color:#e6edf3;
  display:grid; grid-template-columns:minmax(320px,1fr) minmax(280px,420px); gap:16px; padding:16px; }}
@media (max-width:800px) {{ body {{ grid-template-columns:1fr; }} }}
h1 {{ font-size:16px; margin:0 0 8px; font-weight:600; letter-spacing:.02em; }}
img {{ width:100%; border-radius:10px; display:block; background:#161b22; }}
img[hidden] {{ display:none; }}
.card {{ background:#161b22; border:1px solid #21262d; border-radius:10px; padding:12px; margin-bottom:12px; }}
.spot {{ font-weight:600; }}
.cond {{ color:#9aa7b4; }}
.alert {{ margin-top:6px; padding:6px 8px; border-radius:6px; background:#3d1d1d; border-left:3px solid #f85149; }}
.alert.warn {{ background:#3d3319; border-left-color:#d29922; }}
.cell {{ margin-top:6px; color:#9aa7b4; }}
footer {{ grid-column:1/-1; color:#6e7681; font-size:13px; }}
a {{ color:#58a6ff; }}
</style>
<main>
  <h1>Radar — <span id="site">{site}</span></h1>
  <img id="radar" alt="radar">
</main>
<aside>
  <h1>Conditions</h1>
  <div id="spots"><div class="card">loading…</div></div>
</aside>
<footer>
  hookecho {version} · <span id="when">—</span> ·
  <a href="/status.json">status</a> · {radar_links}<a href="/health.json">health</a> ·
  <a href="/metrics">metrics</a>
</footer>
<script>
// A token'd server is reached with `?token=`; every fetch this page makes has to carry it too.
const token = new URLSearchParams(location.search).get("token");
const q = (path, extra) => path + (path.includes("?") ? "&" : "?") +
  (token ? "token=" + encodeURIComponent(token) + "&" : "") + extra;
const site = document.getElementById("site").textContent;

function radar() {{
  if (!site) {{
    document.getElementById("radar").hidden = true;
    document.getElementById("site").textContent = "No nearby native radar — use Worldwide radar in the app";
    return;
  }}
  // The server caches a render for five minutes; the cache-buster is what stops the browser
  // holding on to it for longer than that.
  document.getElementById("radar").src = q("/snapshot.png", "site=" + site + "&size=900&t=" + Date.now());
}}

function row(s) {{
  const card = document.createElement("div");
  card.className = "card";
  const name = document.createElement("div");
  name.className = "spot";
  name.textContent = s.name;
  card.append(name);
  const bits = [];
  if (s.temp_f != null) bits.push(Math.round(s.temp_f) + "°F");
  if (s.dewpoint_f != null) bits.push("dew " + Math.round(s.dewpoint_f) + "°");
  if (s.wind_kt != null) bits.push((s.wind_dir || "") + " " + Math.round(s.wind_kt) + " kt");
  const cond = document.createElement("div");
  cond.className = "cond";
  cond.textContent = bits.length ? bits.join(" · ") : "no observations";
  card.append(cond);
  for (const a of s.alerts || []) {{
    const el = document.createElement("div");
    el.className = "alert" + (a.escalation > 0 ? "" : " warn");
    el.textContent = a.event + (a.until ? " until " + a.until : "");
    card.append(el);
  }}
  if (s.nearest_cell) {{
    const c = document.createElement("div");
    c.className = "cell";
    c.textContent = "storm " + s.nearest_cell.id + " " + Math.round(s.nearest_cell.distance_km) +
      " km at " + Math.round(s.nearest_cell.bearing_deg) + "°";
    card.append(c);
  }}
  return card;
}}

async function refresh() {{
  const box = document.getElementById("spots");
  try {{
    const r = await fetch(q("/status.json", ""));
    if (!r.ok) throw new Error(r.status + "");
    const report = await r.json();
    box.replaceChildren(...report.map(row));
    document.getElementById("when").textContent = new Date().toLocaleTimeString();
  }} catch (e) {{
    // A failed poll must not blank the last good answer — a stale reading beats an empty page.
    document.getElementById("when").textContent = "offline (" + e.message + ")";
  }}
}}

radar();
refresh();
// The answers behind these are cached for a minute and five minutes; polling faster only spends
// the browser's battery.
setInterval(refresh, 60000);
setInterval(radar, 300000);
</script>
</html>"##
    )
}
