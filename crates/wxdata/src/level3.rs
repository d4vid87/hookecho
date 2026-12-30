//! Level 3 storm-cell products: fetch, decode, and project cell positions + SCIT forecast
//! tracks to lon/lat for the clickable-overlay and storm-attributes layers.
//!
//! Uses the from-scratch [`nexrad_level3`] decoder. Sources:
//! - **NST** (storm tracking, Unidata bucket, archive-capable): cell dots, plus the tabular
//!   `STORM POSITION/FORECAST` table (current AZ/RAN, movement, 15/30/45/60-min forecast, error)
//!   and the graphic `DBZM HGT` block (max dBZ + height).
//! - **NMD** (mesocyclone, Unidata): TVS / mesocyclone detections.
//! - **SS** (storm structure) and **HI** (hail) via the tgftp `sn.last` feed — the Unidata
//!   bucket stopped carrying these products in ~2021. tgftp payloads are the same WMO container
//!   but are not zlib-compressed; the decoder's zlib sniff-fallback handles both.
//!
//! Tabular parsers are token-walkers (not fixed columns) so they survive RPG-build column drift
//! and page splits; an unparsed row degrades to `None` and never panics.

use crate::field::{
    DataClass, DataStamp, FieldDescriptor, FieldFamily, FieldFrame, FieldId, MissingData,
    QualitySummary, SamplingPolicy, ValueKind,
};
use nexrad_level3::{decode, Level3Product};
mod storms;
pub use storms::{fetch_storm_scans, StormScan};

pub static VIL_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.vil"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Vertically integrated liquid",
    short_name: "VIL",
    search_aliases: &["hail", "liquid"],
    units: "kg m-2",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.vil",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static ECHO_TOPS_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.echo-tops"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Enhanced echo tops",
    short_name: "Echo tops",
    search_aliases: &["storm top", "EET"],
    units: "kft",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.echo-tops",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static SRM_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.storm-relative-velocity"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Storm-relative velocity",
    short_name: "SRM",
    search_aliases: &["storm rotation", "N0S", "SRV"],
    units: "kt",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.storm-relative-velocity",
    sampling: SamplingPolicy::Nearest,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static HCA_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.hydrometeor-class"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Hydrometeor classification",
    short_name: "HCA",
    search_aliases: &["precipitation type", "HHC"],
    units: "class",
    value_kind: ValueKind::Categorical,
    palette_key: "radar.level3.hydrometeor-class",
    sampling: SamplingPolicy::Nearest,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static DAA_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.daa"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Digital Accumulation Array",
    short_name: "DAA",
    search_aliases: &["radar one-hour precipitation", "digital rain accumulation"],
    units: "mm",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.daa",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static OHA_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.oha"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "One-Hour Precipitation Total",
    short_name: "OHA",
    search_aliases: &["one-hour accumulation", "radar precipitation total"],
    units: "mm",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.oha",
    sampling: SamplingPolicy::Nearest,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
pub static DSA_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("radar.level3.dsa"),
    source: "NEXRAD Level III",
    family: FieldFamily::Radar,
    display_name: "Digital Storm Total Precipitation",
    short_name: "DSA",
    search_aliases: &["radar storm total", "storm rainfall"],
    units: "mm",
    value_kind: ValueKind::Scalar,
    palette_key: "radar.level3.dsa",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: false,
    supports_difference: false,
};
use std::collections::HashMap;

const BUCKET: &str = "https://unidata-nexrad-level3.s3.amazonaws.com";
const TGFTP: &str = "https://tgftp.nws.noaa.gov/SL.us008001/DF.of/DC.radar";

/// What a clickable storm marker represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellKind {
    #[default]
    Storm,
    Hail,
    Meso,
}

/// A forecast track point (SCIT position at `minutes` in the future).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackPoint {
    pub minutes: u16,
    pub lon: f64,
    pub lat: f64,
}

/// A clickable storm-cell marker with typed SCIT attributes. All attribute fields are optional
/// (a product may be missing, or a row unparsable) and render as `—`.
#[derive(Debug, Clone, Default)]
pub struct Cell {
    /// Timestamp of the NST scan, used as the origin of forecast arrival times.
    pub time: Option<chrono::DateTime<chrono::Utc>>,
    pub kind: CellKind,
    pub lon: f64,
    pub lat: f64,
    /// SCIT cell id (e.g. "O7"); empty for a standalone detection with no parent cell.
    pub id: String,
    /// Display title (id for storm cells, kind label for standalone detections).
    pub title: String,
    // Current position (from the STORM POSITION/FORECAST table).
    pub az_deg: Option<f32>,
    pub range_nm: Option<f32>,
    // Movement. `mvt_deg` is the bearing the cell is moving TOWARD (0 = north, clockwise);
    // the P58 tabular table gives direction-from, so the parser flips it once.
    pub mvt_deg: Option<f32>,
    pub mvt_kt: Option<f32>,
    // Intensity & structure.
    pub max_dbz: Option<f32>,
    pub max_dbz_hgt_kft: Option<f32>,
    pub top_kft: Option<f32>,
    /// Enhanced echo top at the centroid in kft MSL, and the product's lower-bound flag.
    /// This is distinct from the cell-structure top reported by product 62.
    pub echo_top: Option<(f32, bool)>,
    pub base_kft: Option<f32>,
    /// The cell base is below the lowest tilt (`<` marker in the structure table).
    pub base_below: bool,
    pub vil: Option<f32>,
    // Hail potential.
    pub poh: Option<i32>,
    pub posh: Option<i32>,
    pub hail_in: Option<f32>,
    pub hail_below: bool,
    // Features.
    pub tvs: Option<String>,
    pub meso: Option<String>,
    // Error metrics (nm).
    pub fcst_err_nm: Option<f32>,
    pub mean_err_nm: Option<f32>,
    /// SCIT forecast track (15/30/45/60-min positions).
    pub track: Vec<TrackPoint>,
    /// SCIT past-position polyline in `(lon, lat)` (oldest→current), from symbology packet 23.
    pub past_track: Vec<(f64, f64)>,
}

impl Cell {
    pub(crate) fn new(kind: CellKind, lon: f64, lat: f64, id: String, title: String) -> Self {
        Cell {
            time: None,
            kind,
            lon,
            lat,
            id,
            title,
            az_deg: None,
            range_nm: None,
            mvt_deg: None,
            mvt_kt: None,
            max_dbz: None,
            max_dbz_hgt_kft: None,
            top_kft: None,
            echo_top: None,
            base_kft: None,
            base_below: false,
            vil: None,
            poh: None,
            posh: None,
            hail_in: None,
            hail_below: false,
            tvs: None,
            meso: None,
            fcst_err_nm: None,
            mean_err_nm: None,
            track: Vec::new(),
            past_track: Vec::new(),
        }
    }

    /// A plain-text attribute summary (used for standalone-marker / generic detail popups).
    pub fn summary(&self) -> String {
        let mut s = String::new();
        let f = |v: Option<f32>, u: &str| {
            v.map(|x| format!("{x:.1}{u}"))
                .unwrap_or_else(|| "—".into())
        };
        if let (Some(a), Some(r)) = (self.az_deg, self.range_nm) {
            s.push_str(&format!("Position: {a:.0}° / {r:.0} nm\n"));
        }
        if let (Some(d), Some(k)) = (self.mvt_deg, self.mvt_kt) {
            s.push_str(&format!("Movement: {d:.0}° @ {k:.0} kt\n"));
        }
        if self.max_dbz.is_some() {
            s.push_str(&format!(
                "Max reflectivity: {} @ {}\n",
                f(self.max_dbz, " dBZ"),
                f(self.max_dbz_hgt_kft, " kft")
            ));
        }
        if self.top_kft.is_some() || self.base_kft.is_some() {
            s.push_str(&format!(
                "Top / base: {} / {}\n",
                f(self.top_kft, " kft"),
                f(self.base_kft, " kft")
            ));
        }
        if self.vil.is_some() {
            s.push_str(&format!("Cell-based VIL: {}\n", f(self.vil, " kg/m²")));
        }
        if self.poh.is_some() || self.posh.is_some() {
            s.push_str(&format!(
                "POH / POSH: {} / {}%\n",
                self.poh
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into()),
                self.posh
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".into())
            ));
        }
        if let Some(h) = self.hail_in {
            let bound = if self.hail_below { "<" } else { "" };
            s.push_str(&format!("Max hail size: {bound}{h:.2} in\n"));
        }
        if let Some(t) = &self.tvs {
            s.push_str(&format!("TVS: {t}\n"));
        }
        if let Some(m) = &self.meso {
            s.push_str(&format!("Mesocyclone: {m}\n"));
        }
        s.trim_end().to_string()
    }
}

/// The 3-letter Level 3 site id (drop a leading `K` from CONUS ICAO ids: `KTLX` -> `TLX`).
fn l3_site(site: &str) -> String {
    match site.strip_prefix('K') {
        Some(rest) if rest.len() == 3 => rest.to_string(),
        _ => site.to_string(),
    }
}

/// Mesocyclone/TVS (NMD) detection at a geographic position.
struct MesoFeat {
    lon: f64,
    lat: f64,
    kind: String,
}

/// Association radius: fold a meso detection into the nearest storm cell within this range.
const MERGE_KM: f64 = 10.0;

/// Fetch storm cells (NST) + structure (SS) + hail (HI) + mesocyclones (NMD) for `site` and merge
/// them into one clickable marker per storm. Failed products are skipped (their fields stay `None`).
pub async fn fetch_cells(http: &reqwest::Client, site: &str) -> Vec<Cell> {
    let s3 = l3_site(site);

    // All four products are independent S3 round trips; serially they were the bulk of the wait
    // after a site switch.
    let (nst, ss_txt, hi_txt, nmd) = futures_util::join!(
        fetch_latest(http, &s3, "NST"),
        fetch_tgftp(http, &s3, "p62ss"),
        fetch_tgftp(http, &s3, "p59hi"),
        fetch_latest(http, &s3, "NMD"),
    );

    let storms = nst.map_or_else(Vec::new, |(p, _)| {
        tracking_cells(&p, ss_txt.as_ref(), hi_txt.as_ref(), None)
    });
    let mut meso = Vec::new();
    if let Some((p, _)) = nmd {
        let (lat0, lon0) = (p.lat as f64, p.lon as f64);
        for m in &p.meso {
            let (lon, lat) = offset_lonlat(lon0, lat0, m.x_km, m.y_km);
            meso.push(MesoFeat {
                lon,
                lat,
                kind: m.kind.clone(),
            });
        }
    }
    merge_meso(storms, meso)
}

fn tracking_cells(
    p: &Level3Product,
    ss: Option<&Level3Product>,
    hi: Option<&Level3Product>,
    eet: Option<&Level3Product>,
) -> Vec<Cell> {
    let mut storms: Vec<Cell> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let Some(time) = storms::volume_time(p) else { return storms };
    let same = |other: &Level3Product, code| other.code == code
        && other.lat == p.lat && other.lon == p.lon && storms::volume_time(other) == Some(time);
    let eet = eet.filter(|e| same(e, 135));
    {
        let (lat0, lon0) = (p.lat as f64, p.lon as f64);
        let fcst = parse_position_forecast(p.tabular.as_deref().unwrap_or_default());
        let dbz = parse_graphic_attrs(p.graphic.as_deref().unwrap_or_default());
        for c in &p.cells {
            let (lon, lat) = offset_lonlat(lon0, lat0, c.x_km, c.y_km);
            let mut cell = Cell::new(CellKind::Storm, lon, lat, c.id.clone(), c.id.clone());
            cell.time = Some(time);
            cell.echo_top = eet.and_then(|e| storms::echo_top(e, c.x_km, c.y_km));
            if let Some(pf) = fcst.get(&c.id) {
                cell.az_deg = Some(pf.az);
                cell.range_nm = Some(pf.range);
                cell.mvt_deg = Some(pf.mvt_deg);
                cell.mvt_kt = Some(pf.mvt_kt);
                cell.fcst_err_nm = Some(pf.fcst_err);
                cell.mean_err_nm = Some(pf.mean_err);
                cell.track = pf
                    .fcst
                    .iter()
                    .map(|&(min, az, rng)| {
                        let (lon, lat) = azran_lonlat(lon0, lat0, az, rng);
                        TrackPoint {
                            minutes: min,
                            lon,
                            lat,
                        }
                    })
                    .collect();
            }
            if let Some(&(d, h)) = dbz.get(&c.id) {
                cell.max_dbz = Some(d);
                cell.max_dbz_hgt_kft = Some(h);
            }
            by_id.insert(c.id.clone(), storms.len());
            storms.push(cell);
        }
        // Packet 23 starts at the current centroid, on the same quarter-km
        // grid as packet 15. Reject ambiguous matches rather than borrowing
        // another storm's path, and store history in chronological order.
        for poly in &p.past_tracks {
            let Some(&centroid) = poly.first() else { continue };
            let mut matches = p.cells.iter().enumerate().filter(|(_, c)| (c.x_km, c.y_km) == centroid);
            let Some((index, _)) = matches.next() else { continue };
            if matches.next().is_some() { continue; }
            storms[index].past_track = poly
                .iter()
                .rev()
                .map(|&(x, y)| offset_lonlat(lon0, lat0, x, y))
                .collect();
        }
    }

    if let Some(p) = ss.filter(|s| same(s, 62)) {
        for (id, ss) in parse_storm_structure(p.raw_text.as_deref().unwrap_or_default()) {
            if let Some(&i) = by_id.get(&id) {
                storms[i].base_kft = ss.base;
                storms[i].base_below = ss.base_below;
                storms[i].top_kft = ss.top;
                storms[i].vil = ss.vil;
                if storms[i].max_dbz.is_none() {
                    storms[i].max_dbz = ss.max_ref;
                }
            }
        }
    }

    if let Some(p) = hi.filter(|h| same(h, 59)) {
        for (id, h) in parse_hail(p.raw_text.as_deref().unwrap_or_default()) {
            if let Some(&i) = by_id.get(&id) {
                storms[i].poh = h.poh;
                storms[i].posh = h.posh;
                storms[i].hail_in = h.hail_in;
                storms[i].hail_below = h.below;
            }
        }
    }

    storms
}

/// Great-circle-ish distance in km between two lon/lat points (flat-earth, fine at radar range).
fn dist_km(lon1: f64, lat1: f64, lon2: f64, lat2: f64) -> f64 {
    let dlat = (lat2 - lat1) * 111.32;
    let dlon = (lon2 - lon1) * 111.32 * lat1.to_radians().cos();
    (dlat * dlat + dlon * dlon).sqrt()
}

/// Index of the nearest storm within [`MERGE_KM`] of `(lon, lat)`, if any.
fn nearest_storm(storms: &[Cell], lon: f64, lat: f64) -> Option<usize> {
    storms
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == CellKind::Storm)
        .map(|(i, c)| (i, dist_km(lon, lat, c.lon, c.lat)))
        .filter(|(_, d)| *d <= MERGE_KM)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Fold meso/TVS detections into the nearest storm cell (within [`MERGE_KM`]); unmatched
/// detections become standalone markers. Pure so it can be unit-tested without the network.
fn merge_meso(mut storms: Vec<Cell>, meso: Vec<MesoFeat>) -> Vec<Cell> {
    for m in meso {
        let is_tvs = m.kind.contains("TVS");
        match nearest_storm(&storms, m.lon, m.lat) {
            Some(i) => {
                if is_tvs {
                    storms[i].tvs = Some(m.kind);
                } else {
                    storms[i].meso = Some(m.kind);
                }
            }
            None => {
                let mut c = Cell::new(CellKind::Meso, m.lon, m.lat, String::new(), m.kind.clone());
                if is_tvs {
                    c.tvs = Some(m.kind);
                } else {
                    c.meso = Some(m.kind);
                }
                storms.push(c);
            }
        }
    }
    storms
}

/// Radar-relative km east/north to lon/lat (small-offset flat-earth; fine at radar range).
fn offset_lonlat(lon0: f64, lat0: f64, x_km: f32, y_km: f32) -> (f64, f64) {
    let lat = lat0 + y_km as f64 / 111.32;
    let lon = lon0 + x_km as f64 / (111.32 * lat0.to_radians().cos().max(0.01));
    (lon, lat)
}

/// Compass azimuth (deg, 0 = north, clockwise) + range (nm) to lon/lat, relative to the radar.
fn azran_lonlat(lon0: f64, lat0: f64, az_deg: f32, range_nm: f32) -> (f64, f64) {
    let r_km = range_nm * 1.852;
    let a = (az_deg as f64).to_radians();
    let x_km = (r_km as f64 * a.sin()) as f32;
    let y_km = (r_km as f64 * a.cos()) as f32;
    offset_lonlat(lon0, lat0, x_km, y_km)
}

// --- Tabular / graphic parsers (token-walk, tolerant) -----------------------------------------

/// A whitespace field: a numeric pair (`294/ 83`), or a forecast-gap marker.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Pair(f32, f32),
    NoData,
    New,
}

/// True if `tok` looks like a SCIT cell id (two alphanumerics with at least one letter+digit).
fn is_cell_id(tok: &str) -> bool {
    tok.len() == 2
        && tok.chars().all(|c| c.is_ascii_alphanumeric())
        && tok.chars().any(|c| c.is_ascii_digit())
        && tok.chars().any(|c| c.is_ascii_alphabetic())
}

/// Collapse `294/ 83` (any run of spaces after the slash) into `294/83` so slash pairs survive
/// whitespace tokenizing.
fn collapse_slashes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '/' {
            while chars.peek() == Some(&' ') {
                chars.next();
            }
        }
    }
    out
}

/// Parse a collapsed line's whitespace tokens into ordered [`Field`]s (one per data column).
fn fields_of(line: &str) -> Vec<Field> {
    let mut out = Vec::new();
    for tok in collapse_slashes(line).split_whitespace() {
        if let Some((a, b)) = tok.split_once('/') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                out.push(Field::Pair(a, b));
                continue;
            }
        }
        match tok {
            "NEW" => out.push(Field::New),
            "DATA" => out.push(Field::NoData), // the leading "NO" is ignored
            _ => {}
        }
    }
    out
}

struct PosFcst {
    az: f32,
    range: f32,
    mvt_deg: f32,
    mvt_kt: f32,
    fcst: Vec<(u16, f32, f32)>,
    fcst_err: f32,
    mean_err: f32,
}

/// Parse the `STORM POSITION/FORECAST` table into per-cell current position, movement, forecast
/// track (15/30/45/60 min), and error metrics.
fn parse_position_forecast(tabular: &str) -> HashMap<String, PosFcst> {
    let mut out = HashMap::new();
    for line in tabular.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        // Rows look like: `P  O7  294/ 83  202/ 15  297/ 83 ...  0.5/ 0.6`.
        let id = toks.iter().find(|t| is_cell_id(t));
        let Some(&id) = id else { continue };
        let fields = fields_of(line);
        // cur, mvt, f15, f30, f45, f60, err = 7 columns.
        if fields.len() < 7 {
            continue;
        }
        let Field::Pair(az, range) = fields[0] else {
            continue;
        };
        let Field::Pair(mvt_deg, mvt_kt) = fields[1] else {
            continue;
        };
        // P58 encodes MOVEMENT as direction-FROM (meteorological convention, like a wind):
        // a cell moving due east is listed as 270°. Everything downstream (arrival cones,
        // chase HUD, rain-arrival, follow prediction) treats mvt_deg as the bearing the cell
        // moves TOWARD, so flip it here once. Verified against real products — e.g. O7 in
        // the test table below moves ~022° while the raw table says 202°.
        let mvt_deg = (mvt_deg + 180.0).rem_euclid(360.0);
        let mut fcst = Vec::new();
        for (slot, min) in [15u16, 30, 45, 60].iter().enumerate() {
            if let Field::Pair(a, r) = fields[2 + slot] {
                fcst.push((*min, a, r));
            }
        }
        let Field::Pair(fcst_err, mean_err) = fields[6] else {
            continue;
        };
        out.insert(
            id.to_string(),
            PosFcst {
                az,
                range,
                mvt_deg,
                mvt_kt,
                fcst,
                fcst_err,
                mean_err,
            },
        );
    }
    out
}

/// Parse the graphic `STORM ID` / `DBZM HGT` block into per-cell (max dBZ, height kft).
fn parse_graphic_attrs(graphic: &str) -> HashMap<String, (f32, f32)> {
    let mut out = HashMap::new();
    let mut pending: Vec<String> = Vec::new();
    for line in graphic.lines() {
        if line.contains("STORM ID") {
            pending = line
                .split_whitespace()
                .filter(|t| is_cell_id(t))
                .map(String::from)
                .collect();
        } else if line.contains("DBZM") {
            let nums: Vec<f32> = line
                .split_whitespace()
                .filter_map(|t| t.parse::<f32>().ok())
                .collect();
            for (i, id) in pending.iter().enumerate() {
                if let (Some(&d), Some(&h)) = (nums.get(i * 2), nums.get(i * 2 + 1)) {
                    out.insert(id.clone(), (d, h));
                }
            }
            pending.clear();
        }
    }
    out
}

struct StructAttr {
    base: Option<f32>,
    base_below: bool,
    top: Option<f32>,
    vil: Option<f32>,
    max_ref: Option<f32>,
}

/// Parse the `STORM STRUCTURE` table: per-cell base/top/VIL/max-ref (tolerating `< n.n` bases).
fn parse_storm_structure(tabular: &str) -> HashMap<String, StructAttr> {
    let mut out = HashMap::new();
    for line in tabular.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.first() != Some(&"P") || toks.get(1).map(|t| !is_cell_id(t)).unwrap_or(true) {
            continue;
        }
        // After id, skip the AZRAN pair; then base(<) top VIL maxref height.
        let mut nums: Vec<f32> = Vec::new();
        let mut base_below = false;
        let mut rest = toks[2..].iter().peekable();
        // Drop the AZRAN pair token(s) (`294/` `83` or `294/83`).
        if let Some(t) = rest.peek() {
            if t.contains('/') {
                let t = rest.next().unwrap();
                if !t.ends_with('/') {
                    // combined `294/83` — nothing more to drop
                } else {
                    rest.next(); // the bare range number
                }
            }
        }
        let mut want_below_num = false;
        for &t in rest {
            if t == "<" {
                if nums.is_empty() {
                    base_below = true;
                }
                want_below_num = true;
                continue;
            }
            let s = t.strip_prefix('<').inspect(|_| {
                if nums.is_empty() {
                    base_below = true;
                }
            });
            let s = s.unwrap_or(t);
            if let Ok(v) = s.parse::<f32>() {
                nums.push(v);
                want_below_num = false;
            } else if want_below_num {
                want_below_num = false;
            }
        }
        if nums.is_empty() {
            continue;
        }
        out.insert(
            toks[1].to_string(),
            StructAttr {
                base: nums.first().copied(),
                base_below,
                top: nums.get(1).copied(),
                vil: nums.get(2).copied(),
                max_ref: nums.get(3).copied(),
            },
        );
    }
    out
}

struct HailAttr {
    posh: Option<i32>,
    poh: Option<i32>,
    hail_in: Option<f32>,
    below: bool,
}

/// Parse the `HAIL` table: per-cell POSH (severe %), POH (%), max expected size (in). Rows read
/// `P  ID  <posh>  <poh>  <size>`; `UNKNOWN` fields and `<` size prefixes are tolerated.
fn parse_hail(tabular: &str) -> HashMap<String, HailAttr> {
    let mut out = HashMap::new();
    for line in tabular.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.first() != Some(&"P") || toks.get(1).map(|t| !is_cell_id(t)).unwrap_or(true) {
            continue;
        }
        if toks.len() < 5 {
            continue;
        }
        let posh = toks[2].parse::<i32>().ok();
        let poh = toks[3].parse::<i32>().ok();
        let below = toks[4].starts_with('<');
        let size = if toks[4] == "<" { toks.get(5).copied().unwrap_or("") } else { toks[4] };
        let hail_in = size.trim_start_matches('<').parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.);
        // Skip rows with nothing parsable (e.g. all-UNKNOWN).
        if posh.is_none() && poh.is_none() && hail_in.is_none() {
            continue;
        }
        out.insert(toks[1].to_string(), HailAttr { posh, poh, hail_in, below });
    }
    out
}

// --- VAD wind profile (VWP, product 48) -------------------------------------------------------

/// One VAD wind-profile level (from the `VAD Algorithm Output` table).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VwpLevel {
    pub alt_kft: f32,
    /// East/north wind components (m/s) — hodograph coordinates.
    pub u_ms: f32,
    pub v_ms: f32,
    pub dir_deg: f32,
    pub speed_kt: f32,
    pub rms_kt: f32,
}

/// Parse the `VAD Algorithm Output` table: rows `P ALT U V W DIR SPD RMS DIV SRNG ELEV`.
/// `NA` fields keep the column count fixed, so U/V/DIR/SPD sit at stable token indices.
fn parse_vwp(tabular: &str) -> Vec<VwpLevel> {
    let mut out = Vec::new();
    for line in tabular.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.first() != Some(&"P") || t.len() < 11 {
            continue;
        }
        // Row leads with an integer altitude in 100s of feet; header rows ("ALT", "100ft") skip.
        let Ok(alt100) = t[1].parse::<f32>() else {
            continue;
        };
        let (Ok(u), Ok(v)) = (t[2].parse::<f32>(), t[3].parse::<f32>()) else {
            continue;
        };
        let (Ok(dir), Ok(spd)) = (t[5].parse::<f32>(), t[6].parse::<f32>()) else {
            continue;
        };
        let rms = t[7].parse::<f32>().unwrap_or(f32::NAN);
        out.push(VwpLevel {
            alt_kft: alt100 * 0.1,
            u_ms: u,
            v_ms: v,
            dir_deg: dir,
            speed_kt: spd,
            rms_kt: rms,
        });
    }
    out
}

/// Fetch the latest VAD wind profile (VWP) for `site` (tgftp `DS.48vwp`), sorted by altitude.
pub async fn fetch_vwp(http: &reqwest::Client, site: &str) -> Vec<VwpLevel> {
    let s3 = l3_site(site);
    let Some(p) = fetch_tgftp(http, &s3, "48vwp").await else {
        return Vec::new();
    };
    let mut levels = parse_vwp(&p.raw_text.unwrap_or_default());
    levels.sort_by(|a, b| a.alt_kft.total_cmp(&b.alt_kft));
    levels.dedup_by(|a, b| (a.alt_kft - b.alt_kft).abs() < 0.01);
    levels
}

// --- Fetch helpers ----------------------------------------------------------------------------

/// List the latest object for `SITE_PRODUCT` today (with a yesterday fallback) and decode it.
/// Return the source key's time separately from the decoded product's scan/generation clocks.
async fn fetch_latest(
    http: &reqwest::Client,
    site: &str,
    product: &str,
) -> Option<(Level3Product, Option<chrono::DateTime<chrono::Utc>>)> {
    let today = chrono::Utc::now().date_naive();
    for day in [today, today.pred_opt().unwrap_or(today)] {
        let prefix = format!("{site}_{product}_{}", day.format("%Y_%m_%d"));
        let url = format!("{BUCKET}/?list-type=2&prefix={prefix}");
        let Ok(resp) = http
            .get(crate::net::fetch_url(&url))
            .timeout(crate::net::FEED_TIMEOUT)
            .send()
            .await
        else {
            continue;
        };
        let Ok(xml) = resp.text().await else { continue };
        crate::stats::net(xml.len());
        if let Some(key) = last_key(&xml) {
            let obj_url = format!("{BUCKET}/{key}");
            if let Ok(resp) = http
                .get(crate::net::fetch_url(&obj_url))
                .timeout(crate::net::FEED_TIMEOUT)
                .send()
                .await
            {
                if let Ok(bytes) = resp.bytes().await {
                    crate::stats::net(bytes.len());
                    match decode(&bytes) {
                        Ok(p) => return Some((p, key_time(&key))),
                        Err(e) => log::warn!("level3 decode {key}: {e}"),
                    }
                }
            }
        }
    }
    None
}

/// Project a Digital Radial Data Array (packet 16) product onto a regular lat/lon grid, decoding
/// each level to a physical value via `decode`. `bin_km` is the product's range-bin size (1.0 for
/// DVL/EET, 0.25 for HHC). Uses a flat-earth approximation on a 0.01° grid.
/// `// ponytail: flat-earth is fine at ≤460 km radar range; drop in a proper projection if a`
/// `// site near the poles ever matters.`
pub fn radial_to_field(
    p: &Level3Product,
    bin_km: f64,
    decode_level: impl Fn(u8, &[i16; 16]) -> Option<f32>,
) -> Option<crate::mrms::MrmsField> {
    radial_to_field_at_resolution(p, bin_km, 0.01, decode_level)
}

fn radial_to_field_at_resolution(
    p: &Level3Product,
    bin_km: f64,
    resolution_deg: f64,
    decode_level: impl Fn(u8, &[i16; 16]) -> Option<f32>,
) -> Option<crate::mrms::MrmsField> {
    let ra = p.radial.as_ref()?;
    if ra.radials.is_empty() {
        return None;
    }
    let bin_km = if bin_km > 0.0 { bin_km } else { 1.0 };
    let (lat0, lon0) = (p.lat as f64, p.lon as f64);
    let max_range_km = (ra.first_bin + ra.nbins) as f64 * bin_km;
    let coslat = lat0.to_radians().cos().max(0.05);
    let dlat = max_range_km / 111.0;
    let dlon = max_range_km / (111.0 * coslat);
    let (lat_north, lat_south) = (lat0 + dlat, lat0 - dlat);
    let (lon_west, lon_east) = (lon0 - dlon, lon0 + dlon);
    let nx = ((2.0 * dlon / resolution_deg).ceil() as usize).max(1);
    let ny = ((2.0 * dlat / resolution_deg).ceil() as usize).max(1);

    // 720-slot azimuth LUT (0.5° each): each slot → the radial covering it.
    let mut az_lut = [usize::MAX; 720];
    for (ri, (rad, width)) in ra.display_radials().enumerate() {
        for slot in nexrad_level3::azimuth_rows(rad.start_deg, width) {
            if az_lut[slot] == usize::MAX {
                az_lut[slot] = ri;
            }
        }
    }

    let mut values = vec![f32::NAN; nx * ny];
    for gy in 0..ny {
        // Row 0 = north (matches MrmsField convention).
        let lat = lat_north - (gy as f64 + 0.5) * resolution_deg;
        let dy_km = (lat - lat0) * 111.0;
        for gx in 0..nx {
            let lon = lon_west + (gx as f64 + 0.5) * resolution_deg;
            let dx_km = (lon - lon0) * 111.0 * coslat;
            let range_km = (dx_km * dx_km + dy_km * dy_km).sqrt();
            let bin = (range_km / bin_km) as i64 - ra.first_bin as i64;
            if bin < 0 {
                continue;
            }
            // Azimuth measured clockwise from north.
            let az = dx_km.atan2(dy_km).to_degrees().rem_euclid(360.0);
            let ri = az_lut[((az / 0.5) as usize) % 720];
            if ri == usize::MAX {
                continue;
            }
            let levels = &ra.radials[ri].levels;
            if let Some(&lvl) = levels.get(bin as usize) {
                if let Some(v) = decode_level(lvl, &p.thresholds) {
                    values[gy * nx + gx] = v;
                }
            }
        }
    }

    Some(crate::mrms::MrmsField {
        values,
        nx,
        ny,
        lon_west,
        lon_east,
        lat_north,
        lat_south,
        time: product_time(p)?,
    })
}

pub(crate) fn product_time(p: &Level3Product) -> Option<chrono::DateTime<chrono::Utc>> {
    // PDB generation time (volume end for 134/135), not the later message-transmission clock.
    if p.generation_time >= 86_400 {
        return None;
    }
    let days = i64::from(p.generation_date.checked_sub(1)?);
    (chrono::DateTime::UNIX_EPOCH
        + chrono::Duration::days(days)
        + chrono::Duration::seconds(i64::from(p.generation_time)))
    .into()
}

/// Fetch the latest Digital VIL (DVL, product 134) grid for `site`.
pub async fn fetch_dvl(http: &reqwest::Client, site: &str) -> Option<crate::mrms::MrmsField> {
    let p = fetch_tgftp(http, &l3_site(site).to_lowercase(), "134il").await?;
    radial_to_field(&p, 1.0, nexrad_level3::dvl_value)
}

pub async fn fetch_dvl_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    let (p, source, received) =
        fetch_tgftp_with_metadata(http, &l3_site(site).to_lowercase(), "134il").await?;
    field_frame(
        radial_to_field(&p, 1.0, nexrad_level3::dvl_value)?,
        &VIL_DESCRIPTOR,
        source,
        received,
    )
}

/// Fetch the latest Enhanced Echo Tops (EET, product 135) grid for `site` (kft; topped flag dropped).
pub async fn fetch_eet(http: &reqwest::Client, site: &str) -> Option<crate::mrms::MrmsField> {
    let p = fetch_tgftp(http, &l3_site(site).to_lowercase(), "135et").await?;
    radial_to_field(&p, 1.0, |lvl, thr| {
        nexrad_level3::eet_value(lvl, thr).map(|(kft, _topped)| kft)
    })
}

pub async fn fetch_eet_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    let (p, source, received) =
        fetch_tgftp_with_metadata(http, &l3_site(site).to_lowercase(), "135et").await?;
    let field = radial_to_field(&p, 1.0, |lvl, thr| {
        nexrad_level3::eet_value(lvl, thr).map(|(kft, _)| kft)
    })?;
    field_frame(field, &ECHO_TOPS_DESCRIPTOR, source, received)
}

/// Fetch the latest Digital Base Reflectivity (N0B, product 153) for `site` as a grid — the
/// per-radar ingredient of the multi-radar mosaic. 0.25-km range bins, 460 km, ~260 KB on the wire.
///
/// S3 rather than the tgftp `sn.last` feed the other grids use: tgftp only carries a handful of
/// products per site, and the mosaic needs whichever radars the view covers, not a curated set.
pub async fn fetch_n0b(http: &reqwest::Client, site: &str) -> Option<crate::mrms::MrmsField> {
    let (p, time) = fetch_latest(http, &l3_site(site), "N0B").await?;
    let mut f = radial_to_field(&p, 0.25, nexrad_level3::n0b_value)?;
    if let Some(t) = time {
        f.time = t;
    }
    Some(f)
}

/// Scan time out of an S3 key like `TLX_N0B_2026_07_28_18_30_40`.
fn key_time(key: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let stamp = key.split('_').skip(2).take(6).collect::<Vec<_>>().join("_");
    chrono::NaiveDateTime::parse_from_str(&stamp, "%Y_%m_%d_%H_%M_%S")
        .ok()
        .map(|t| t.and_utc())
}

fn base_product(moment: crate::level2::Moment) -> Option<&'static str> {
    use crate::level2::Moment;
    match moment {
        Moment::Reflectivity => Some("N0B"),
        Moment::Velocity => Some("N0G"),
        _ => None,
    }
}

pub fn is_base_frame(name: &str) -> bool {
    name.ends_with("_N0B") || name.ends_with("_N0G")
}

pub fn is_base_frame_for(name: &str, moment: crate::level2::Moment) -> bool {
    base_product(moment).is_some_and(|product| name.rsplit_once('_').is_some_and(|(_, code)| code == product))
}

fn base_id(site: &str, time: chrono::DateTime<chrono::Utc>, product: &str) -> crate::level2::Identifier {
    crate::level2::Identifier::new(format!("{site}{}_{product}", time.format("%Y%m%d_%H%M%S")))
}

/// List only the selected site's base product. The timestamp prefix is continuous across UTC
/// midnight. Keep the most recent scans in chronological order for the playback timeline.
pub async fn list_base_frames(
    http: &reqwest::Client,
    site: &str,
    moment: crate::level2::Moment,
    now: chrono::DateTime<chrono::Utc>,
    minutes: Option<u16>,
    max_frames: usize,
) -> anyhow::Result<Vec<crate::level2::Identifier>> {
    let product = base_product(moment).ok_or_else(|| anyhow::anyhow!("No Level III base product"))?;
    let station = site.get(1..).filter(|station| station.len() == 3 && station.bytes().all(|c| c.is_ascii_alphanumeric()))
        .ok_or_else(|| anyhow::anyhow!("Invalid NEXRAD station"))?;
    let prefix = format!("{station}_{product}_");
    let limit = max_frames.clamp(1, 250);
    // Include the potential lag of the freshest usable head. Count mode allows fifteen minutes
    // per requested base scan, enough for clear-air VCPs as well as faster severe-weather scans.
    let lookback = 15 + minutes.map_or(limit as i64 * 15, |value| i64::from(value.min(1_440)));
    let cutoff = now - chrono::Duration::minutes(lookback);
    let mut after = format!("{prefix}{}", (cutoff - chrono::Duration::seconds(1)).format("%Y_%m_%d_%H_%M_%S"));
    let mut times = Vec::new();
    for _ in 0..16 {
        let url = reqwest::Url::parse_with_params(BUCKET, &[
            ("list-type", "2"), ("prefix", prefix.as_str()), ("start-after", after.as_str()), ("max-keys", "512"),
        ])?;
        let bytes = crate::opera::bounded_get(http, url.as_str(), 384 * 1024).await?;
        let xml = std::str::from_utf8(&bytes)?;
        let next = base_listing_page(xml, &prefix, &after, now, &mut times)?;
        let Some(next) = next else {
            return Ok(select_base_frames(times, site, product, now, minutes, limit));
        };
        after = next.to_owned();
    }
    anyhow::bail!("Level III listing exceeded the requested history budget")
}

fn base_listing_page<'a>(
    xml: &'a str, prefix: &str, after: &str, now: chrono::DateTime<chrono::Utc>,
    times: &mut Vec<chrono::DateTime<chrono::Utc>>,
) -> anyhow::Result<Option<&'a str>> {
    let mut last = None;
    for key in xml.split("<Key>").skip(1).filter_map(|entry| entry.split_once("</Key>").map(|(key, _)| key)) {
        last = Some(key);
        if key.len() != prefix.len() + 19 || !key.starts_with(prefix) || key <= after { continue; }
        if let Some(time) = key_time(key) {
            if time > now { return Ok(None); }
            times.push(time);
        }
    }
    if !xml.contains("<IsTruncated>true</IsTruncated>") { return Ok(None); }
    // ListObjectsV2 on this bucket is lexicographically ordered. An exclusive start-after
    // cursor paginates without decoding S3's opaque continuation token.
    let next = last.filter(|key| key.starts_with(prefix) && *key > after)
        .ok_or_else(|| anyhow::anyhow!("Level III listing cursor did not advance"))?;
    Ok(Some(next))
}

fn select_base_frames(
    mut times: Vec<chrono::DateTime<chrono::Utc>>, site: &str, product: &str,
    now: chrono::DateTime<chrono::Utc>, minutes: Option<u16>, limit: usize,
) -> Vec<crate::level2::Identifier> {
    times.sort_unstable();
    times.dedup();
    let Some(&newest) = times.last().filter(|&&time| base_time_is_fresh(now, time)) else {
        return Vec::new();
    };
    let mut start = times.len().saturating_sub(limit);
    if let Some(minutes) = minutes {
        let cutoff = newest - chrono::Duration::minutes(i64::from(minutes));
        start = start.max(times.partition_point(|&time| time < cutoff));
    }
    times[start..].iter().map(|&time| base_id(site, time, product)).collect()
}

// Native cache keys arrive newest first. Stop at a gap so a previous
// session's history cannot silently bridge an outage or a station change.
#[cfg(not(target_arch = "wasm32"))]
fn cached_history_ids(
    keys: &[String], site: &str, product: &str, now: chrono::DateTime<chrono::Utc>, minutes: Option<u16>,
) -> Vec<crate::level2::Identifier> {
    let prefix = format!("level3/{site}/{product}/");
    let mut times = Vec::new();
    for key in keys {
        let Some(name) = key.strip_prefix(&prefix) else { continue };
        let id = crate::level2::Identifier::new(name.to_owned());
        let Ok((station, code, time)) = base_frame_parts(&id) else { continue };
        if station != site || code != product { continue; }
        if !base_time_is_fresh(times.last().copied().unwrap_or(now), time) { break; }
        times.push(time);
    }
    select_base_frames(times, site, product, now, minutes, keys.len())
}

/// Decode only complete local objects. The normal online listing still runs
/// in parallel and owns freshness, provider status and subsequent updates.
#[cfg(not(target_arch = "wasm32"))]
pub async fn cached_base_loop(
    site: &str, moment: crate::level2::Moment, now: chrono::DateTime<chrono::Utc>,
    minutes: Option<u16>, max_frames: usize,
) -> Vec<(crate::level2::Identifier, crate::level2::Scan)> {
    let Some(product) = base_product(moment) else { return Vec::new() };
    let prefix = format!("level3/{site}/{product}/");
    let Some(keys) = crate::object_cache::latest_keys("radar", &prefix, max_frames).await else {
        return Vec::new();
    };
    let mut scans = Vec::new();
    for id in cached_history_ids(&keys, site, product, now, minutes).into_iter().rev() {
        let key = format!("{prefix}{}", id.name());
        let Some(object) = crate::object_cache::get("radar", &key).await else { break };
        let Ok(scan) = decode_base_scan(&id, &object.bytes) else { break };
        scans.push((id, scan));
    }
    scans
}

pub async fn cached_base_frame(
    site: &str,
    moment: crate::level2::Moment,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<(crate::level2::Identifier, crate::level2::Scan)> {
    let product = base_product(moment)?;
    let prefix = format!("level3/{site}/{product}/");
    let key = crate::object_cache::latest_key("radar", &prefix).await?;
    let name = key.strip_prefix(&prefix)?;
    let id = crate::level2::Identifier::new(name.into());
    let time = id.date_time()?;
    if !base_time_is_fresh(now, time) { return None; }
    let object = crate::object_cache::get("radar", &key).await?;
    let scan = decode_base_scan(&id, &object.bytes).ok()?;
    Some((id, scan))
}

pub fn base_time_is_fresh(now: chrono::DateTime<chrono::Utc>, time: chrono::DateTime<chrono::Utc>) -> bool {
    (chrono::Duration::zero()..=chrono::Duration::minutes(15)).contains(&(now - time))
}

pub async fn fetch_base_frame(http: &reqwest::Client, id: &crate::level2::Identifier) -> anyhow::Result<crate::level2::Scan> {
    let (site, product, time) = base_frame_parts(id)?;
    let key = format!("level3/{site}/{product}/{}", id.name());
    if let Some(cached) = crate::object_cache::get("radar", &key).await {
        if let Ok(scan) = decode_base_scan(id, &cached.bytes) { return Ok(scan); }
    }
    let station = &site[1..];
    let url = format!("{BUCKET}/{station}_{product}_{}", time.format("%Y_%m_%d_%H_%M_%S"));
    let response = http.get(crate::net::fetch_url(&url)).timeout(crate::net::FEED_TIMEOUT)
        .send().await?.error_for_status()?;
    const MAX_PRODUCT_BYTES: u64 = 4 * 1024 * 1024;
    anyhow::ensure!(response.content_length().is_none_or(|n| n <= MAX_PRODUCT_BYTES), "Level III frame is too large");
    let bytes = response.bytes().await?;
    anyhow::ensure!(bytes.len() as u64 <= MAX_PRODUCT_BYTES, "Level III frame is too large");
    crate::stats::net(bytes.len());
    let scan = decode_base_scan(id, &bytes)?;
    let _ = crate::object_cache::put("radar", &key, &bytes, chrono::Utc::now()).await;
    Ok(scan)
}

fn base_frame_parts(id: &crate::level2::Identifier) -> anyhow::Result<(&str, &str, chrono::DateTime<chrono::Utc>)> {
    let (Some(site), Some(time), Some((_, product))) = (id.site(), id.date_time(), id.name().rsplit_once('_')) else {
        anyhow::bail!("Invalid Level III frame identifier");
    };
    anyhow::ensure!(matches!(product, "N0B" | "N0G") && site.bytes().all(|b| b.is_ascii_alphanumeric())
        && base_id(site, time, product) == *id, "Invalid Level III base product identifier");
    Ok((site, product, time))
}

fn decode_base_scan(id: &crate::level2::Identifier, bytes: &[u8]) -> anyhow::Result<crate::level2::Scan> {
    let (site, code, time) = base_frame_parts(id)?;
    let site = crate::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("Unknown Level III station"))?;
    let product = decode(bytes)?;
    let velocity = code == "N0G";
    anyhow::ensure!(product.code == if velocity { 154 } else { 153 }, "Unexpected Level III product code");
    anyhow::ensure!((f64::from(product.lat) - f64::from(site.latitude)).abs() < 0.05
        && (f64::from(product.lon) - f64::from(site.longitude)).abs() < 0.05, "Level III station differs from the requested station");
    let sweep = crate::tdwr::sweep_from(&product, 1, 250, velocity, time.timestamp_millis())
        .ok_or_else(|| anyhow::anyhow!("Level III base sweep missing or invalid"))?;
    Ok(crate::tdwr::build_packet16_scan(site.to_site(), vec![sweep], 0))
}

/// Fetch the latest Hybrid Hydrometeor Classification (HHC, product 177) grid for `site`.
/// Cell values are the raw HCA class codes (10 = biological … 150 = range-folded); the caller
/// colors them with a categorical LUT. 0.25-km range bins per the ICD.
pub async fn fetch_hhc(http: &reqwest::Client, site: &str) -> Option<crate::mrms::MrmsField> {
    let p = fetch_tgftp(http, &l3_site(site).to_lowercase(), "177hh").await?;
    radial_to_field(&p, 0.25, |lvl, _| (lvl >= 10).then_some(lvl as f32))
}

pub async fn fetch_hhc_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    let (p, source, received) =
        fetch_tgftp_with_metadata(http, &l3_site(site).to_lowercase(), "177hh").await?;
    let field = radial_to_field(&p, 0.25, |lvl, _| (lvl >= 10).then_some(lvl as f32))?;
    field_frame(field, &HCA_DESCRIPTOR, source, received)
}

/// Product 56 supplies labeled velocity bands in knots. Its two flagged levels have no velocity.
fn srm_knots(level: u8, thresholds: &[i16; 16]) -> Option<f32> {
    let code = *thresholds.get(usize::from(level))? as u16;
    if code & 0x8000 != 0 { return None; }
    let magnitude = f32::from(code & 0xff);
    Some(if code & 0x0100 != 0 { -magnitude } else { magnitude })
}

pub async fn fetch_srm_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    let (product, source, received) = fetch_tgftp_with_metadata(http, &l3_site(site), "56rm0").await?;
    let station = crate::sites::site_by_id(site)?;
    let radial = product.radial.as_ref()?;
    if product.code != 56 || (product.lat - station.latitude).abs() >= 0.05
        || (product.lon - station.longitude).abs() >= 0.05
        || u32::from(radial.first_bin) + u32::from(radial.nbins) > 230
        || product.volume_scan_time >= 86_400 {
        return None;
    }
    let mut field = radial_to_field(&product, 1.0, srm_knots)?;
    field.time = chrono::DateTime::UNIX_EPOCH + chrono::Duration::days(i64::from(product.volume_scan_date.checked_sub(1)?))
        + chrono::Duration::seconds(i64::from(product.volume_scan_time));
    field_frame(field, &SRM_DESCRIPTOR, source, received)
}

async fn fetch_accumulation_frame(
    http: &reqwest::Client,
    site: &str,
    directory: &str,
    code: i16,
    descriptor: &'static FieldDescriptor,
) -> Option<FieldFrame> {
    let (p, source, received) =
        fetch_tgftp_with_metadata(http, &l3_site(site).to_lowercase(), directory).await?;
    if p.code != code { return None; }
    // 0.005° (~0.5 km) keeps the 250 m gates legible without a multi-million-cell texture.
    let field = radial_to_field_at_resolution(&p, 0.25, 0.005, nexrad_level3::accumulation_mm)?;
    field_frame(field, descriptor, source, received)
}

/// Public NWS product 170: high-resolution, unbiased rolling one-hour accumulation.
pub async fn fetch_daa_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    fetch_accumulation_frame(http, site, "170aa", 170, &DAA_DESCRIPTOR).await
}

/// Public NWS product 169: coarser 16-band one-hour precipitation total.
pub async fn fetch_oha_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    let (p, source, received) =
        fetch_tgftp_with_metadata(http, &l3_site(site).to_lowercase(), "169oh").await?;
    if p.code != 169 { return None; }
    let field = radial_to_field(&p, 2.0, nexrad_level3::accumulation_band_mm)?;
    field_frame(field, &OHA_DESCRIPTOR, source, received)
}

/// Public NWS product 172: high-resolution accumulation since the radar's storm reset.
pub async fn fetch_dsa_frame(http: &reqwest::Client, site: &str) -> Option<FieldFrame> {
    fetch_accumulation_frame(http, site, "172dt", 172, &DSA_DESCRIPTOR).await
}

fn field_frame(
    field: crate::mrms::MrmsField,
    descriptor: &'static FieldDescriptor,
    source_identity: String,
    received_time: chrono::DateTime<chrono::Utc>,
) -> Option<FieldFrame> {
    let valid_time = field.time;
    Some(FieldFrame::new(
        descriptor,
        field,
        DataStamp {
            source_identity,
            issue_time: None,
            run_time: None,
            valid_time,
            received_time,
            class: DataClass::Observed,
            quality: QualitySummary::Unknown,
            available_members: None,
        },
    ))
}

/// Fetch the latest `DS.{ds}` product for `site` from the tgftp `sn.last` feed and decode it.
/// `ds` is the directory suffix (`p59hi`, `p62ss`); `site` is the 3-letter L3 id.
async fn fetch_tgftp(http: &reqwest::Client, site: &str, ds: &str) -> Option<Level3Product> {
    fetch_tgftp_with_metadata(http, site, ds).await.map(|v| v.0)
}

async fn fetch_tgftp_with_metadata(
    http: &reqwest::Client,
    site: &str,
    ds: &str,
) -> Option<(Level3Product, String, chrono::DateTime<chrono::Utc>)> {
    let station = site.to_ascii_lowercase();
    let us_prefix = if station.len() == 3 { "k" } else { "" };
    let url = format!("{TGFTP}/DS.{ds}/SI.{us_prefix}{station}/sn.last");
    // NOAA redirects a missing sn.last to a directory URL. The browser proxy rejects that
    // redirect; native clients may follow it to an HTML error. Neither is radar data.
    let bytes = http
        .get(crate::net::fetch_url(&url))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", crate::alerts::USER_AGENT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .bytes()
        .await
        .ok()?;
    let received = chrono::Utc::now();
    crate::stats::net(bytes.len());
    match decode(&bytes) {
        Ok(p) => Some((p, url, received)),
        Err(e) => {
            log::warn!("level3 tgftp decode {ds} {site}: {e}");
            None
        }
    }
}

/// The last `<Key>` in an S3 list-objects-v2 XML response (keys sort ascending, so last =
/// newest for the timestamped naming).
fn last_key(xml: &str) -> Option<String> {
    xml.rmatch_indices("<Key>").next().and_then(|(i, _)| {
        let rest = &xml[i + 5..];
        rest.find("</Key>").map(|e| rest[..e].to_string())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn srm_thresholds_preserve_inbound_outbound_and_missing() {
        let mut levels = [0; 16];
        levels[0] = 0x8002_u16 as i16;
        levels[1] = 0x0140;
        levels[9] = 0x020a;
        levels[15] = 0x8003_u16 as i16;
        assert_eq!(super::srm_knots(0, &levels), None);
        assert_eq!(super::srm_knots(1, &levels), Some(-64.0));
        assert_eq!(super::srm_knots(8, &levels), Some(0.0));
        assert_eq!(super::srm_knots(9, &levels), Some(10.0));
        assert_eq!(super::srm_knots(15, &levels), None);
    }
    use super::*;

    #[test]
    fn level3_base_velocity_preserves_the_radar_measurement() {
        use nexrad_model::data::MomentValue;
        let time = key_time("TLX_N0G_2026_08_01_18_00_00").unwrap();
        let id = base_id("KTLX", time, "N0G");
        let bytes = include_bytes!("../../nexrad-level3/tests/data/n0g_tlx.l3");
        let scan = decode_base_scan(&id, bytes).unwrap();
        let radial = &scan.sweeps()[0].radials()[32];
        assert_eq!(radial.collection_timestamp(), time.timestamp_millis());
        assert!(radial.reflectivity().is_none());
        let gate = radial.velocity().unwrap().iter().nth(56);
        assert!(matches!(gate, Some(MomentValue::Value(value)) if (value - 28.0).abs() < 0.001));
        let binned = crate::level2::bin_scan_opts(&scan, crate::level2::Moment::Velocity, 0, false).unwrap();
        let populated = binned.data.chunks_exact(binned.gate_count)
            .filter(|row| row.iter().any(|&v| v >= 2)).count();
        assert_eq!(populated, 720, "every measured radial must reach the display");
        assert!(decode_base_scan(&base_id("KFWS", time, "N0G"), bytes).is_err());
        assert!(decode_base_scan(&base_id("KTLX", time, "N0B"), bytes).is_err());
    }

    #[test]
    fn base_listing_crosses_midnight_and_paginates_without_skipping_scans() {
        let now = key_time("TLX_N0B_2026_08_02_00_10_00").unwrap();
        let mut times = Vec::new();
        let first = "<Key>TLX_N0B_2026_08_01_23_20_00</Key><Key>TLX_N0B_2026_08_01_23_50_00</Key><IsTruncated>true</IsTruncated>";
        let cursor = base_listing_page(first, "TLX_N0B_", "", now, &mut times).unwrap().unwrap();
        let second = "<Key>TLX_N0B_2026_08_01_23_50_00</Key><Key>TLX_N0B_2026_08_01_23_54_00</Key><Key>TLX_N0B_2026_08_02_00_04_00</Key><Key>TLX_N0B_2026_08_02_00_12_00</Key>";
        assert_eq!(base_listing_page(second, "TLX_N0B_", cursor, now, &mut times).unwrap(), None);
        assert_eq!(times.len(), 4);
        let names = |minutes, limit| select_base_frames(times.clone(), "KTLX", "N0B", now, minutes, limit)
            .into_iter().map(|frame| frame.name().to_owned()).collect::<Vec<_>>();
        let all = names(Some(60), 10);
        assert_eq!(all.len(), 4);
        let recent = names(Some(15), 10);
        assert_eq!(recent, all[1..]); // 23:50 lies within 15 minutes of the 00:04 scan
        assert_eq!(names(None, 2), all[2..]);
        assert_eq!(names(Some(60), 2), all[2..]);
        assert!(select_base_frames(times, "KTLX", "N0B", now + chrono::Duration::minutes(10), None, 5).is_empty());
        assert!(base_listing_page(first, "TLX_N0B_", cursor, now, &mut Vec::new()).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn startup_history_never_splices_old_scans_or_other_products_into_the_live_loop() {
        let now = key_time("TLX_N0B_2026_08_02_00_10_00").unwrap();
        let keys = ["KTLX20260802_000600_N0B", "KTLX20260802_000400_N0G",
            "KFWS20260802_000300_N0B", "KTLX20260802_000100_N0B",
            "KTLX20260801_235500_N0B", "KTLX20260801_225500_N0B"]
            .map(|id| format!("level3/KTLX/N0B/{id}"));
        let history = |now, minutes| cached_history_ids(&keys, "KTLX", "N0B", now, minutes);
        let ids = history(now, None);
        assert_eq!(ids.len(), 3);
        assert_eq!(ids.first().unwrap().name(), "KTLX20260801_235500_N0B");
        assert_eq!(ids.last().unwrap().name(), "KTLX20260802_000600_N0B");
        assert_eq!(history(now, Some(10)).len(), 2);
        assert!(history(now + chrono::Duration::minutes(12), None).is_empty());
    }

    #[test]
    fn lightweight_cache_has_a_fifteen_minute_age_limit() {
        let now = key_time("TLX_N0B_2026_08_01_18_00_00").unwrap();
        assert!(base_time_is_fresh(now, now - chrono::Duration::minutes(15)));
        assert!(!base_time_is_fresh(now, now - chrono::Duration::minutes(15) - chrono::Duration::seconds(1)));
        assert!(!base_time_is_fresh(now, now + chrono::Duration::seconds(1)));
    }

    #[test]
    fn public_accumulation_samples_project_to_geographic_fields() {
        for (bytes, code) in [
            (&include_bytes!("../../nexrad-level3/tests/data/daa_tlx.l3")[..], 170),
            (&include_bytes!("../../nexrad-level3/tests/data/dsa_tlx.l3")[..], 172),
        ] {
            let product = decode(bytes).expect("public Level III sample");
            assert_eq!(product.code, code);
            let field = radial_to_field_at_resolution(&product, 0.25, 0.005, nexrad_level3::accumulation_mm)
                .expect("project accumulation grid");
            assert!(field.nx > 800 && field.ny > 800);
            assert!(field.values.iter().any(|v| v.is_finite() && *v > 0.0));
            assert!(field.values.iter().all(|v| v.is_nan() || *v >= 0.0));
        }
    }

    #[test]
    fn public_oha_categories_project_to_a_coarser_field() {
        let product = decode(include_bytes!("../../nexrad-level3/tests/data/oha_tlx.l3"))
            .expect("public OHA 169");
        let field = radial_to_field(&product, 2.0, nexrad_level3::accumulation_band_mm)
            .expect("project OHA bands");
        assert!(field.nx > 400 && field.ny > 400);
        assert!(field.values.iter().any(|v| v.is_finite() && *v > 0.0));
    }

    #[test]
    fn key_time_parses_the_s3_naming() {
        let t = key_time("TLX_N0B_2026_07_28_18_30_40").unwrap();
        assert_eq!(t.to_rfc3339(), "2026-07-28T18:30:40+00:00");
        assert!(key_time("TLX_N0B_garbage").is_none());
    }

    #[test]
    fn product_time_uses_generation_and_rejects_missing_time_instead_of_now() {
        let mut product = nexrad_level3::decode(include_bytes!("../../nexrad-level3/tests/data/tz0_okc.l3")).unwrap();
        let expected = chrono::DateTime::UNIX_EPOCH + chrono::Duration::days(20_666)
            + chrono::Duration::seconds(62_902);
        assert_eq!(product_time(&product), Some(expected));
        product.seconds_since_midnight += 300;
        assert_eq!(product_time(&product), Some(expected), "retransmission cannot freshen the product");
        product.generation_date = 0;
        assert!(product_time(&product).is_none());
        assert!(radial_to_field(&product, 0.15, |level, _| Some(f32::from(level))).is_none());
        product.generation_date = 20_667;
        product.generation_time = 86_400;
        assert!(product_time(&product).is_none());
    }

    #[test]
    fn site_id_strips_k() {
        assert_eq!(l3_site("KTLX"), "TLX");
        assert_eq!(l3_site("PACG"), "PACG");
        assert_eq!(l3_site("TJUA"), "TJUA");
    }

    #[test]
    fn radial_to_field_projects_wedge() {
        use nexrad_level3::{Level3Product, Radial, RadialArray};
        // A 90°-wide wedge centered on east (azimuth 90°) is hot; the rest is empty.
        let mut radials = Vec::new();
        for deg in (0..360).step_by(1) {
            let hot = (45..135).contains(&deg);
            let levels: Vec<u8> = (0..100).map(|_| if hot { 200 } else { 0 }).collect();
            radials.push(Radial {
                start_deg: deg as f32,
                delta_deg: 1.0,
                levels,
            });
        }
        let p = Level3Product {
            modified_julian_date: 1,
            seconds_since_midnight: 0,
            volume_scan_date: 1,
            volume_scan_time: 0,
            generation_date: 1,
            generation_time: 0,
            code: 134,
            lat: 35.0,
            lon: -97.0,
            height_ft: 0,
            cells: vec![],
            hail: vec![],
            meso: vec![],
            past_tracks: vec![],
            tabular: None,
            graphic: None,
            raw_text: None,
            radial: Some(RadialArray {
                first_bin: 0,
                nbins: 100,
                radials,
            }),
            thresholds: [0; 16],
            elevation_deg: None,
        };
        // Decode: nonzero level → its value, else None.
        let f = radial_to_field(&p, 1.0, |lvl, _| (lvl >= 2).then_some(lvl as f32)).unwrap();
        assert_eq!(f.time, chrono::DateTime::UNIX_EPOCH);
        assert_eq!(HCA_DESCRIPTOR.sampling, SamplingPolicy::Nearest);
        // A cell due east of the radar (~50 km) should be filled; due west should be empty.
        let east_lon = -97.0 + 0.4;
        let west_lon = -97.0 - 0.4;
        let sample = |lon: f64, lat: f64| -> f32 {
            let gx = (((lon - f.lon_west) / 0.01) as usize).min(f.nx - 1);
            let gy = (((f.lat_north - lat) / 0.01) as usize).min(f.ny - 1);
            f.values[gy * f.nx + gx]
        };
        assert!(sample(east_lon, 35.0) > 0.0, "east wedge filled");
        assert!(sample(west_lon, 35.0).is_nan(), "west empty");
    }

    #[test]
    fn last_key_picks_newest() {
        let xml =
            "<x><Key>TLX_NST_2020_03_31_00_02_54</Key><Key>TLX_NST_2020_03_31_00_39_35</Key></x>";
        assert_eq!(last_key(xml).unwrap(), "TLX_NST_2020_03_31_00_39_35");
    }

    const POS_FCST: &str = "\
P  O7     294/ 83   202/ 15     297/ 83   299/ 84   302/ 84   304/ 85    0.5/ 0.6
P  E5     296/ 89   317/  9     295/ 87   295/ 85   NO DATA   NO DATA    1.1/ 0.7
P  M4     215/134    30/ 14     215/137   NO DATA   NO DATA   NO DATA    1.9/ 1.9
P  ID     AZRAN     MOVEMENT    15 MIN    30 MIN    45 MIN    60 MIN    FCST/MEAN";

    #[test]
    fn position_forecast_parses() {
        let m = parse_position_forecast(POS_FCST);
        let o7 = m.get("O7").expect("O7");
        assert_eq!(o7.az, 294.0);
        assert_eq!(o7.range, 83.0);
        // Raw table says 202° = direction-FROM; the parser stores the heading TOWARD (022°).
        assert_eq!(o7.mvt_deg, 22.0);
        assert_eq!(o7.mvt_kt, 15.0);
        assert_eq!(o7.fcst.len(), 4);
        assert_eq!(o7.fcst[0], (15, 297.0, 83.0));
        assert_eq!(o7.fcst[3], (60, 304.0, 85.0));
        assert_eq!(o7.fcst_err, 0.5);
        assert_eq!(o7.mean_err, 0.6);
        // Same flip for the other moving cells: 317° → 137°, 30° → 210°.
        assert_eq!(m.get("E5").unwrap().mvt_deg, 137.0);
        assert_eq!(m.get("M4").unwrap().mvt_deg, 210.0);
        // E5 has two NO DATA forecast slots.
        assert_eq!(m.get("E5").unwrap().fcst.len(), 2);
        // M4 has only the 15-min slot.
        assert_eq!(m.get("M4").unwrap().fcst.len(), 1);
        // The header row is not a cell.
        assert!(!m.contains_key("ID"));
    }

    const GRAPHIC: &str = "\
 STORM ID        O7        E5        D8
) DBZM HGT   63  9.7   60 17.8   62 11.1";

    #[test]
    fn graphic_attrs_parse() {
        let m = parse_graphic_attrs(GRAPHIC);
        assert_eq!(m.get("O7"), Some(&(63.0, 9.7)));
        assert_eq!(m.get("E5"), Some(&(60.0, 17.8)));
        assert_eq!(m.get("D8"), Some(&(62.0, 11.1)));
    }

    const STRUCTURE: &str = "\
P     O7      294/ 83    < 9.7    31.7          43             63        9.7
P     B4      305/109    <14.7    18.9           2             37       14.7
P   STORM      AZRAN      BASE     TOP    CELL BASED VIL    MAX REF    HEIGHT";

    #[test]
    fn structure_parses_below_base() {
        let m = parse_storm_structure(STRUCTURE);
        let o7 = m.get("O7").expect("O7");
        assert_eq!(o7.base, Some(9.7));
        assert!(o7.base_below, "'<' base marker");
        assert_eq!(o7.top, Some(31.7));
        assert_eq!(o7.vil, Some(43.0));
        assert_eq!(o7.max_ref, Some(63.0));
        assert_eq!(m.get("B4").unwrap().base, Some(14.7));
        assert!(!m.contains_key("STORM"));
    }

    const HAIL: &str = "\
P        O7               0                  100                 0.50
P        D8               0                   70                <0.50
P        J9         UNKNOWN              UNKNOWN              UNKNOWN";

    #[test]
    fn hail_parses() {
        let m = parse_hail(HAIL);
        let o7 = m.get("O7").expect("O7");
        assert_eq!(o7.posh, Some(0));
        assert_eq!(o7.poh, Some(100));
        assert_eq!(o7.hail_in, Some(0.50));
        assert_eq!(m.get("D8").unwrap().hail_in, Some(0.50)); // '<' stripped
        assert!(!m.contains_key("J9"), "all-UNKNOWN row skipped");
    }

    const VWP: &str = "\
P    ALT      U       V       W    DIR   SPD   RMS     DIV     SRNG    ELEV
P   100ft    m/s     m/s    cm/s   deg   kts   kts    E-3/s     nm      deg
P    016    -2.5     7.3     NA    161   015   6.7      NA      5.67    0.5
P    068     9.6    12.1    -6.9   218   030   2.2   -0.0378   16.20    3.1";

    #[test]
    fn vwp_parses_levels_and_skips_headers() {
        let v = parse_vwp(VWP);
        assert_eq!(v.len(), 2);
        assert!((v[0].alt_kft - 1.6).abs() < 1e-4);
        assert_eq!(v[0].u_ms, -2.5);
        assert_eq!(v[0].v_ms, 7.3);
        assert_eq!(v[0].dir_deg, 161.0);
        assert_eq!(v[0].speed_kt, 15.0);
        assert_eq!(v[0].rms_kt, 6.7);
        assert_eq!(v[1].dir_deg, 218.0); // W='-6.9' present, columns still line up
    }

    #[test]
    fn azran_places_north_and_east() {
        // Radar at equator-ish; 0° az → due north, 90° → due east.
        let (lon_n, lat_n) = azran_lonlat(-97.0, 35.0, 0.0, 54.0); // 54 nm ~ 100 km
        assert!(lat_n > 35.0 && (lon_n + 97.0).abs() < 0.01, "north");
        let (lon_e, lat_e) = azran_lonlat(-97.0, 35.0, 90.0, 54.0);
        assert!(lon_e > -97.0 && (lat_e - 35.0).abs() < 0.01, "east");
    }

    #[test]
    fn meso_merges_tvs_into_nearby_cell() {
        let mut storm = Cell::new(CellKind::Storm, -97.5, 35.5, "A1".into(), "A1".into());
        storm.max_dbz = Some(60.0);
        let meso = vec![
            MesoFeat {
                lon: -97.49,
                lat: 35.5,
                kind: "TVS".into(),
            },
            MesoFeat {
                lon: -96.0,
                lat: 35.5,
                kind: "Mesocyclone".into(),
            }, // far → standalone
        ];
        let out = merge_meso(vec![storm], meso);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].tvs.as_deref(), Some("TVS"));
        assert_eq!(out[1].kind, CellKind::Meso);
    }
}
