//! SPC convective products: Day 1–3 outlooks, the Day 4–8 severe probabilities, and Mesoscale
//! Discussions.
//!
//! Outlooks come as static GeoJSON that already carries per-feature `fill`/`stroke` colors
//! and a risk `LABEL2`; MDs come from the NWS map service as GeoJSON. Both decode into the
//! shared [`GeoFeature`] type.

use crate::alerts::USER_AGENT;
use crate::overlay::{for_each_feature, polygons_of, AlertInfo, FeatureKind, GeoFeature};
use chrono::{DateTime, NaiveDateTime, Utc};
use futures_util::{stream, StreamExt};

const OUTLOOK_BASE: &str = "https://www.spc.noaa.gov/products/outlook";
/// Lavender boundary for SPC mesoscale discussions.
pub const DISCUSSION_RGB: [u8; 3] = [209, 161, 255];
const MD_URL: &str = "https://mapservices.weather.noaa.gov/vector/rest/services/outlooks/spc_mesoscale_discussion/MapServer/0/query?where=1%3D1&outFields=*&f=geojson";

/// Watch polygons (tornado and severe thunderstorm) from the same map service the MDs come from,
/// so this needs no proxy-allowlist change. Layer 1 is the county-resolution watch/warning layer;
/// filtering to the two watch products server-side keeps the payload to the boxes in effect.
///
/// Three query parameters do the rest of the trimming, and all three matter, because this feed is
/// fetched at boot and again every 120 s:
///
/// * `outFields` names the six fields [`parse_watches`] reads. `*` also shipped ingest timestamps,
///   CAP ids, object ids and the geometry's own area and perimeter, none of which are looked at.
/// * `geometryPrecision=4` rounds coordinates to ~11 m. Counties are not surveyed to the
///   fourteen decimal places the service defaults to.
/// * `maxAllowableOffset=0.002` (~200 m) generalizes the rings. A watch spans whole states and is
///   drawn faint under the warnings inside it; 200 m of detail is well under one screen pixel at
///   any zoom where a watch box is the thing being looked at.
///
/// Measured against 400 features of the same layer: 14,401,759 bytes with `outFields=*`, 6,927,736
/// with the fields trimmed and precision set, 1,959,187 with the offset as well.
const WATCH_URL: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer/1/query?where=prod_type+IN+%28%27Tornado+Watch%27%2C%27Severe+Thunderstorm+Watch%27%29&outFields=prod_type%2Cevent%2Cends%2Cissuance%2Cwfo%2Curl&geometryPrecision=4&maxAllowableOffset=0.002&f=geojson";

/// Fill color for a categorical risk label, when the GeoJSON doesn't supply one.
pub(crate) fn risk_color(label: &str) -> [u8; 3] {
    match label.to_ascii_uppercase().as_str() {
        "TSTM" => [192, 224, 163],
        "MRGL" => [127, 197, 127],
        "SLGT" => [246, 246, 131],
        "ENH" => [230, 152, 90],
        "MDT" => [214, 107, 107],
        "HIGH" => [204, 102, 204],
        _ => [150, 150, 150],
    }
}

/// Which Day 1–2 outlook to fetch: the categorical risk, or a hazard probability grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum OutlookKind {
    #[default]
    Categorical,
    Tornado,
    Wind,
    Hail,
    Severe,
}

impl OutlookKind {
    pub const ALL: [OutlookKind; 4] = [
        OutlookKind::Categorical,
        OutlookKind::Tornado,
        OutlookKind::Wind,
        OutlookKind::Hail,
    ];

    /// SPC filename slug (`day1otlk_<slug>.lyr.geojson`).
    pub fn slug(self) -> &'static str {
        match self {
            OutlookKind::Categorical => "cat",
            OutlookKind::Tornado => "torn",
            OutlookKind::Wind => "wind",
            OutlookKind::Hail => "hail",
            OutlookKind::Severe => "prob",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OutlookKind::Categorical => "Categorical",
            OutlookKind::Tornado => "Tornado",
            OutlookKind::Wind => "Wind",
            OutlookKind::Hail => "Hail",
            OutlookKind::Severe => "Any severe hazard",
        }
    }
}

/// Parse a `#rrggbb` hex color.
fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    Some([
        u8::from_str_radix(&s[0..2], 16).ok()?,
        u8::from_str_radix(&s[2..4], 16).ok()?,
        u8::from_str_radix(&s[4..6], 16).ok()?,
    ])
}

const CATEGORIES: [(&str, &str); 6] = [
    ("TSTM", "General thunderstorms"),
    ("MRGL", "Marginal risk"),
    ("SLGT", "Slight risk"),
    ("ENH", "Enhanced risk"),
    ("MDT", "Moderate risk"),
    ("HIGH", "High risk"),
];

fn categorical_rank(label: &str, description: &str) -> Option<usize> {
    CATEGORIES.iter().position(|(code, _)| code.eq_ignore_ascii_case(label.trim()))
        .or_else(|| {
            let description = description.trim().to_ascii_lowercase();
            let level = description.strip_suffix(" risk of severe thunderstorms")
                .or_else(|| description.strip_suffix(" risk"))
                .unwrap_or(&description);
            CATEGORIES.iter().position(|(code, name)| {
                code.eq_ignore_ascii_case(level) || name.trim_end_matches(" risk").eq_ignore_ascii_case(level)
            })
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlookIssuance {
    pub issued: DateTime<Utc>,
    pub valid: DateTime<Utc>,
    pub expires: DateTime<Utc>,
    pub forecaster: String,
}

impl OutlookIssuance {
    pub fn same_cycle(&self, other: &Self) -> bool {
        (self.issued, self.valid, self.expires) == (other.issued, other.valid, other.expires)
    }
}

#[derive(Debug, Clone, Copy)]
enum Contour {
    Category(usize),
    Probability(u8),
    Conditional(u8),
    Significant,
}

#[derive(Debug, Clone, Default)]
pub struct OutlookLayer {
    pub features: Vec<GeoFeature>,
    pub issuance: Option<OutlookIssuance>,
    /// SPC's explicit all-area message, including "Predictability Too Low".
    pub area_status: Option<String>,
    contours: Vec<Contour>,
}

#[derive(Debug, Default)]
pub struct OutlookPoint {
    pub feature_index: Option<usize>,
    pub category: Option<&'static str>,
    pub category_code: Option<&'static str>,
    pub percent: Option<u8>,
    pub intensity: Option<String>,
    pub area_status: Option<String>,
}

impl OutlookLayer {
    pub fn at(&self, lon: f64, lat: f64) -> OutlookPoint {
        let mut point = OutlookPoint::default();
        let mut best_category = None;
        let mut best_intensity = None;
        for (i, (feature, contour)) in self.features.iter().zip(&self.contours).enumerate() {
            if !feature.contains(lon, lat) {
                continue;
            }
            match *contour {
                Contour::Category(rank) if Some(rank) > best_category => {
                    best_category = Some(rank);
                    point.category = Some(CATEGORIES[rank].1);
                    point.category_code = Some(CATEGORIES[rank].0);
                    point.feature_index = Some(i);
                }
                Contour::Probability(pct) if Some(pct) > point.percent => {
                    point.percent = Some(pct);
                    point.feature_index = Some(i);
                }
                Contour::Conditional(group) if Some(group) > best_intensity => {
                    best_intensity = Some(group);
                    point.intensity = Some(format!("Conditional intensity group {group}"));
                    if point.percent.is_none() {
                        point.feature_index = Some(i);
                    }
                }
                Contour::Significant if point.intensity.is_none() => {
                    point.intensity = Some("Significant severe (10% or greater)".into());
                    point.feature_index.get_or_insert(i);
                }
                _ => {}
            }
        }
        if self.features.is_empty() {
            point.area_status.clone_from(&self.area_status);
        }
        point
    }
}

pub fn parse_outlook(json: &str, day: u8) -> anyhow::Result<Vec<GeoFeature>> {
    parse_outlook_kind(json, day, OutlookKind::Categorical)
}

pub fn parse_outlook_kind(
    json: &str,
    day: u8,
    kind: OutlookKind,
) -> anyhow::Result<Vec<GeoFeature>> {
    Ok(parse_outlook_layer(json, day, kind)?.features)
}

/// On Days 4–8 SPC publishes one combined severe probability product.
pub fn parse_outlook_layer(json: &str, day: u8, kind: OutlookKind) -> anyhow::Result<OutlookLayer> {
    let hazard = if day >= 4 { OutlookKind::Severe } else { kind };
    let mut layer = OutlookLayer::default();
    let mut seen_feature = false;
    let mut invalid = None;
    for_each_feature(json, |geom, props| {
        let field = |key: &str| props.get(key).and_then(|v| v.as_str()).unwrap_or("");
        let stamp = |key| {
            NaiveDateTime::parse_from_str(field(key), "%Y%m%d%H%M")
                .ok()
                .map(|t| t.and_utc())
        };
        let issuance = (|| {
            Some(OutlookIssuance {
                issued: stamp("ISSUE")?,
                valid: stamp("VALID")?,
                expires: stamp("EXPIRE")?,
                forecaster: field("FORECASTER").to_owned(),
            })
        })()
        .filter(|i| i.valid < i.expires && i.issued < i.expires);
        if seen_feature && layer.issuance != issuance {
            invalid = Some("inconsistent SPC outlook issuance");
            return;
        }
        layer.issuance = issuance;
        seen_feature = true;
        let label = field("LABEL");
        let description = field("LABEL2");
        if matches!(geom, geojson::GeometryValue::GeometryCollection { geometries } if geometries.is_empty())
        {
            if !label.is_empty() {
                layer.area_status = Some(label.to_owned());
            }
            return;
        }
        let hazard_name = hazard.label();
        let colors = |code| {
            let [r, g, b] = hex_rgb(field("fill")).unwrap_or_else(|| risk_color(code));
            ([r, g, b, 70], [r, g, b, 230])
        };
        let (contour, title, detail, fill, stroke) = if hazard == OutlookKind::Categorical {
            let Some(index) = categorical_rank(label, description) else {
                invalid = Some("unknown SPC outlook category");
                return;
            };
            let (code, name) = CATEGORIES[index];
            let (fill, stroke) = colors(code);
            let category = if description.is_empty() {
                name
            } else {
                description
            };
            (
                Contour::Category(index),
                format!("Day {day}: {code}"),
                format!("SPC Day {day} Convective Outlook\nCategory: {category}"),
                fill,
                stroke,
            )
        } else if label == "SIGN" {
            (
                Contour::Significant,
                format!("Day {day} {hazard_name}: SIG"),
                "Significant severe (10% or greater)".into(),
                [0, 0, 0, 60],
                [0, 0, 0, 200],
            )
        } else if let Some(group) = label
            .strip_prefix("CIG")
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| (1..=3).contains(n))
        {
            (
                Contour::Conditional(group),
                format!("Day {day} {hazard_name}: CIG{group}"),
                format!("{hazard_name} conditional intensity group {group}"),
                [0, 0, 0, 60],
                [0, 0, 0, 200],
            )
        } else if let Some(percent) = label
            .parse::<f64>()
            .ok()
            .map(|fraction| fraction * 100.0)
            .filter(|p| (1.0..=100.0).contains(p) && (p.round() - p).abs() < 1e-6)
        {
            let pct = percent.round() as u8;
            let (fill, stroke) = colors(label);
            (
                Contour::Probability(pct),
                format!("Day {day} {hazard_name}: {pct}%"),
                format!("SPC Day {day} {hazard_name} Probability\n{pct}%"),
                fill,
                stroke,
            )
        } else {
            invalid = Some("unknown SPC outlook probability or intensity");
            return;
        };
        let detail = match &layer.issuance {
            Some(issue) => format!("{detail}\nValid {} to {} UTC",
                issue.valid.format("%Y-%m-%d %H:%M"), issue.expires.format("%Y-%m-%d %H:%M")),
            None => detail,
        };
        for rings in polygons_of(geom) {
            layer.features.push(GeoFeature {
                rings,
                fill,
                stroke,
                kind: FeatureKind::ConvectiveOutlook,
                title: title.clone(),
                detail: detail.clone(),
                alert: None,
            });
            layer.contours.push(contour);
        }
    })?;
    if let Some(error) = invalid {
        anyhow::bail!("{error}");
    }
    Ok(layer)
}

/// The plain-text bulletin URL for an MCD whose `popupinfo` is `page`.
///
/// SPC serves every discussion twice: `md2032.html` for a browser and `md2032.txt` for the raw
/// product. The map service only ever hands out the HTML one, so the readout has to be derived.
fn md_text_url(page: &str) -> Option<String> {
    let page = page.trim();
    let rest = page
        .strip_prefix("https://")
        .or_else(|| page.strip_prefix("http://"))?;
    // Upgraded to https on the way out: the service still advertises these links as plain http.
    Some(format!("https://{}.txt", rest.strip_suffix(".html")?))
}

/// Strip the WMO routing header off a raw SPC product, leaving the discussion itself.
///
/// The first four lines are `ZCZC`, the AWIPS/WMO ids and the UGC zone line — machine routing
/// nobody clicked a polygon to read. Anything unrecognized is returned whole rather than
/// truncated on a guess.
fn strip_wmo_header(text: &str) -> &str {
    match text.find("\nMesoscale Discussion") {
        Some(i) => text[i + 1..].trim_end(),
        None => text.trim_end(),
    }
}

/// Parse an SPC Mesoscale Discussion GeoJSON payload into features paired with the URL of each
/// one's bulletin text, which the payload itself does not carry.
pub fn parse_md(json: &str) -> anyhow::Result<Vec<(GeoFeature, Option<String>)>> {
    let [r, g, b] = DISCUSSION_RGB;
    let mut out = Vec::new();
    for_each_feature(json, |geom, props| {
        let str_of = |k: &str| props.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let name = str_of("name");
        // SPC publishes a tiny placeholder polygon when no discussions are active.
        if name.eq_ignore_ascii_case("NoArea") {
            return;
        }
        let title = if name.is_empty() {
            "Mesoscale Discussion".to_string()
        } else {
            format!("Mesoscale Discussion {name}")
        };
        let page = str_of("popupinfo");
        let detail = format!("{}\n\n{page}", str_of("folderpath"));
        let text_url = md_text_url(page);
        for poly in polygons_of(geom) {
            out.push((
                GeoFeature {
                    rings: poly,
                    fill: [r, g, b, 0],
                    stroke: [r, g, b, 167],
                    kind: FeatureKind::MesoDiscussion,
                    title: title.clone(),
                    detail: detail.clone(),
                    alert: None,
                },
                text_url.clone(),
            ));
        }
    })?;
    Ok(out)
}

/// Parse the watch layer's GeoJSON into features.
///
/// Tornado watches are red and severe thunderstorm watches yellow, the colors SPC itself uses,
/// and both are drawn faint: a watch covers whole states for hours and must not compete with the
/// warning polygons inside it.
pub fn parse_watches(json: &str) -> anyhow::Result<Vec<GeoFeature>> {
    let mut out = Vec::new();
    for_each_feature(json, |geom, props| {
        let str_of = |k: &str| props.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let prod = str_of("prod_type");
        let tornado = prod.starts_with("Tornado");
        // The service returns one row per county in a watch, so a single watch arrives as dozens
        // of features. They keep their own polygons — merging them would need a union — but they
        // share a title, and the number is what identifies the watch to a chaser.
        let number = str_of("event");
        let title = if number.is_empty() {
            prod.to_string()
        } else {
            format!("{prod} {number}")
        };
        let office = str_of("wfo");
        let expires = chrono::DateTime::parse_from_rfc3339(str_of("ends"))
            .ok()
            .map(|t| t.with_timezone(&chrono::Utc));
        let mut detail = String::new();
        for (label, key) in [("Until", "ends"), ("Issued", "issuance"), ("Office", "wfo")] {
            let v = str_of(key);
            if !v.is_empty() {
                detail.push_str(&format!("{label}: {v}\n"));
            }
        }
        detail.push_str(str_of("url"));
        for poly in polygons_of(geom) {
            out.push(GeoFeature {
                rings: poly,
                fill: if tornado {
                    [230, 40, 40, 20]
                } else {
                    [230, 200, 30, 18]
                },
                stroke: if tornado {
                    [230, 40, 40, 235]
                } else {
                    [230, 200, 30, 235]
                },
                kind: FeatureKind::WatchBox,
                title: title.clone(),
                detail: detail.clone(),
                alert: Some(AlertInfo {
                    id: format!("spc-watch-{prod}-{number}"),
                    event: title.clone(),
                    headline: if office.is_empty() {
                        "NOAA Storm Prediction Center".into()
                    } else {
                        format!("Issued by {office}")
                    },
                    area: String::new(),
                    description: String::new(),
                    instruction: String::new(),
                    provenance: Some(crate::overlay::AlertProvenance::new("NOAA Storm Prediction Center",
                        if office.is_empty() { "NOAA Storm Prediction Center" } else { office })),
                    sent_at: None,
                    timing: None,
                    expires,
                    max_hail_in: None,
                    max_wind: None,
                    tornado_detection: None,
                    damage_threat: None,
                    source: None,
                    motion: None,
                    references: Vec::new(),
                    statement_headline: None,
                    county_codes: Vec::new(), nws_inline: false,
                    vtec: None,
                }),
            });
        }
    })?;
    Ok(out)
}

/// Fetch the watches in effect.
pub async fn fetch_watches(client: &reqwest::Client) -> anyhow::Result<Vec<GeoFeature>> {
    let body = client
        .get(crate::net::fetch_url(WATCH_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let mut features = parse_watches(&body)?;
    let urls: std::collections::BTreeSet<String> = features
        .iter()
        .filter_map(|feature| {
            feature
                .detail
                .lines()
                .find(|line| line.starts_with("https://api.weather.gov/alerts/"))
                .map(str::to_owned)
        })
        .collect();
    let bulletins: std::collections::HashMap<String, AlertInfo> = stream::iter(urls)
        .map(|url| async move {
            let text = client
                .get(crate::net::fetch_url(&url))
                .timeout(crate::net::FEED_TIMEOUT)
                .header("User-Agent", USER_AGENT)
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?
                .text()
                .await
                .ok()?;
            Some((url, crate::alerts::parse_alert_info(&text).ok()?))
        })
        .buffer_unordered(4)
        .filter_map(async move |item| item)
        .collect()
        .await;
    for feature in &mut features {
        let Some((url, bulletin)) = bulletins
            .iter()
            .find(|(url, _)| feature.detail.lines().any(|line| line == url.as_str()))
        else {
            continue;
        };
        let mut bulletin = bulletin.clone();
        bulletin.event = feature.title.clone();
        feature.detail = format!("{}\n\n{}", bulletin.description, url);
        feature.alert = Some(bulletin);
    }
    Ok(features)
}

/// Fetch the categorical outlook for `day` (1–3), or the severe probability for a Day 4–8.
pub async fn fetch_outlook(client: &reqwest::Client, day: u8) -> anyhow::Result<Vec<GeoFeature>> {
    fetch_outlook_kind(client, day, OutlookKind::Categorical).await
}

/// Fetch the displayed layer. Days 4–8 use the single combined severe probability product.
pub async fn fetch_outlook_kind(
    client: &reqwest::Client,
    day: u8,
    kind: OutlookKind,
) -> anyhow::Result<Vec<GeoFeature>> {
    Ok(fetch_outlook_layer(client, day, kind).await?.features)
}

pub async fn fetch_outlook_layer(
    client: &reqwest::Client,
    day: u8,
    kind: OutlookKind,
) -> anyhow::Result<OutlookLayer> {
    let kind = if day >= 4 { OutlookKind::Severe } else { kind };
    anyhow::ensure!(
        match kind {
            OutlookKind::Categorical => (1..=3).contains(&day),
            OutlookKind::Severe => (3..=8).contains(&day),
            _ => (1..=2).contains(&day),
        },
        "SPC does not issue this product for Day {day}"
    );
    let slug = kind.slug();
    let url = format!("{OUTLOOK_BASE}/day{day}otlk_{slug}.lyr.geojson");
    let body = client
        .get(crate::net::fetch_url(&url))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_outlook_layer(&body, day, kind)
}

/// Fetch one MCD's bulletin text. `None` on any failure: a discussion whose text will not load
/// still has a polygon worth drawing, and the URL stays in the detail either way.
async fn fetch_md_text(client: &reqwest::Client, url: &str) -> Option<String> {
    let body = client
        .get(crate::net::fetch_url(url))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    Some(strip_wmo_header(&body).to_string())
}

/// Fetch active Mesoscale Discussions, each with its full bulletin text.
///
/// The GeoJSON carries a link and nothing else, so clicking a discussion used to show a URL. The
/// text is a second request per discussion, done here rather than on click so the popup opens
/// with the readout already in it.
pub async fn fetch_mesoscale_discussions(
    client: &reqwest::Client,
) -> anyhow::Result<Vec<GeoFeature>> {
    let body = client
        .get(crate::net::fetch_url(MD_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    // ponytail: sequential, and cached per URL because one MultiPolygon MD yields several
    // features sharing a bulletin. A handful are active at once even on an outbreak day; reach
    // for join_all only if that stops being true.
    let mut texts: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for (mut feature, url) in parse_md(&body)? {
        if let Some(url) = url {
            if !texts.contains_key(&url) {
                if let Some(text) = fetch_md_text(client, &url).await {
                    texts.insert(url.clone(), text);
                }
            }
            if let Some(text) = texts.get(&url) {
                feature.detail = format!("{text}\n\n{}", feature.detail);
            } else {
                feature.detail = format!(
                    "Official discussion text is temporarily unavailable.\n\n{}",
                    feature.detail
                );
            }
        }
        out.push(feature);
    }
    Ok(out)
}

/// Kind of a local storm report (drives the marker color/label).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Tornado,
    Wind,
    Hail,
    Flood,
    /// Anything else the LSR feed carries (funnel cloud, waterspout, dust, …).
    Other,
}

impl ReportKind {
    pub fn label(self) -> &'static str {
        match self {
            ReportKind::Tornado => "Tornado",
            ReportKind::Wind => "Wind",
            ReportKind::Hail => "Hail",
            ReportKind::Flood => "Flood",
            ReportKind::Other => "Storm",
        }
    }
}

/// One SPC local storm report (today's preliminary log).
#[derive(Debug, Clone)]
pub struct StormReport {
    pub kind: ReportKind,
    pub lat: f64,
    pub lon: f64,
    /// Full UTC observation time for playback, when supplied by the source.
    pub valid_time: Option<chrono::DateTime<chrono::Utc>>,
    pub issued_at: Option<chrono::DateTime<chrono::Utc>>,
    pub product_id: Option<String>,
    pub source: Option<String>,
    pub wfo: Option<String>,
    pub qualifier: Option<String>,
    /// Short UTC time for report labels.
    pub time: String,
    /// F-scale, wind speed, or hail size column, as issued.
    pub magnitude: String,
    pub location: String,
    pub county: String,
    pub state: String,
    pub comments: String,
}

impl StormReport {
    pub fn known_at(&self, at: chrono::DateTime<chrono::Utc>) -> bool {
        self.valid_time.is_some_and(|valid| valid <= at)
            && self.issued_at.is_some_and(|issued| issued <= at)
    }
}

// The SPC `today.csv` daily-log fetcher lived here; superseded by the live IEM LSR feed in
// [`crate::lsr`] (same [`StormReport`] type, minutes-fresh, archive-capable).

#[cfg(test)]
mod tests {
    #[test]
    fn no_active_discussions_placeholder_is_not_a_discussion() {
        let empty = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"NoArea"},"geometry":{"type":"Polygon","coordinates":[[[-97.71,39.92],[-97.711,39.92],[-97.711,39.921],[-97.71,39.92]]]}}]}"#;
        assert!(super::parse_md(empty).unwrap().is_empty());
    }

    use super::*;

    #[test]
    fn a_discussion_link_becomes_its_bulletin_url() {
        // What the map service actually hands out, plain http and all.
        assert_eq!(
            md_text_url("http://www.spc.noaa.gov/products/md/md2032.html").as_deref(),
            Some("https://www.spc.noaa.gov/products/md/md2032.txt")
        );
        assert_eq!(md_text_url(""), None);
        assert_eq!(
            md_text_url("www.spc.noaa.gov/products/md/md2032.html"),
            None
        );
        assert_eq!(
            md_text_url("https://www.spc.noaa.gov/products/md/md2032"),
            None
        );
    }

    #[test]
    fn the_readout_starts_at_the_discussion_not_the_routing_header() {
        let raw = "ZCZC SPCSWOMCD ALL\nACUS11 KWNS 190154 \nSPC MCD 190154 \nSDZ000-190330-\n\n\
                   Mesoscale Discussion 2032\nNWS Storm Prediction Center Norman OK\n\nSUMMARY...\
                   hail\n";
        let out = strip_wmo_header(raw);
        assert!(out.starts_with("Mesoscale Discussion 2032"), "{out}");
        assert!(out.ends_with("hail"), "{out}");
        // A product that doesn't look like an MCD comes back whole rather than half-eaten.
        assert_eq!(strip_wmo_header("something else\n"), "something else");
    }

    #[test]
    fn parsing_a_discussion_yields_the_url_the_text_fetch_needs() {
        let json = r##"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "properties":{"name":"MD 2032","folderpath":"MD 2032 Active Till 0330 UTC",
                           "popupinfo":"http://www.spc.noaa.gov/products/md/md2032.html"},
             "geometry":{"type":"Polygon","coordinates":[[[-98.0,35.0],[-97.0,35.0],[-97.0,36.0],[-98.0,35.0]]]}}
        ]}"##;
        let out = parse_md(json).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0.title, "Mesoscale Discussion MD 2032");
        assert_eq!(out[0].0.kind, FeatureKind::MesoDiscussion);
        assert_eq!(out[0].0.stroke, [209, 161, 255, 167]);
        assert_eq!(out[0].0.fill, [209, 161, 255, 0]);
        assert_eq!(
            out[0].1.as_deref(),
            Some("https://www.spc.noaa.gov/products/md/md2032.txt")
        );
    }

    #[test]
    fn parses_outlook_with_own_color() {
        let json = r##"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-100,35],[-98,35],[-98,37],[-100,35]]]},
             "properties":{"LABEL":"ENH","LABEL2":"Enhanced Risk","fill":"#E6985A","VALID":"today"}}]}"##;
        let feats = parse_outlook(json, 1).unwrap();
        assert_eq!(feats.len(), 1);
        assert_eq!(feats[0].kind, FeatureKind::ConvectiveOutlook);
        assert_eq!(feats[0].stroke, [230, 152, 90, 230]);
        assert_eq!(feats[0].title, "Day 1: ENH");
        assert!(feats[0].detail.contains("Category: Enhanced Risk"));
    }

    #[test]
    fn parses_probabilistic_outlook_with_sig() {
        let json = r##"{"type":"FeatureCollection","features":[
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-100,35],[-98,35],[-98,37],[-100,35]]]},
             "properties":{"LABEL":"0.05","fill":"#8B4726","VALID":"today"}},
            {"type":"Feature",
             "geometry":{"type":"Polygon","coordinates":[[[-99,35],[-98,35],[-98,36],[-99,35]]]},
             "properties":{"LABEL":"SIGN","VALID":"today"}}]}"##;
        let feats = parse_outlook_kind(json, 1, OutlookKind::Tornado).unwrap();
        assert_eq!(feats.len(), 2);
        assert_eq!(feats[0].title, "Day 1 Tornado: 5%");
        assert_eq!(feats[0].stroke, [139, 71, 38, 230]);
        assert_eq!(feats[1].title, "Day 1 Tornado: SIG");
        assert_eq!(feats[1].fill, [0, 0, 0, 60]);
    }

    #[test]
    fn conditional_intensity_is_not_a_zero_percent_probability() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[-100,35],[-98,35],[-98,37],[-100,35]]]},
             "properties":{"LABEL":"CIG1","LABEL2":"Tornado Conditional Intensity Group 1 Risk"}}]}"#;
        let features = parse_outlook_kind(json, 2, OutlookKind::Tornado).unwrap();
        assert_eq!(features[0].title, "Day 2 Tornado: CIG1");
        assert!(!features[0].detail.contains('%'));
    }

    fn contour(label: &str, outer: i32, hole: Option<i32>) -> serde_json::Value {
        let ring = |r: i32| vec![[-r, -r], [r, -r], [r, r], [-r, r], [-r, -r]];
        let mut rings = vec![ring(outer)];
        rings.extend(hole.map(ring));
        serde_json::json!({"type":"Feature","properties":{"ISSUE":"202612041730",
            "VALID":"202612051200","EXPIRE":"202612061200","FORECASTER":"Kerr","LABEL":label},
            "geometry":{"type":"Polygon","coordinates":rings}})
    }

    fn parsed_layer(
        kind: OutlookKind,
        features: Vec<serde_json::Value>,
    ) -> anyhow::Result<OutlookLayer> {
        let json = serde_json::json!({"type":"FeatureCollection","features":features}).to_string();
        parse_outlook_layer(&json, 2, kind)
    }

    #[test]
    fn strongest_covering_category_wins_and_holes_are_excluded() {
        let layer = parsed_layer(
            OutlookKind::Categorical,
            vec![
                contour("ENH", 3, Some(1)),
                contour("TSTM", 8, None),
                contour("SLGT", 4, None),
            ],
        )
        .unwrap();
        let point = layer.at(2.0, 0.0);
        assert_eq!(point.category, Some("Enhanced risk"));
        assert_eq!(point.feature_index, Some(0));
        assert_eq!(layer.at(0.0, 0.0).category_code, Some("SLGT"));
        assert_eq!(layer.at(6.0, 0.0).category_code, Some("TSTM"));
        assert_eq!(layer.at(9.0, 0.0).category, None);
    }

    #[test]
    fn category_can_come_from_the_secondary_label() {
        for (description, expected) in [
            ("SLGT", "SLGT"),
            ("General Thunderstorms Risk", "TSTM"),
            ("Enhanced Risk of Severe Thunderstorms", "ENH"),
        ] {
            let mut feature = contour("", 1, None);
            feature["properties"]["LABEL2"] = description.into();
            let layer = parsed_layer(OutlookKind::Categorical, vec![feature]).unwrap();
            assert_eq!(layer.at(0.0, 0.0).category_code, Some(expected));
        }
    }

    #[test]
    fn probability_and_conditional_intensity_are_independent_at_the_point() {
        let layer = parsed_layer(
            OutlookKind::Tornado,
            vec![
                contour("CIG2", 1, None),
                contour("0.10", 2, None),
                contour("0.02", 5, None),
                contour("CIG1", 3, None),
            ],
        )
        .unwrap();
        let inner = layer.at(0.0, 0.0);
        assert_eq!((inner.percent, inner.feature_index), (Some(10), Some(1)));
        assert_eq!(
            inner.intensity.as_deref(),
            Some("Conditional intensity group 2")
        );
        let outer = layer.at(4.0, 0.0);
        assert_eq!((outer.percent, outer.intensity), (Some(2), None));
        assert_eq!(layer.at(6.0, 0.0).percent, None);
        for label in ["CIG4", "unknown", "NaN", "-0.05", "5"] {
            assert!(parsed_layer(OutlookKind::Tornado, vec![contour(label, 3, None)]).is_err());
        }
    }

    #[test]
    fn empty_operational_outlook_retains_issuance_and_official_all_area_statement() {
        let mut empty = contour("Less Than 2% All Areas", 1, None);
        empty["geometry"] = serde_json::json!({"type":"GeometryCollection","geometries":[]});
        let layer = parsed_layer(OutlookKind::Tornado, vec![empty.clone()]).unwrap();
        assert!(layer.features.is_empty());
        assert_eq!(layer.area_status.as_deref(), Some("Less Than 2% All Areas"));
        let point = layer.at(-96.61, 33.64);
        assert_eq!(point.area_status.as_deref(), Some("Less Than 2% All Areas"));
        assert_eq!(point.percent, None);
        let actual = layer.issuance.as_ref().unwrap();
        assert_eq!(actual.issued.to_rfc3339(), "2026-12-04T17:30:00+00:00");
        let other = contour("0.05", 3, None);
        let matching = parsed_layer(OutlookKind::Tornado, vec![other.clone()]).unwrap();
        assert!(actual.same_cycle(matching.issuance.as_ref().unwrap()));
        empty["properties"]["ISSUE"] = "202612040800".into();
        let earlier = parsed_layer(OutlookKind::Tornado, vec![empty.clone()]).unwrap();
        assert!(!actual.same_cycle(earlier.issuance.as_ref().unwrap()));
        assert!(parsed_layer(OutlookKind::Tornado, vec![other, empty]).is_err());
    }

    #[test]
    fn hex_parse() {
        assert_eq!(hex_rgb("#ff8800"), Some([255, 136, 0]));
        assert_eq!(hex_rgb("bad"), None);
    }

    #[test]
    fn watches_parse_with_spc_colors_and_a_watch_number() {
        // Trimmed from a live response: one row per county, product name and number in props.
        let json = r#"{"type":"FeatureCollection","features":[
          {"type":"Feature",
           "geometry":{"type":"Polygon","coordinates":[[[-100.0,48.0],[-101.0,48.0],[-101.0,49.0],[-100.0,48.0]]]},
           "properties":{"prod_type":"Tornado Watch","event":"0638","wfo":"KOUN",
                         "ends":"2026-08-30T23:00:00-05:00","issuance":"2026-08-30T17:00:00-05:00",
                         "url":"https://api.weather.gov/alerts/x"}},
          {"type":"Feature",
           "geometry":{"type":"Polygon","coordinates":[[[-90.0,38.0],[-91.0,38.0],[-91.0,39.0],[-90.0,38.0]]]},
           "properties":{"prod_type":"Severe Thunderstorm Watch","event":"0637","wfo":"KBIS"}}]}"#;
        let f = parse_watches(json).unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].title, "Tornado Watch 0638");
        assert_eq!(f[0].kind, FeatureKind::WatchBox);
        assert_eq!(f[0].stroke, [230, 40, 40, 235]);
        assert!(f[0].detail.contains("Until: 2026-08-30T23:00:00-05:00"));
        // These six fields are exactly what `WATCH_URL` asks for by name instead of `*`. Drop one
        // from the query and this goes red, where the map would just quietly lose a line of detail.
        assert!(f[0].detail.contains("Issued: 2026-08-30T17:00:00-05:00"));
        assert!(f[0].detail.contains("Office: KOUN"));
        assert!(f[0].detail.contains("https://api.weather.gov/alerts/x"));
        let alert = f[0].alert.as_ref().expect("watch uses alert card");
        assert_eq!(alert.event, "Tornado Watch 0638");
        assert_eq!(alert.headline, "Issued by KOUN");
        assert!(alert.expires.is_some());
        assert_eq!(f[1].title, "Severe Thunderstorm Watch 0637");
        assert!(f[1].alert.is_some());
        assert_eq!(f[1].stroke, [230, 200, 30, 235]);
        // A watch is a backdrop for the warnings inside it, so both fills stay nearly clear.
        assert!(f.iter().all(|x| x.fill[3] < 30));
    }
}
