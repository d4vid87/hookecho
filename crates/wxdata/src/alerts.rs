//! NWS active alerts from api.weather.gov: warnings, watches, statements, advisories.
//!
//! Each alert with a polygon becomes a [`GeoFeature`] colored by event. Zone-only alerts (no inline
//! polygon, just UGC zones — heat warnings, advisories, marine) are resolved to their zone geometry;
//! see [`fetch_active`], which joins nationwide NOAA map geometry to the active NWS bulletins.

use crate::overlay::{
    for_each_feature, polygons_of, AlertInfo, AlertTiming, FeatureKind, GeoFeature, StormMotion,
};

mod backup;
pub use backup::is_map_backup;

const ALERTS_URL: &str = "https://api.weather.gov/alerts/active";
const PRIMARY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
/// weather.gov requires a User-Agent identifying the app + a contact.
pub const USER_AGENT: &str = "hookecho (github.com/d4vid87/hookecho, davidmay87@gmail.com)";

/// Opt-in alert products. Other event types remain enabled.
pub const OPTIONAL_EVENTS: [&str; 14] = [
    "Small Craft Advisory",
    "Gale Warning",
    "Gale Watch",
    "Special Marine Warning",
    "Marine Weather Statement",
    "Hazardous Seas Warning",
    "Coastal Flood Warning",
    "Coastal Flood Advisory",
    "Rip Current Statement",
    "Beach Hazards Statement",
    "Coastal Flood Statement",
    "High Surf Advisory",
    "Flood Watch",
    "Lake Wind Advisory",
];

pub fn event_enabled(event: &str, enabled_optional: &[String]) -> bool {
    !OPTIONAL_EVENTS.contains(&event) || enabled_optional.iter().any(|enabled| enabled == event)
}

/// Normalize the two NWS identifier forms while preserving opaque identifiers from other feeds.
pub fn cap_id(id: &str) -> &str {
    id.strip_prefix("https://api.weather.gov/alerts/").unwrap_or(id)
}

fn county_code(code: &str) -> bool {
    matches!(code.as_bytes(), [state1, state2, b'C', n1, n2, n3]
        if state1.is_ascii_uppercase() && state2.is_ascii_uppercase()
        && n1.is_ascii_digit() && n2.is_ascii_digit() && n3.is_ascii_digit())
}

/// Official county name and all time zones that apply within its boundary.
#[derive(Clone)]
pub struct CountyDetails {
    pub name: String,
    pub zones: Vec<crate::tz::Tz>,
}

/// Resolve the exact county UGCs carried by an official alert.
pub async fn county_details(
    client: &reqwest::Client, codes: &[String],
) -> anyhow::Result<std::collections::BTreeMap<String, CountyDetails>> {
    let url = crate::net::fetch_url("https://api.weather.gov/zones");
    let mut names = std::collections::BTreeMap::new();
    for batch in codes.chunks(40) {
        let ids = batch.iter().filter(|id| county_code(id)).cloned().collect::<Vec<_>>().join(",");
        if ids.is_empty() { continue; }
        let body = client.get(&url).query(&[("type", "county"), ("id", ids.as_str())])
            .header("User-Agent", USER_AGENT).timeout(crate::net::FEED_TIMEOUT)
            .send().await?.error_for_status()?.text().await?;
        let response: serde_json::Value = serde_json::from_str(&body)?;
        for feature in response["features"].as_array().into_iter().flatten() {
            let props = &feature["properties"];
            if let (Some(code), Some(name)) = (props["id"].as_str(), props["name"].as_str()) {
                if batch.iter().any(|id| id == code) && !name.trim().is_empty() {
                    let zones = props["timeZone"].as_array().into_iter().flatten()
                        .filter_map(|zone| zone.as_str()?.parse().ok()).collect();
                    names.insert(code.to_owned(), CountyDetails { name: name.to_owned(), zones });
                }
            }
        }
    }
    Ok(names)
}

pub async fn point_county(client: &reqwest::Client, lon: f64, lat: f64) -> anyhow::Result<Option<String>> {
    let url = crate::net::fetch_url(&format!("https://api.weather.gov/points/{lat:.4},{lon:.4}"));
    let body = client.get(url).header("User-Agent", USER_AGENT)
        .timeout(crate::net::FEED_TIMEOUT).send().await?.error_for_status()?.text().await?;
    let body: serde_json::Value = serde_json::from_str(&body)?;
    Ok(body["properties"]["county"].as_str().and_then(|url| url.rsplit('/').next())
        .filter(|code| county_code(code)).map(str::to_owned))
}

fn references(props: &serde_json::Value) -> impl Iterator<Item = &str> {
    props["references"].as_array().into_iter().flatten().filter_map(|reference| {
        reference["identifier"].as_str().or_else(|| reference["@id"].as_str()).map(cap_id)
    })
}

fn active_message(props: &serde_json::Value) -> bool {
    let terminated = props["parameters"]["VTEC"].as_array().is_some_and(|lines| {
        !lines.is_empty() && lines.iter().all(|line| {
            line.as_str().is_some_and(|text| !text.is_empty() && text.lines().all(|line| {
                crate::vtec::Vtec::parse(line).is_some_and(|vtec| {
                    matches!(vtec.action, crate::vtec::Action::Ended | crate::vtec::Action::Upgraded)
                })
            }))
        })
    });
    props["status"].as_str().is_none_or(|status| status == "Actual")
        && !matches!(props["messageType"].as_str(), Some("Cancel" | "Ack" | "Error"))
        && !terminated
}

fn filter_events(body: &str, excluded: &[&str], national: bool) -> anyhow::Result<String> {
    let mut feed: serde_json::Value = serde_json::from_str(body)?;
    if let Some(updated) = feed.get("updated") {
        let at = chrono::DateTime::parse_from_rfc3339(updated.as_str().unwrap_or_default())?;
        anyhow::ensure!(backup::fresh(at.timestamp_millis(), chrono::Utc::now()), "NWS alert feed is stale");
    }
    let features = feed["features"].as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("NWS feed has no features array"))?;
    // A point can be clear. An empty or broken *national* payload is not evidence of an all-clear.
    // Test before filtering so a user's own exclusions cannot trigger an outage.
    if national {
        anyhow::ensure!(features.iter().any(|f| {
            let p = &f["properties"];
            p["event"].as_str().is_some_and(|s| !s.trim().is_empty())
                && p["id"].as_str().is_some_and(|s| !s.trim().is_empty())
                && active_message(p)
        }), "no active bulletins in national NWS response");
    }
    let mut replaced = std::collections::HashSet::new();
    for feature in &*features {
        let props = &feature["properties"];
        if props["status"].as_str().is_none_or(|status| status == "Actual")
            && matches!(props["messageType"].as_str(), Some("Update" | "Cancel"))
        {
            replaced.extend(references(props).map(str::to_owned));
        }
    }
    features.retain(|feature| {
        let props = &feature["properties"];
        active_message(props)
            && !props["id"].as_str().is_some_and(|id| replaced.contains(cap_id(id)))
            && !excluded.contains(&props["event"].as_str().unwrap_or(""))
    });
    Ok(serde_json::to_string(&feed)?)
}

/// Broad phenomenon group, for the toolbox filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Tornado,
    SevereThunderstorm,
    Flood,
    Winter,
    Marine,
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Tornado,
        Category::SevereThunderstorm,
        Category::Flood,
        Category::Winter,
        Category::Marine,
        Category::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Category::Tornado => "Tornado",
            Category::SevereThunderstorm => "Severe Tstm",
            Category::Flood => "Flood",
            Category::Winter => "Winter",
            Category::Marine => "Marine",
            Category::Other => "Other",
        }
    }
    pub fn index(self) -> usize {
        Category::ALL.iter().position(|c| *c == self).unwrap()
    }
}

/// Classify an event name into a phenomenon group.
pub fn category(event: &str) -> Category {
    let e = event.to_ascii_lowercase();
    if e.contains("tornado") {
        Category::Tornado
    } else if e.contains("thunderstorm") {
        Category::SevereThunderstorm
    } else if e.contains("flood") || e.contains("flash flood") {
        Category::Flood
    } else if e.contains("winter")
        || e.contains("snow")
        || e.contains("ice")
        || e.contains("blizzard")
    {
        Category::Winter
    } else if e.contains("marine")
        || e.contains("small craft")
        || e.contains("gale")
        || e.contains("surf")
    {
        Category::Marine
    } else {
        Category::Other
    }
}

/// Parse an NWS `eventMotionDescription` into a [`StormMotion`].
///
/// Format is `...`-delimited, e.g. `2023-03-31T20:30:00-00:00...storm...234DEG...52KT...3540,9012`.
/// Direction/speed are the tokens ending in `DEG`/`KT`; trailing `lat,lon` pairs are hundredths of
/// a degree with lon stored west-positive (so negated). Direction is kept *as issued* (FROM). Any
/// missing piece (no DEG, no KT, no points) makes this `None` so the caller simply doesn't draw.
pub fn parse_motion(desc: &str) -> Option<StormMotion> {
    let mut deg = None;
    let mut kt = None;
    let mut observed_at = None;
    let mut points = Vec::new();
    for tok in desc.split("...").map(str::trim).filter(|t| !t.is_empty()) {
        let up = tok.to_ascii_uppercase();
        if let Ok(at) = chrono::DateTime::parse_from_rfc3339(tok) {
            observed_at = Some(at.with_timezone(&chrono::Utc));
        } else if let Some(n) = up.strip_suffix("DEG") {
            deg = n.trim().parse::<f32>().ok().or(deg);
        } else if let Some(n) = up.strip_suffix("KT") {
            kt = n.trim().parse::<f32>().ok().or(kt);
        } else if tok.contains(',') {
            // One or more space-separated `lat,lon` centroid pairs (hundredths of a degree).
            for pair in tok.split_whitespace() {
                if let Some((a, b)) = pair.split_once(',') {
                    if let (Ok(lat), Ok(lon)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                        points.push([-(lon / 100.0), lat / 100.0]);
                    }
                }
            }
        }
    }
    let (deg, kt) = (deg?, kt?);
    if points.is_empty() {
        return None;
    }
    Some(StormMotion { observed_at, deg, kt, points })
}

/// Escalation tier for a warning: 0 plain, 1 CONSIDERABLE, 2 DESTRUCTIVE/observed-tornado,
/// 3 Tornado Emergency / PDS. Higher tiers sort to the top and trigger the emergency sound.
pub fn escalation(a: &AlertInfo) -> u8 {
    let head = format!("{} {}", a.headline, a.description).to_ascii_uppercase();
    if a.event == "Flash Flood Emergency"
        || (a.event == "Flash Flood Warning"
            && head.split_ascii_whitespace().collect::<Vec<_>>().join(" ").contains("FLASH FLOOD EMERGENCY"))
    {
        return 3;
    }
    if a.event == "Tornado Emergency" || head.contains("TORNADO EMERGENCY") || head.contains("PARTICULARLY DANGEROUS SITUATION") {
        return 3;
    }
    let threat = a
        .damage_threat
        .as_deref()
        .unwrap_or("")
        .to_ascii_uppercase();
    let observed = a
        .tornado_detection
        .as_deref()
        .map(|d| d.to_ascii_uppercase().contains("OBSERVED"))
        .unwrap_or(false);
    if threat.contains("DESTRUCTIVE") || threat.contains("CATASTROPHIC") || observed {
        return 2;
    }
    // SIGNIFICANT is the snow squall's own escalation tag — the one that sends a phone alert.
    if threat.contains("CONSIDERABLE") || threat.contains("SIGNIFICANT") {
        return 1;
    }
    0
}

/// (FeatureKind, base RGB) for an event; fill is this at low alpha, stroke at full.
pub(crate) fn event_style(event: &str) -> (FeatureKind, [u8; 3]) {
    let e = event.to_ascii_lowercase();
    let kind = if e.contains("warning") || matches!(event, "Flash Flood Emergency" | "Tornado Emergency") {
        FeatureKind::Warning
    } else if e.contains("watch") {
        FeatureKind::Watch
    } else if e.contains("advisory") {
        FeatureKind::Advisory
    } else {
        FeatureKind::Statement
    };
    let rgb = match event {
        "Tornado Warning" | "Tornado Emergency" => [255, 0, 0],
        "Severe Thunderstorm Warning" => [255, 165, 0],
        "Flash Flood Warning" | "Flash Flood Emergency" => [57, 255, 20],
        "Flood Warning" => [0, 160, 90],
        "Fire Weather Watch" | "Red Flag Warning" | "Extreme Heat Warning"
        | "Excessive Heat Warning" => [205, 133, 63],
        "Extreme Heat Watch" => [166, 94, 42],
        "Heat Advisory" => [190, 117, 66],
        "Freeze Watch" => [49, 99, 179],
        "Freeze Warning" => [0, 153, 255],
        // NWS's own color for the product. A snow squall is a short-fuse life-threatening
        // warning and used to draw in the same generic red as everything else with "warning" in
        // its name, which is the one thing it must not look like on a winter map.
        "Snow Squall Warning" => [199, 21, 133],
        "Tornado Watch" => [230, 40, 40],
        "Severe Thunderstorm Watch" => [219, 112, 147],
        "Special Weather Statement" => [255, 228, 181],
        "Flood Advisory" => [0, 180, 120],
        "Air Quality Alert" | "Air Quality Watch" => [255, 255, 255],
        _ => match kind {
            FeatureKind::Warning => [230, 60, 60],
            FeatureKind::Watch => [200, 180, 60],
            FeatureKind::Advisory => [120, 180, 200],
            _ => [180, 180, 180],
        },
    };
    (kind, rgb)
}

/// First string of `parameters[key]` (alert parameter values are arrays of strings).
fn param(props: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    props
        .get("parameters")?
        .get(key)?
        .as_array()?
        .first()?
        .as_str()
        .map(str::to_string)
}

/// Build the styling + [`AlertInfo`] + detail text for one alert's properties. `None` if it has
/// no `event`.
fn build_alert(
    props: &serde_json::Map<String, serde_json::Value>,
) -> Option<(FeatureKind, [u8; 3], String, AlertInfo)> {
    let get = |k: &str| props.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let event = get("event");
    if event.is_empty() {
        return None;
    }
    let (kind, rgb) = event_style(event);
    let detail = format!(
        "{}\n\n{}\n\nEffective: {}\nExpires: {}\nArea: {}\n\n{}\n\n{}",
        get("headline"),
        event,
        get("effective"),
        get("expires"),
        get("areaDesc"),
        get("description"),
        get("instruction"),
    );
    let max_hail_in = param(props, "maxHailSize").and_then(|s| s.trim().parse::<f32>().ok());
    let timestamp = |key| {
        chrono::DateTime::parse_from_rfc3339(get(key))
            .ok()
            .map(|time| time.with_timezone(&chrono::Utc))
    };
    let timing = AlertTiming {
        onset: timestamp("onset"),
        ends: timestamp("ends"),
        expires: timestamp("expires"),
    };
    let alert = AlertInfo {
        id: get("id").to_string(),
        event: event.to_string(),
        headline: get("headline").to_string(),
        statement_headline: if event.eq_ignore_ascii_case("Special Weather Statement") {
            param(props, "NWSheadline").filter(|s| !s.trim().is_empty())
        } else {
            None
        },
        area: get("areaDesc").to_string(),
        description: get("description").to_string(),
        instruction: get("instruction").to_string(),
        provenance: Some(crate::overlay::AlertProvenance::new("NWS alert", get("senderName"))),
        sent_at: timestamp("sent"),
        expires: [timing.expires, timing.ends].into_iter().flatten().min(),
        timing: (timing != AlertTiming::default()).then_some(timing),
        max_hail_in,
        max_wind: param(props, "maxWindGust"),
        tornado_detection: param(props, "tornadoDetection"),
        damage_threat: param(props, "thunderstormDamageThreat")
            .or_else(|| param(props, "tornadoDamageThreat"))
            .or_else(|| param(props, "flashFloodDamageThreat"))
            // A snow squall's tag rides in the same field: it is the same kind of statement about
            // the same kind of warning, and everything downstream already reads this one.
            .or_else(|| param(props, "snowSquallImpact")),
        // A single CAP message can end a watch and issue its replacement warning.
        // Keep the active warning identity for sound, speech and follow-up bulletins.
        vtec: if kind == FeatureKind::Warning {
            props.get("parameters").and_then(|p| p["VTEC"].as_array())
                .into_iter().flatten().filter_map(|v| v.as_str()).flat_map(str::lines)
                .find(|line| crate::vtec::Vtec::parse(line).is_some_and(|v| v.is_active_warning()))
                .map(str::to_owned).or_else(|| param(props, "VTEC"))
        } else { param(props, "VTEC") },
        references: props.get("references").and_then(|r| r.as_array()).into_iter().flatten()
            .filter_map(|r| r["identifier"].as_str().or_else(|| r["@id"].as_str()))
            .map(|id| cap_id(id).to_owned()).collect(),
        county_codes: props.get("geocode").and_then(|geocode| geocode.get("UGC"))
            .and_then(serde_json::Value::as_array).into_iter().flatten()
            .filter_map(serde_json::Value::as_str).filter(|code| county_code(code))
            .map(str::to_owned).collect(),
        nws_inline: false,
        source: param(props, "eventMotionDescription").or_else(|| Some("Radar indicated".into())),
        motion: param(props, "eventMotionDescription")
            .as_deref()
            .and_then(parse_motion),
    };
    Some((kind, rgb, detail, alert))
}

/// Parse one `api.weather.gov/alerts/{id}` response for callers that already own its geometry.
pub(crate) fn parse_alert_info(json: &str) -> anyhow::Result<AlertInfo> {
    let value: serde_json::Value = serde_json::from_str(json)?;
    let props = value
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| anyhow::anyhow!("alert response has no properties"))?;
    build_alert(props)
        .map(|(_, _, _, alert)| alert)
        .ok_or_else(|| anyhow::anyhow!("alert response has no event"))
}

pub async fn fetch_cap_footprint(client: &reqwest::Client, id: &str) -> anyhow::Result<Vec<GeoFeature>> {
    let mut url = reqwest::Url::parse("https://api.weather.gov/alerts/")?;
    url.path_segments_mut().map_err(|_| anyhow::anyhow!("invalid NWS alert base URL"))?
        .pop_if_empty().push(cap_id(id));
    let body = get_alerts(client, url.as_str()).await?;
    // The CAP endpoint returns one feature. The active endpoint uses a collection.
    let feature: serde_json::Value = serde_json::from_str(&body)?;
    parse_alerts(&serde_json::json!({"type":"FeatureCollection", "features":[feature]}).to_string())
}

/// Parse an api.weather.gov alerts GeoJSON payload into features (each carries [`AlertInfo`]).
/// Only alerts with an inline polygon are returned; zone-only alerts are resolved separately.
pub fn parse_alerts(json: &str) -> anyhow::Result<Vec<GeoFeature>> {
    let mut out = Vec::new();
    for_each_feature(json, |geom, props| {
        let Some((kind, rgb, detail, mut alert)) = build_alert(props) else {
            return;
        };
        alert.nws_inline = props.get("status").and_then(|status| status.as_str()) == Some("Actual");
        for poly in polygons_of(geom) {
            out.push(GeoFeature {
                rings: poly,
                fill: [rgb[0], rgb[1], rgb[2], 45],
                stroke: [rgb[0], rgb[1], rgb[2], 235],
                kind,
                title: alert.event.clone(),
                detail: detail.clone(),
                alert: Some(alert.clone()),
            });
        }
    })?;
    Ok(out)
}

/// One zone's polygon groups (rings per polygon part), as returned by [`polygons_of`].
type ZonePolys = Vec<Vec<Vec<[f64; 2]>>>;

/// Process-lifetime cache of resolved zone geometries (rings), keyed by zone URL. Zone polygons
/// are effectively static, so one fetch per zone per run is plenty.
static ZONE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, ZonePolys>>,
> = std::sync::OnceLock::new();

/// Where resolved zone geometry is kept between runs. A county's shape does not change, so the
/// first heat advisory of the summer pays for the whole season. Set once at startup; unset (web,
/// headless) leaves the cache memory-only.
static ZONE_CACHE_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Point the zone geometry cache at a directory on disk. Later calls are ignored.
pub fn set_zone_cache_dir(dir: std::path::PathBuf) {
    let _ = ZONE_CACHE_DIR.set(dir);
}

/// Disk path for a zone URL: the trailing id (`.../zones/forecast/OKZ025` -> `OKZ025.json`), with
/// anything that isn't alphanumeric dropped so a malformed URL can't escape the directory.
fn zone_cache_file(url: &str) -> Option<std::path::PathBuf> {
    let dir = ZONE_CACHE_DIR.get()?;
    let id: String = url
        .rsplit('/')
        .find(|s| !s.is_empty())?
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if id.is_empty() {
        return None;
    }
    Some(dir.join("zones").join(format!("{id}.json")))
}

/// Cap on zone geometries fetched per refresh, so a nationwide burst of zone-only advisories
/// can't fan out into thousands of requests.
const MAX_ZONE_FETCHES: usize = 250;

/// Fetch + cache a zone's polygon rings from its api.weather.gov zone URL.
async fn fetch_zone_geometry(client: &reqwest::Client, url: &str) -> Vec<Vec<Vec<[f64; 2]>>> {
    let cache = ZONE_CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().unwrap().get(url).cloned() {
        return hit;
    }
    let file = zone_cache_file(url);
    let rings = |body: &str| {
        let mut out: ZonePolys = Vec::new();
        for_each_feature(body, |geom, _| out.extend(polygons_of(geom))).ok()?;
        out.retain(|polygon| polygon.first().is_some_and(|ring| ring.len() >= 3));
        (!out.is_empty()).then_some(out)
    };
    if let Some(hit) = file
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|b| rings(&b))
    {
        cache.lock().unwrap().insert(url.to_string(), hit.clone());
        return hit;
    }
    let Some(polys) = (async {
        let body = client
            .get(crate::net::fetch_url(url))
            .timeout(crate::net::FEED_TIMEOUT)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/geo+json")
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .text()
            .await
            .ok()?;
        crate::stats::net(body.len());
        let out = rings(&body)?;
        if let Some(p) = &file {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, &body);
        }
        Some(out)
    }).await else {
        // A failed or empty response must not suppress this zone for the rest of the session.
        return Vec::new();
    };
    cache.lock().unwrap().insert(url.to_string(), polys.clone());
    polys
}

/// Resolve zone-only alerts (no inline polygon) in `body` into features via their `affectedZones`
/// URLs. Alerts whose id is already in `seen` are skipped (dedup across the nationwide + scoped
/// passes). A bulletin with several zones is complete only if each zone returned a polygon.
/// Keep successful parts even when the remaining work runs out of time or budget.
async fn resolve_zone_alerts(
    client: &reqwest::Client,
    body: &str,
    mut budget: usize,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<GeoFeature>,
) -> bool {
    use futures_util::{stream, StreamExt};
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let Some(feats) = v.get("features").and_then(|f| f.as_array()) else {
        return false;
    };
    let mut complete = true;
    for feat in feats {
        // Only alerts lacking an inline geometry need zone resolution.
        if !feat.get("geometry").map(|g| g.is_null()).unwrap_or(true) {
            continue;
        }
        let Some(props) = feat.get("properties").and_then(|p| p.as_object()) else {
            continue;
        };
        let Some((kind, rgb, detail, alert)) = build_alert(props) else {
            continue;
        };
        if !seen.insert(alert.id.clone()) {
            continue;
        }
        let Some(zones) = props.get("affectedZones").and_then(|z| z.as_array()) else {
            complete = false;
            continue;
        };
        let count = budget.min(zones.len());
        budget -= count;
        complete &= count > 0 && count == zones.len() && zones.iter().all(|z| z.is_string());
        let requests: Vec<_> = zones.iter().take(count).filter_map(|z| z.as_str())
            .map(|url| fetch_zone_geometry(client, url)).collect();
        let mut requests = stream::iter(requests).buffer_unordered(4);
        while let Some(polys) = requests.next().await {
            complete &= !polys.is_empty();
            for poly in polys {
                out.push(GeoFeature {
                    rings: poly,
                    fill: [rgb[0], rgb[1], rgb[2], 45],
                    stroke: [rgb[0], rgb[1], rgb[2], 235],
                    kind,
                    title: alert.event.clone(),
                    detail: detail.clone(),
                    alert: Some(alert.clone()),
                });
            }
        }
    }
    complete
}

/// GET an api.weather.gov alerts endpoint as a GeoJSON body.
async fn get_alerts(client: &reqwest::Client, url: &str) -> anyhow::Result<String> {
    let body = client
        .get(crate::net::fetch_url(url))
        .timeout(if url == ALERTS_URL { PRIMARY_TIMEOUT } else { crate::net::FEED_TIMEOUT })
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/geo+json")
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    crate::stats::net(body.len());
    Ok(body)
}

/// How many `?point=` queries one refresh may make. Each is a round trip plus its zone
/// resolutions, and past a handful of saved locations the nationwide pass is the cheaper answer.
const MAX_POINTS: usize = 8;

/// Fetch only active NWS alerts carrying their own polygon.
pub async fn fetch_polygon_alerts(client: &reqwest::Client) -> anyhow::Result<Vec<GeoFeature>> {
    let fetch = |url: String| async move { get_alerts(client, &url).await };
    match primary(&fetch, &[]).await {
        Ok((_, polygons)) => Ok(polygons),
        Err(error) => {
            log::warn!("NWS alerts failed ({error}), using NOAA storm polygons");
            backup::storm_polygons(&fetch).await
        }
    }
}

// NOAA's county/zone layer supplies geometry missing from the NWS CAP feed. Fetch every page:
// selecting a radar or a saved place must not restrict which alerts can appear on the map.
const WWA_URL: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer";

/// Attach each county/zone part to its current bulletin. Keep inline warning polygons intact;
/// county geometry is only a fallback for alerts without geometry in the authoritative feed.
fn parse_zone_map(body: &str, active: &serde_json::Value) -> anyhow::Result<Vec<GeoFeature>> {
    let bulletins: std::collections::HashMap<_, _> = active["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f.get("geometry").is_none_or(serde_json::Value::is_null))
        .filter_map(|f| {
            let props = f["properties"].as_object()?;
            let alert = build_alert(props)?;
            Some((cap_id(&alert.3.id).to_owned(), alert))
        })
        .collect();
    let mut out = Vec::new();
    for_each_feature(body, |geom, props| {
        let Some((kind, rgb, detail, alert)) = props
            .get("cap_id")
            .and_then(serde_json::Value::as_str)
            .and_then(|id| bulletins.get(cap_id(id)))
        else { return; };
        for poly in polygons_of(geom) {
            out.push(GeoFeature {
                rings: poly,
                fill: [rgb[0], rgb[1], rgb[2], 45],
                stroke: [rgb[0], rgb[1], rgb[2], 235],
                kind: *kind,
                title: alert.event.clone(),
                detail: detail.clone(),
                alert: Some(alert.clone()),
            });
        }
    })?;
    Ok(out)
}

// Smaller pages get the first usable counties on screen even if later pages time out.
fn map_url(layer: u8, fields: &str, excluded: &[&str]) -> anyhow::Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(&format!(
        "{WWA_URL}/{layer}/query?outFields={fields}&geometryPrecision=4&maxAllowableOffset=0.002&orderByFields=objectid&resultRecordCount=500&f=geojson"
    ))?;
    let clause = if excluded.is_empty() {
        "1=1".to_owned()
    } else {
        let events = excluded.iter().map(|event| format!("'{}'", event.replace('\'', "''")))
            .collect::<Vec<_>>().join(",");
        format!("(prod_type IS NULL OR prod_type NOT IN ({events}))")
    };
    url.query_pairs_mut().append_pair("where", &clause);
    Ok(url)
}

fn missing_zone_ids(active: &serde_json::Value, zones: &[GeoFeature]) -> std::collections::HashSet<String> {
    let mut missing: std::collections::HashSet<_> = active["features"].as_array().into_iter().flatten()
        .filter(|f| f.get("geometry").is_none_or(serde_json::Value::is_null))
        .filter_map(|f| build_alert(f["properties"].as_object()?))
        .map(|a| cap_id(&a.3.id).to_owned()).collect();
    for alert in zones.iter().filter_map(|f| f.alert.as_ref()) {
        missing.remove(cap_id(&alert.id));
    }
    missing
}

async fn fetch_zone_map<Fut: std::future::Future<Output = anyhow::Result<String>>>(
    fetch: &impl Fn(String) -> Fut,
    active: &str,
    excluded: &[&str],
    out: &mut Vec<GeoFeature>,
) -> anyhow::Result<usize> {
    let active: serde_json::Value = serde_json::from_str(active)?;
    if !active["features"].as_array().is_some_and(|features| features.iter()
        .any(|f| f.get("geometry").is_none_or(serde_json::Value::is_null)))
    {
        return Ok(0);
    }
    let mut url = map_url(1, "cap_id", excluded)?.to_string();
    let mut retried = false;
    let first_zone = out.len();
    let mut offset = 0;
    loop {
        let body = match fetch(format!("{url}&resultOffset={offset}")).await {
            Ok(body) => body,
            Err(e) if !retried => {
                // A large page can hit the NOAA gateway timeout. Resume at the
                // same offset with a smaller page under the original deadline.
                log::warn!("Alert map page at {offset} failed ({e}), retrying with smaller pages");
                retried = true;
                url = url.replace("resultRecordCount=500", "resultRecordCount=250");
                continue;
            }
            Err(e) => return Err(e),
        };
        let page: serde_json::Value = serde_json::from_str(&body)?;
        anyhow::ensure!(page["features"].is_array(), "missing alert map features");
        out.extend(parse_zone_map(&body, &active)?);
        if page["exceededTransferLimit"].as_bool() != Some(true)
            && page["properties"]["exceededTransferLimit"].as_bool() != Some(true)
        {
            break;
        }
        let count = page["features"].as_array().map_or(0, Vec::len);
        anyhow::ensure!(count > 0, "nationwide alert geometry pagination made no progress");
        offset += count;
    }
    let zones = &out[first_zone..];
    if retried { log::info!("Finished alert map pagination after smaller-page retry"); }
    Ok(missing_zone_ids(&active, zones).len())
}

/// Fetch all active NWS polygons nationwide, including zone-only watches, advisories and
/// statements. Local zone lookups remain a fallback when NOAA's bulk geometry feed is unavailable.
pub async fn fetch_active(
    client: &reqwest::Client,
    points: &[(f64, f64)],
) -> anyhow::Result<Vec<GeoFeature>> {
    fetch_active_excluding(client, points, &[]).await
}

/// Exclude optional products before allocating polygons or fetching their zone geometry.
pub async fn fetch_active_excluding(
    client: &reqwest::Client,
    points: &[(f64, f64)],
    excluded: &[&str],
) -> anyhow::Result<Vec<GeoFeature>> {
    fetch_active_with_coverage(client, points, excluded).await.map(|(features, _)| features)
}

/// Reports whether nationwide zone geometry loaded alongside the active bulletins.
/// The local fallback cannot establish coverage away from the queried points.
pub async fn fetch_active_with_coverage(
    client: &reqwest::Client,
    points: &[(f64, f64)],
    excluded: &[&str],
) -> anyhow::Result<(Vec<GeoFeature>, bool)> {
    fetch_active_with_progress(client, points, excluded, |_| {}).await
}

/// Publish storm polygons as soon as the active bulletin feed arrives. The callback is a
/// provisional view only. A missing zone must never be interpreted as an all-clear.
pub async fn fetch_active_with_progress(
    client: &reqwest::Client,
    points: &[(f64, f64)],
    excluded: &[&str],
    inline: impl FnOnce(&[GeoFeature]),
) -> anyhow::Result<(Vec<GeoFeature>, bool)> {
    let mut progress = None;
    let complete = collect_alerts(client, points, excluded, inline, &mut progress, None,
        |url: String| async move { get_alerts(client, &url).await }).await?;
    Ok((progress.unwrap_or_default(), complete))
}

/// Keep partial geometry owned by the caller even if its deadline cancels this future.
/// Reserve time within the status poll's 24 seconds for scoped zone recovery.
pub async fn collect_status_alerts(
    client: &reqwest::Client,
    points: &[(f64, f64)],
    progress: &mut Option<Vec<GeoFeature>>,
) -> anyhow::Result<bool> {
    *progress = None;
    collect_alerts(client, points, &[], |_| {}, progress, Some(STATUS_ZONE_BUDGET),
        |url: String| async move { get_alerts(client, &url).await }).await
}

const STATUS_ZONE_BUDGET: std::time::Duration = std::time::Duration::from_secs(12);

async fn primary<Fut: std::future::Future<Output = anyhow::Result<String>>>(
    fetch: &impl Fn(String) -> Fut,
    excluded: &[&str],
) -> anyhow::Result<(String, Vec<GeoFeature>)> {
    let raw = crate::task::timeout(PRIMARY_TIMEOUT, fetch(ALERTS_URL.into())).await??;
    let body = filter_events(&raw, excluded, true)?;
    let polygons = parse_alerts(&body)?;
    Ok((body, polygons))
}

async fn collect_alerts<Fut: std::future::Future<Output = anyhow::Result<String>>>(
    client: &reqwest::Client,
    points: &[(f64, f64)],
    excluded: &[&str],
    inline: impl FnOnce(&[GeoFeature]),
    progress: &mut Option<Vec<GeoFeature>>,
    status_budget: Option<std::time::Duration>,
    fetch: impl Fn(String) -> Fut,
) -> anyhow::Result<bool> {
    use crate::task::timeout;
    use std::time::Duration;

    let started = crate::clock::Instant::now();
    let (body, polygons) = match primary(&fetch, excluded).await {
        Ok(primary) => primary,
        Err(error) => {
            log::warn!("Weather alerts: NWS feed failed ({error}), checking NOAA map backup");
            let budget = if status_budget.is_some() { 14 } else { 28 };
            let features = backup::load(&fetch, excluded, inline, Duration::from_secs(budget)).await
                .map_err(|backup| anyhow::anyhow!("NWS alerts: {error}. NOAA map backup: {backup}"))?;
            *progress = Some(features);
            return Ok(false);
        }
    };
    let feats = progress.insert(polygons);
    inline(feats);

    // Leave room inside the overlay deadline for local recovery. Keep every polygon already
    // resolved if the fallback is interrupted while fetching a later county.
    let zone_budget = status_budget.map_or(Duration::from_secs(25), |d| d.saturating_sub(started.elapsed()));
    let inline_count = feats.len();
    let (resolved, gaps) = match timeout(zone_budget, fetch_zone_map(&fetch, &body, excluded, feats)).await.and_then(|r| r) {
        Ok(0) => return Ok(true),
        Ok(missing) => (feats.len(), missing),
        Err(e) => {
            // Retain completed pages, but a later page may contain more parts of a bulletin.
            log::warn!("nationwide alert geometry failed ({e}); resolving local zones");
            (inline_count, 0)
        }
    };
    let mut seen: std::collections::HashSet<String> = feats[..resolved]
        .iter()
        .filter_map(|f| f.alert.as_ref().map(|a| a.id.clone()))
        .collect();
    let fallback = async {
        // A complete map listing may lag behind the active CAP feed. Resolve
        // just the missing bulletins, even if they are far from the radar.
        // Never promote an interrupted map listing or a point-only lookup.
        if gaps > 0 {
            let before = feats.len();
            let known = seen.len();
            if resolve_zone_alerts(client, &body, MAX_ZONE_FETCHES, &mut seen, feats).await
                && seen.len() - known == gaps
            {
                log::info!("Recovered all {gaps} missing NWS bulletins ({} polygons)", feats.len() - before);
                return true;
            }
            log::warn!("Incomplete zone recovery for {gaps} NWS bulletins");
        } else if points.is_empty() {
            resolve_zone_alerts(client, &body, MAX_ZONE_FETCHES, &mut seen, feats).await;
        }
        for (lat, lon) in points.iter().take(MAX_POINTS) {
            let url = format!("{ALERTS_URL}?point={lat:.4},{lon:.4}");
            match fetch(url).await.and_then(|b| filter_events(&b, excluded, false)) {
                Ok(point) => { resolve_zone_alerts(client, &point, 400, &mut seen, feats).await; }
                Err(e) => {
                    log::warn!("scoped alert fetch failed ({e}); using nationwide zone pass");
                    resolve_zone_alerts(client, &body, MAX_ZONE_FETCHES, &mut seen, feats).await;
                }
            }
        }
        false
    };
    match timeout(Duration::from_secs(10), fallback).await {
        Ok(true) => return Ok(true),
        Ok(false) => {}
        Err(e) => log::warn!("local alert geometry incomplete ({e})"),
    }
    anyhow::ensure!(!feats.is_empty(), "no usable geometry for active NWS alerts");
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn map_gap_requires_every_affected_zone_before_coverage_is_complete() {
        use serde_json::json;
        let client = reqwest::Client::new();
        let ring = vec![[0.,0.], [1.,0.], [1.,1.], [0.,0.]];
        let polygon = json!({"type":"Polygon","coordinates":[ring]});
        let page = json!({"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":polygon,"properties":{"cap_id":"A"}}
        ]}).to_string();
        let cache = ZONE_CACHE.get_or_init(Default::default);
        for key in ["test-zone-a", "test-zone-b"] {
            cache.lock().unwrap().insert(key.to_string(), vec![vec![ring.clone()]]);
        }
        for (urls, empty_map, expected, count) in [
            (vec!["test-zone-a", "test-zone-b"], false, true, 3),
            (vec!["test-zone-a", "test-zone-b"], true, true, 3),
            (vec!["test-zone-a", "invalid-url"], false, false, 2),
            (vec![], false, false, 1),
        ] {
            let feed = json!({"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":null,"properties":{"id":"A","event":"Winter Storm Watch","affectedZones":["test-zone-a"]}},
                {"type":"Feature","geometry":null,"properties":{"id":"B","event":"Winter Weather Advisory","affectedZones":urls}}
            ]}).to_string();
            let mut progress = None;
            let complete = collect_alerts(&client, &[(32., -97.)], &[], |_| {}, &mut progress, None, |url| {
                let body = if url == ALERTS_URL { feed.clone() }
                    else if empty_map || url.contains("?point=") { json!({"type":"FeatureCollection","features":[]}).to_string() }
                    else { page.clone() };
                async move { Ok(body) }
            }).await.unwrap();
            assert_eq!(complete, expected);
            assert_eq!(progress.unwrap().len(), count);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn map_page_retry_preserves_offset_and_completed_parts() {
        use serde_json::json;
        let feed = json!({"features":[{"geometry":null,"properties":{"id":"A","event":"Winter Storm Watch"}}]});
        let requests = std::cell::RefCell::new(Vec::new());
        let fetch = |url: String| {
            let mut calls = requests.borrow_mut();
            calls.push(url);
            let n = calls.len();
            async move {
                if n == 2 { anyhow::bail!("504 Gateway Timeout"); }
                Ok(json!({"type":"FeatureCollection","exceededTransferLimit":n==1,"features":[
                    {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]},
                     "properties":{"cap_id":"A"}}
                ]}).to_string())
            }
        };
        let mut out = Vec::new();
        assert_eq!(fetch_zone_map(&fetch, &feed.to_string(), &[], &mut out).await.unwrap(), 0);
        let requests = requests.into_inner();
        assert_eq!(requests.len(), 3);
        assert!(requests[1].ends_with("resultOffset=1"));
        assert!(requests[2].ends_with("resultOffset=1"));
        assert!(requests[2].contains("resultRecordCount=250"));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn a_watch_upgrade_uses_the_new_warning_identity() {
        let watch = "/O.UPG.KFWD.WS.A.0001.261215T2012Z-261215T2045Z/";
        let warning = "/O.NEW.KFWD.WS.W.0002.261215T2012Z-261215T2045Z/";
        for lines in [vec![watch, warning], vec![warning, watch], vec![&format!("{watch}\n{warning}")]] {
            let props = serde_json::json!({"event": "Winter Storm Warning", "parameters": {"VTEC": lines}});
            assert!(active_message(&props));
            let (_, _, _, alert) = build_alert(props.as_object().unwrap()).unwrap();
            assert_eq!(alert.vtec.as_deref(), Some(warning));
        }
    }

    #[test]
    fn active_feed_uses_cap_references_and_ignores_test_cancellations() {
        let feed = serde_json::json!({"features":[
            {"properties":{"id":"original","status":"Actual","messageType":"Alert"}},
            {"properties":{"id":"continued","status":"Actual","messageType":"Update",
                "references":[{"@id":"https://api.weather.gov/alerts/original"}]}},
            {"properties":{"id":"cancelled","status":"Actual","messageType":"Alert"}},
            {"properties":{"id":"cancel","status":"Actual","messageType":"Cancel",
                "references":[{"identifier":"cancelled"}]}},
            {"properties":{"id":"test","status":"Test","messageType":"Cancel",
                "references":[{"identifier":"continued"}]}}
        ]}).to_string();
        let filtered: serde_json::Value = serde_json::from_str(&filter_events(&feed, &[], false).unwrap()).unwrap();
        let items = filtered["features"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["properties"]["id"], "continued");
        assert_eq!(references(&items[0]["properties"]).collect::<Vec<_>>(), ["original"]);
        assert!(filter_events(r#"{"title":"Unavailable"}"#, &[], false).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn zone_geometry_retries_failures_and_empty_responses_then_caches_success() {
        use std::io::{Read, Write};
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        const POLYGON: &str = r#"{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[-98,32],[-97,32],[-97,33],[-98,32]]]},"properties":{}}"#;
        for (case, (status, body)) in [
            ("503 Service Unavailable", "temporarily unavailable"),
            ("200 OK", r#"{"type":"FeatureCollection","features":[]}"#),
            ("200 OK", r#"{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[]]},"properties":{}}"#),
        ].into_iter().enumerate() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url = format!("http://{}/zones/test-{case}", listener.local_addr().unwrap());
            let done = Arc::new(AtomicBool::new(false));
            let stop = Arc::clone(&done);
            let server = std::thread::spawn(move || {
                let mut requests = 0;
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            // Windows can inherit the listener's nonblocking mode.
                            stream.set_nonblocking(false).unwrap();
                            stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
                            let mut request = [0; 8192];
                            assert!(stream.read(&mut request).unwrap() > 0);
                            let (status, body) = if requests == 0 { (status, body) } else { ("200 OK", POLYGON) };
                            requests += 1;
                            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(2));
                        }
                        Err(error) => panic!("fixture server: {error}"),
                    }
                }
                requests
            });
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let first = fetch_zone_geometry(&client, &url).await;
            let recovered = fetch_zone_geometry(&client, &url).await;
            let cached = fetch_zone_geometry(&client, &url).await;
            done.store(true, Ordering::SeqCst);
            let requests = server.join().unwrap();
            assert!(first.is_empty());
            assert_eq!(recovered.len(), 1);
            assert_eq!(cached, recovered);
            assert_eq!(requests, 2, "only successful geometry is cached");
        }
    }

    #[test]
    fn optional_events_are_filtered_before_inline_and_zone_geometry() {
        use serde_json::json;
        assert!(!event_enabled("Lake Wind Advisory", &[]));
        assert!(event_enabled("Lake Wind Advisory", &["Lake Wind Advisory".to_owned()]));
        let retained = ["Tornado Warning", "Severe Thunderstorm Warning", "Flood Warning",
            "Flash Flood Warning", "High Surf Warning",
            "Special Weather Statement", "Tornado Watch"];
        let polygon = json!({"type":"Polygon","coordinates":[[[-80.,40.],[-79.,40.],[-79.,41.],[-80.,40.]]]});
        let events: Vec<_> = OPTIONAL_EVENTS.into_iter().chain(retained).collect();
        let mut features = Vec::new();
        let mut zones = Vec::new();
        for event in &events {
            for geometry in [polygon.clone(), serde_json::Value::Null] {
                features.push(json!({"type":"Feature", "geometry":geometry,
                    "properties":{"id":format!("{event}-{geometry}"), "event":event}}));
                zones.push(json!({"type":"Feature", "geometry":polygon,
                    "properties":{"cap_id":format!("{event}-{geometry}")}}));
            }
        }
        let feed = json!({"type":"FeatureCollection", "features":features}).to_string();
        let zones = json!({"type":"FeatureCollection", "features":zones}).to_string();
        for enabled in [vec![], vec!["Gale Watch".to_owned()], vec!["Special Marine Warning".to_owned()]] {
            let excluded: Vec<_> = OPTIONAL_EVENTS.into_iter().filter(|e| !event_enabled(e, &enabled)).collect();
            let body = filter_events(&feed, &excluded, true).unwrap();
            let inline = parse_alerts(&body).unwrap();
            let resolved = parse_zone_map(&zones, &serde_json::from_str(&body).unwrap()).unwrap();
            for parts in [&inline, &resolved] {
                assert_eq!(parts.len(), retained.len() + enabled.len());
                for event in &events {
                    assert_eq!(parts.iter().any(|f| f.title == *event), event_enabled(event, &enabled), "{event}");
                }
            }
            let url = map_url(1, "cap_id", &excluded).unwrap();
            let clause = url.query_pairs().find(|(key, _)| key == "where").unwrap().1.into_owned();
            for event in OPTIONAL_EVENTS {
                assert_eq!(clause.contains(&format!("'{event}'")), !event_enabled(event, &enabled));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test(start_paused = true)]
    async fn stalled_second_page_keeps_inline_and_resolved_alerts_and_attempts_local_recovery() {
        use std::time::Duration;
        let client = reqwest::Client::new();
        let polygon = serde_json::json!({"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]});
        let feed = serde_json::json!({"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":polygon,"properties":{"id":"A","event":"Tornado Warning"}},
            {"type":"Feature","geometry":null,"properties":{"id":"B","event":"Flood Watch"}},
            {"type":"Feature","geometry":null,"properties":{"id":"C","event":"Flood Watch"}}
        ]}).to_string();
        let page = serde_json::json!({"type":"FeatureCollection","exceededTransferLimit":true,"features":[
            {"type":"Feature","geometry":polygon,"properties":{"cap_id":"B"}}
        ]}).to_string();
        let requests = std::cell::RefCell::new(Vec::new());
        let mut progress = None;
        let future = collect_alerts(&client, &[(35.0, -97.0)], &[], |inline| {
            assert_eq!(inline.len(), 1);
            assert_eq!(inline[0].alert.as_ref().unwrap().id, "A");
        }, &mut progress, Some(STATUS_ZONE_BUDGET), |url| {
            requests.borrow_mut().push(url.clone());
            let response = if url == ALERTS_URL { Some(feed.clone()) }
                else if url.ends_with("resultOffset=0") { Some(page.clone()) }
                else { None };
            async move {
                match response {
                    Some(body) => Ok(body),
                    None => std::future::pending().await,
                }
            }
        });
        let complete = tokio::time::timeout(Duration::from_secs(24), future).await
            .expect("fallback must fit within the status deadline").unwrap();
        assert!(!complete);
        let requests = requests.into_inner();
        assert_eq!(requests.len(), 4);
        assert!(requests[2].ends_with("resultOffset=1"));
        assert_eq!(requests[3], format!("{ALERTS_URL}?point=35.0000,-97.0000"));
        let features = progress.unwrap();
        let ids: Vec<_> = features.iter().map(|f| f.alert.as_ref().unwrap().id.as_str()).collect();
        assert_eq!(ids, ["A", "B"]);
    }

    #[test]
    fn incomplete_zone_join_requires_recovery() {
        let active = serde_json::json!({"features": [
            {"properties":{"event":"Flood Watch","id":"A"},"geometry":null},
            {"properties":{"event":"Flood Watch","id":"B"},"geometry":null}
        ]});
        let body = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"cap_id":"A"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}}]}"#;
        let zones = parse_zone_map(body, &active).unwrap();
        assert_eq!(missing_zone_ids(&active, &zones), ["B".to_owned()].into());
    }

    #[test]
    fn nationwide_zone_geometry_keeps_all_parts_and_bulletins_without_replacing_inline_polygons() {
        use serde_json::json;
        let polygon = json!({"type":"Polygon","coordinates":[[[-80.,40.],[-79.,40.],[-79.,41.],[-80.,40.]]]});
        let events = ["Flood Watch", "Flood Warning", "Wind Advisory", "Special Weather Statement"];
        let mut active = Vec::new();
        let mut zones = Vec::new();
        for event in events {
            active.push(json!({"type":"Feature","geometry":null,"properties":{
                "id":event,"event":event,"headline":"Official headline","description":"Official details",
                "parameters":{"NWSheadline":["Light Accumulating Snowfall Tonight into Wednesday Morning"]},
                "areaDesc":"Far from the selected radar","expires":"2026-09-28T00:00:00Z"
            }}));
            // Two county parts of the same bulletin must both survive the join.
            for id in [event.to_string(), format!("https://api.weather.gov/alerts/{event}")] {
                zones.push(json!({"type":"Feature","geometry":polygon,"properties":{"cap_id":id}}));
            }
        }
        active.push(json!({"type":"Feature","geometry":polygon,"properties":{"id":"inline","event":"Tornado Warning"}}));
        for id in ["inline", "expired-or-unknown"] {
            zones.push(json!({"type":"Feature","geometry":polygon,"properties":{"cap_id":id}}));
        }
        let active = json!({"type":"FeatureCollection","features":active});
        let zones = json!({"type":"FeatureCollection","features":zones}).to_string();
        let features = parse_zone_map(&zones, &active).unwrap();
        assert_eq!(features.len(), 8);
        for event in events {
            let parts: Vec<_> = features.iter().filter(|f| f.title == event).collect();
            assert_eq!(parts.len(), 2);
            let alert = parts[0].alert.as_ref().unwrap();
            assert_eq!(alert.headline, "Official headline");
            assert_eq!(alert.statement_headline.as_deref(), (event == "Special Weather Statement")
                .then_some("Light Accumulating Snowfall Tonight into Wednesday Morning"));
            assert_eq!(alert.description, "Official details");
            assert!(alert.expires.is_some());
        }
        assert_eq!(parse_alerts(&active.to_string()).unwrap().len(), 1);
        assert!(parse_zone_map(r#"{"error":{"message":"unavailable"}}"#, &active).is_err());
    }

    #[test]
    fn air_quality_products_are_white_without_changing_their_kind() {
        assert_eq!(event_style("Air Quality Alert"), (FeatureKind::Statement, [255, 255, 255]));
        assert_eq!(event_style("Air Quality Watch"), (FeatureKind::Watch, [255, 255, 255]));
    }

    #[test]
    fn flash_flood_warning_is_neon_green() {
        assert_eq!(event_style("Flash Flood Warning"), (FeatureKind::Warning, [57, 255, 20]));
    }

    #[test]
    fn fire_and_heat_alerts_are_brown() {
        assert_eq!(event_style("Fire Weather Watch"), (FeatureKind::Watch, [205, 133, 63]));
        assert_eq!(event_style("Red Flag Warning"), (FeatureKind::Warning, [205, 133, 63]));
        assert_eq!(event_style("Extreme Heat Warning"), (FeatureKind::Warning, [205, 133, 63]));
        assert_eq!(event_style("Excessive Heat Warning"), (FeatureKind::Warning, [205, 133, 63]));
        assert_eq!(event_style("Extreme Heat Watch"), (FeatureKind::Watch, [166, 94, 42]));
        assert_eq!(event_style("Heat Advisory"), (FeatureKind::Advisory, [190, 117, 66]));
        assert_ne!(event_style("Extreme Heat Warning").1, event_style("Tornado Warning").1);
    }

    #[test]
    fn freeze_watch_is_dark_blue() {
        assert_eq!(event_style("Freeze Watch"), (FeatureKind::Watch, [49, 99, 179]));
        assert_eq!(event_style("Freeze Warning"), (FeatureKind::Warning, [0, 153, 255]));
    }

    #[test]
    fn parses_one_watch_bulletin_without_geometry() {
        let json = r#"{"type":"Feature","geometry":null,"properties":{"id":"watch-669","event":"Tornado Watch","headline":"Tornado Watch 669","areaDesc":"Central Iowa","description":"A couple tornadoes possible.","instruction":null,"expires":"2026-09-15T05:00:00+00:00","parameters":{}}}"#;
        let alert = parse_alert_info(json).unwrap();
        assert_eq!(alert.area, "Central Iowa");
        assert_eq!(alert.description, "A couple tornadoes possible.");
    }

    #[test]
    fn cap_timing_preserves_bulletin_expiry_and_hazard_window() {
        let alert = parse_alert_info(r#"{"type":"Feature","geometry":null,"properties":{
            "event":"Winter Storm Warning","onset":"2026-12-13T21:00:00-06:00",
            "expires":"2026-12-14T01:00:00-06:00","ends":"2026-12-14T18:00:00-06:00"
        }}"#).unwrap();
        let timing = alert.timing.as_ref().unwrap();
        assert_eq!(timing.onset.unwrap().to_rfc3339(), "2026-12-14T03:00:00+00:00");
        assert_eq!(timing.expires.unwrap().to_rfc3339(), "2026-12-14T07:00:00+00:00");
        assert_eq!(timing.ends.unwrap().to_rfc3339(), "2026-12-15T00:00:00+00:00");
        assert_eq!(alert.expires, timing.expires);
        let cached = serde_json::to_value(&alert).unwrap();
        assert_eq!(serde_json::from_value::<AlertInfo>(cached).unwrap(), alert);
    }

    #[test]
    fn cap_expiry_still_uses_earliest_valid_cutoff() {
        let alert = parse_alert_info(r#"{"type":"Feature","geometry":null,"properties":{
            "event":"Wind Advisory","onset":"invalid","ends":"2026-12-14T11:00:00Z",
            "expires":"2026-12-14T12:00:00Z"
        }}"#).unwrap();
        let timing = alert.timing.unwrap();
        assert_eq!(timing.onset, None);
        assert_eq!(alert.expires, timing.ends);
        assert!(timing.expires > timing.ends);
    }

    #[test]
    fn alert_without_cap_timing_keeps_legacy_cache_shape() {
        let alert = parse_alert_info(r#"{"type":"Feature","geometry":null,"properties":{
            "event":"Flood Warning","onset":null,"ends":null,"expires":"invalid"
        }}"#).unwrap();
        assert!(alert.timing.is_none());
        assert!(alert.expires.is_none());
        let cached = serde_json::to_value(&alert).unwrap();
        assert!(cached.get("timing").is_none());
        assert!(cached.get("statement_headline").is_none());
        assert_eq!(serde_json::from_value::<AlertInfo>(cached).unwrap(), alert);
    }

    #[test]
    fn parses_and_styles_warning() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-98,35],[-97,35],[-97,36],[-98,35]]]},
             "properties":{"id":"urn:oid:tor1","event":"Tornado Warning","headline":"TOR until 5pm","description":"...","areaDesc":"Cleveland, OK","sent":"2026-09-01T16:30:00-05:00",
               "parameters":{"maxHailSize":["1.00"],"maxWindGust":["60 MPH"],"tornadoDetection":["RADAR INDICATED"]}}}]}"#;
        let feats = parse_alerts(json).unwrap();
        assert_eq!(feats.len(), 1);
        assert_eq!(feats[0].kind, FeatureKind::Warning);
        assert_eq!(feats[0].stroke, [255, 0, 0, 235]);
        assert!(feats[0].detail.contains("TOR until 5pm"));
        assert_eq!(category("Tornado Warning"), Category::Tornado);
        let a = feats[0].alert.as_ref().expect("alert info");
        assert_eq!(a.id, "urn:oid:tor1");
        assert_eq!(a.sent_at.unwrap().to_rfc3339(), "2026-09-01T21:30:00+00:00");
        assert_eq!(a.max_hail_in, Some(1.0));
        assert_eq!(a.max_wind.as_deref(), Some("60 MPH"));
        assert_eq!(a.tornado_detection.as_deref(), Some("RADAR INDICATED"));
    }

    #[test]
    fn hit_all_dedupe_by_id() {
        use crate::overlay::hit_all;
        // A MultiPolygon warning yields two GeoFeatures sharing one alert id.
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "geometry":{"type":"MultiPolygon","coordinates":[
                [[[-98,35],[-97,35],[-97,36],[-98,35]]],
                [[[-98,35],[-97,35],[-97,36],[-98,35]]]]},
             "properties":{"id":"urn:oid:x","event":"Severe Thunderstorm Warning","areaDesc":"A"}}]}"#;
        let feats = parse_alerts(json).unwrap();
        assert_eq!(feats.len(), 2, "one feature per polygon part");
        let hits = hit_all(&feats, -97.5, 35.2);
        // Both parts contain the point; the caller dedupes by alert id.
        let ids: std::collections::HashSet<_> = hits
            .iter()
            .filter_map(|f| f.alert.as_ref().map(|a| a.id.as_str()))
            .collect();
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn parse_motion_single_point() {
        let m =
            parse_motion("2023-03-31T20:30:00-00:00...storm...234DEG...52KT...3540,9012").unwrap();
        assert_eq!(m.observed_at.unwrap().to_rfc3339(), "2023-03-31T20:30:00+00:00");
        assert_eq!(m.deg, 234.0);
        assert_eq!(m.kt, 52.0);
        assert_eq!(m.points.len(), 1);
        assert!((m.points[0][1] - 35.40).abs() < 1e-6, "lat");
        assert!(
            (m.points[0][0] - -90.12).abs() < 1e-6,
            "lon west-positive negated"
        );
    }

    #[test]
    fn parse_motion_multi_point() {
        let m = parse_motion("...storm...100DEG...20KT...3540,9012 3548,9020").unwrap();
        assert_eq!(m.points.len(), 2);
        assert_eq!(m.observed_at, None);
    }

    #[test]
    fn parse_motion_garbage_is_none() {
        assert!(parse_motion("no motion here").is_none());
        assert!(parse_motion("...234DEG...52KT...").is_none(), "no points");
    }

    #[test]
    fn escalation_tiers() {
        let mk = |head: &str, threat: Option<&str>, det: Option<&str>| AlertInfo {
            id: String::new(),
            event: "Severe Thunderstorm Warning".into(),
            headline: head.into(),
            area: String::new(),
            description: String::new(),
            instruction: String::new(),
            provenance: None,
            sent_at: None,
            timing: None,
            expires: None,
            max_hail_in: None,
            max_wind: None,
            tornado_detection: det.map(str::to_string),
            damage_threat: threat.map(str::to_string),
            source: None,
            references: Vec::new(),
            statement_headline: None,
            county_codes: Vec::new(), nws_inline: false,
            vtec: None,
            motion: None,
        };
        assert_eq!(escalation(&mk("plain warning", None, None)), 0);
        assert_eq!(escalation(&mk("", Some("CONSIDERABLE"), None)), 1);
        assert_eq!(escalation(&mk("", Some("DESTRUCTIVE"), None)), 2);
        assert_eq!(escalation(&mk("", None, Some("OBSERVED"))), 2);
        assert_eq!(
            escalation(&mk("THIS IS A TORNADO EMERGENCY", None, None)),
            3
        );
    }

    #[test]
    fn flash_flood_emergency_escalates_from_text_or_damage_tag() {
        let bulletin = |event, description, parameters| {
            let value = serde_json::json!({ "properties": {
                "event": event, "description": description, "parameters": parameters,
            }});
            parse_alert_info(&value.to_string()).unwrap()
        };
        assert_eq!(escalation(&bulletin("Flash Flood Warning",
            "...FLASH FLOOD\nEMERGENCY FOR THE CITY...", serde_json::json!({}))), 3);
        let tagged = bulletin("Flash Flood Warning", "",
            serde_json::json!({ "flashFloodDamageThreat": ["CATASTROPHIC"] }));
        assert_eq!(tagged.damage_threat.as_deref(), Some("CATASTROPHIC"));
        assert_eq!(escalation(&tagged), 2);
        assert_eq!(escalation(&bulletin("Flash Flood Warning", "", serde_json::json!({}))), 0);
        for event in ["Flash Flood Emergency", "Tornado Emergency"] {
            assert_eq!(escalation(&bulletin(event, "", serde_json::json!({}))), 3);
            assert_eq!(event_style(event).0, FeatureKind::Warning);
        }
    }

    // Live network check (nation-wide there are essentially always active alerts).
    #[tokio::test]
    #[ignore = "network"]
    async fn fetches_live_alerts() {
        let client = reqwest::Client::new();
        let feats = fetch_active(&client, &[(32.57, -97.30)]).await.unwrap();
        eprintln!("fetched {} alert polygons", feats.len());
    }

    #[test]
    fn a_snow_squall_gets_its_own_color_and_its_impact_tag_escalates() {
        let (kind, rgb) = event_style("Snow Squall Warning");
        assert_eq!(kind, FeatureKind::Warning);
        assert_ne!(
            rgb,
            event_style("Winter Storm Warning").1,
            "not generic red"
        );

        let mut a = AlertInfo {
            id: "urn:x".into(),
            event: "Snow Squall Warning".into(),
            headline: String::new(),
            area: String::new(),
            description: String::new(),
            instruction: String::new(),
            provenance: None,
            sent_at: None,
            timing: None,
            expires: None,
            max_hail_in: None,
            max_wind: None,
            tornado_detection: None,
            damage_threat: Some("SIGNIFICANT".into()),
            source: None,
            motion: None,
            references: Vec::new(),
            statement_headline: None,
            county_codes: Vec::new(), nws_inline: false,
            vtec: None,
        };
        assert_eq!(
            escalation(&a),
            1,
            "a tagged squall sorts above plain warnings"
        );
        a.damage_threat = None;
        assert_eq!(escalation(&a), 0);
    }
}
