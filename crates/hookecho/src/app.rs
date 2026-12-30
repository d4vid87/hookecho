//! HookEcho application shell: the map view, its floating chrome, and the async data flow.
//!
//! UI code only mutates the active [`MapView`]; a single per-frame sync step turns those
//! mutations into GPU uploads and background fetches, so buttons and hotkeys share one path.

// Lifecycle and UI
mod startup;
mod navigation;
mod workspaces;
mod cloud_sync;
mod commands;
mod settings_ui;
mod map_controls;
mod tool_windows;
mod alert_panel;
mod notifications;
mod offline;
mod data_exchange;
mod captures;

// Map and radar
mod pane_layout;
mod pane_input;
mod pane_render;
mod radar_sites;
mod radar_feed;
mod radar_playback;
mod radar_products;
mod radar_derived;
mod detectors;
mod rule_engine;

// Weather and map data
mod feed_schedule;
mod overlay_fetch;
mod overlay_results;
mod overlay_geometry;
mod archive_overlays;
mod observation_feeds;
mod point_forecasts;
mod mrms_playback;
mod imagery;
mod cameras;
mod placefiles;

#[cfg(test)]
mod tests;

mod box_zoom;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
mod broadcast;
mod forecast_briefing;
mod field;
mod forecast_tools;
mod weather_layers;
mod hydrograph;
mod hazards;
mod forecast_lab;
mod storm_inspector;
mod environment_tools;

/// Touch-first Android chrome (top bar, bottom dock, slide-up sheets), replacing the desktop
/// drawer / pills / alert dock. Only the chrome differs; the map,
/// windows, and every data path are shared.
mod chrome;
mod local_alerts;
mod warning_pulse;
pub(crate) mod warning_tones;
pub(crate) mod outlook;
mod mobile;
mod request_book;
mod velocity_pins;
mod warning_timeline;
mod warning_context;
mod lean_radar;
mod site_marker;
mod place_style;
mod lean_chrome;
#[cfg(target_arch = "wasm32")]
pub(crate) use lean_chrome::arrange::placement as drawer_placement;
#[cfg(target_arch = "wasm32")]
pub(crate) use lean_chrome::arrange::dock_region;
mod map_tools;
mod lean_modes;
mod analysis_reading;
mod national_loop;
mod national_timeline;
mod jet_stream;
mod lean_warnings;
pub(crate) mod warning_impact;
mod radar_compare;
mod radar_inspection;
mod storm_history;
#[cfg(any(target_os = "android", test))]
mod widget_snapshot;

mod overlay_types;
use overlay_types::{OverlayMsg, OverlaySource, RequestLane};
pub(crate) use overlay_types::{HealthState, SourceHealth};
mod annotations;
use annotations::{alerts_geojson, annotations_geojson, contours_geojson, erase_strokes_along, routes_geojson};
pub(crate) use annotations::{DRAW_COLORS, Stroke2d, draw_append};
mod contours;
pub(crate) use contours::ContourKind;
pub(crate) use commands::{AppWindow, OverlayToggle, PaletteAction, PaletteEntry, radar_favorite_id};
use feed_schedule::{accept_near_future_mrms_time, field_refresh_secs, field_time_tolerance, mrms_reference_time};
use radar_feed::DataMsg;
use pane_layout::{COMPARE_ORIENTATION, STORM_ANALYSIS_MOMENTS, analyst_preset, comparison_time_gap};
#[cfg(test)]
use pane_layout::pane_rects;
use notifications::quiet_summary;
mod uploads;
use uploads::{apply_coverage_range, mrms_upload, refl_sampler, rgb_upload, to_shared_upload};
pub(crate) use uploads::{PrecipGrid, field_index_upload, field_upload_indexed, field_upload_indexed_filtered, to_upload};
use pane_input::{map_gesture_on_map, map_input_at};
use radar_sites::{ivory_site_badge, paint_radar_site_focus, paint_scan_progress, radar_ring_strokes, radar_site_pill, sites_in_world};
use placefiles::{draw_sprite, fetch_icon_sheet};
mod archive_date;
use archive_date::archive_day_input;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use uploads::lightning_upload;

use request_book::{retry_once, RequestBook};

use crate::colormap::{ColorTable, Palettes};
use crate::hotkeys::{self, BindableAction};
use crate::overlay_build;
#[cfg(not(target_arch = "wasm32"))]
use crate::perf::PerfReadout;
use crate::render::{mercator::Camera, MapCallback, OverlayUpload, RadarUpload, RenderResources};
use crate::settings::Settings;
use crate::tiles::TileManager;
use crate::ui;
use crate::ui::detail_window::{Detail, DetailImage, PhotoSource};
use crate::view::{MapView, Volume};
use chrono::{DateTime, NaiveDate, Utc};
use lru::LruCache;
use std::num::NonZeroUsize;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use tokio::runtime::Runtime;
use wxdata::alerts::{self};
use wxdata::clock::Instant;
use wxdata::level2::{self, BinnedSweep, Identifier, Moment, Scan};
use wxdata::level3::{self, Cell, CellKind};
use wxdata::live;
use wxdata::overlay::{self, GeoFeature};

/// How long with no input at all before the idle heartbeat slows to [`IDLE_QUIET_MS`]. Long
/// enough that it never fires between two deliberate actions — reading a detail window and then
/// reaching for the mouse is not "idle" — and short enough that a window left alone stops costing
/// a core within a couple of seconds.
const QUIET_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

/// Resting windows need one heartbeat per second for clocks and countdowns.
/// Input, arriving data and animations request their own immediate repaints.
const IDLE_QUIET_MS: u64 = 1_000;

/// How long any one overlay or field fetch may run before it is abandoned.
///
/// Shorter than the cadences that drive them (120 s for the alert/watch/MD burst, 60 s at the
/// fastest for a gridded field), which is what keeps a stalled feed from stacking a second copy
/// of itself on every tick. Deliberately *longer* than `wxdata::net::FEED_TIMEOUT`, which is the
/// deadline that actually aborts the request: this one only drops our future, and dropping it
/// first would leave the browser's `fetch` running with its connection held.
const OVERLAY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(55);

/// The same, for a Level 2 volume: bigger file, more patience, still finite. A volume fetch that
/// never returns leaves its pane marked loading, and a pane marked loading never polls again.
/// Again longer than the request's own 90 s deadline in the vendored S3 client, so the abort
/// happens before we stop listening for it.
const VOLUME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(100);
const TDWR_ARCHIVE_RETRY: Duration = Duration::from_secs(10);

/// A live scan may temporarily lose CC or velocity while radials arrive. Remember nearby
/// alerted signatures for ten minutes so their return is not announced as a new tornado.
fn new_tds_locations(
    hits: &[wxdata::tds::TdsHit],
    alerted: &mut Vec<(f64, f64, Instant)>,
    now: Instant,
) -> usize {
    const COOLDOWN: std::time::Duration = std::time::Duration::from_secs(600);
    alerted.retain(|(_, _, at)| now.duration_since(*at) < COOLDOWN);
    let mut new = 0;
    for hit in hits {
        if alerted.iter().any(|(lon, lat, _)| {
            crate::geo::great_circle([*lon, *lat], [hit.lon, hit.lat]).0 <= 10.0
        }) {
            continue;
        }
        alerted.push((hit.lon, hit.lat, now));
        new += 1;
    }
    if alerted.len() > 64 {
        alerted.drain(..alerted.len() - 64);
    }
    new
}

/// Soft encoded-payload cap. Displayed frames and actively borrowed scans are never evicted;
/// diagnostics explicitly report when those pinned allocations alone exceed the cap.
pub const NATIVE_RADAR_PAYLOAD_BUDGET: usize = 512 * 1024 * 1024;

const DERIVED_LAYERS: [crate::render::FieldLayer; 6] = [
    crate::render::FieldLayer::CompositeLocal,
    crate::render::FieldLayer::VilLocal,
    crate::render::FieldLayer::VilDensity,
    crate::render::FieldLayer::EtopLocal,
    crate::render::FieldLayer::HailMehs,
    crate::render::FieldLayer::HailPosh,
];
const DERIVED_HAIL_BITS: u8 = (1 << 4) | (1 << 5);
type DerivedKey = (String, u32, u8, Option<(i64, u64, u64)>);

fn ready_derived_mask(mask: u8, hail_available: bool) -> u8 {
    if hail_available { mask } else { mask & !DERIVED_HAIL_BITS }
}

fn derived_field_allowed(layer: crate::render::FieldLayer, live: bool) -> bool {
    live || !matches!(layer, crate::render::FieldLayer::HailMehs | crate::render::FieldLayer::HailPosh)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct FreezingLevels {
    valid_time: DateTime<Utc>,
    h0: f64,
    hm20: f64,
}

#[derive(Default)]
struct FreezingLevelEntry {
    levels: Option<FreezingLevels>,
    last_fetch: Option<Instant>,
}

#[derive(Default)]
struct FreezingLevelCache(std::collections::HashMap<String, FreezingLevelEntry>);

impl FreezingLevelCache {
    fn request(&mut self, site: &str, now: Instant) -> (Option<FreezingLevels>, bool) {
        let entry = self.0.entry(site.to_owned()).or_default();
        let due = entry.last_fetch.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(900));
        if due { entry.last_fetch = Some(now); }
        (entry.levels, due)
    }

    fn complete(&mut self, site: &str, levels: FreezingLevels) -> bool {
        let Some(entry) = self.0.get_mut(site) else { return false; };
        let changed = entry.levels != Some(levels);
        entry.levels = Some(levels);
        changed
    }
}

fn build_xsection_for_points(
    volume: Option<&mut Volume>, points: &[[f64; 2]], moment: Moment,
) -> Option<wxdata::xsection::CrossSection> {
    let [a, b] = points else { return None };
    let sweeps = volume?.moment_tilts(moment);
    wxdata::xsection::build(&sweeps, (a[0], a[1]), (b[0], b[1]), 300, 120, 18.0)
}

/// Shared panes keep a fetch alive until no pane needs its station.
struct Prefetch {
    started: Instant,
    site: String,
    request: crate::frame_request::Request,
    retry_after: Option<Instant>,
}
impl Prefetch {
    fn retained_at(&self, now: Instant) -> bool {
        match self.retry_after {
            Some(at) => now < at,
            None => now.saturating_duration_since(self.started) < VOLUME_TIMEOUT + Duration::from_secs(15),
        }
    }
}

type PrefetchBook = std::collections::HashMap<String, Prefetch>;
pub(crate) const FRAME_RETRY_BACKOFF: Duration = Duration::from_secs(5);

fn retain_prefetch_sites<'a>(book: &mut PrefetchBook, sites: impl Iterator<Item = &'a str> + Clone) {
    let now = Instant::now();
    book.retain(|_, job| job.retained_at(now) && sites.clone().any(|site| site == job.site));
}

fn prefetch_slots(book: &mut PrefetchBook, now: Instant) -> usize {
    book.retain(|_, job| job.retained_at(now));
    book.values().filter(|job| job.retry_after.is_none()).count()
}

/// Take the prefetch book, recovering from poisoning.
///
/// A panic elsewhere while this is held must not take the loop down with it: the book is a list
/// of names in flight, not an invariant. Losing track of one of them costs a duplicate download.
fn book(b: &Mutex<PrefetchBook>) -> std::sync::MutexGuard<'_, PrefetchBook> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

/// Even-odd point-in-ring test on a `[lon, lat]` ring — the click test for watch zones.
fn point_in_ring_ll(ring: &[[f64; 2]], lon: f64, lat: f64) -> bool {
    wxdata::overlay::rings_intersect(
        ring,
        // A tiny square around the click: reuses the one geometry primitive rather than adding a
        // second point-in-polygon implementation here.
        &[
            [lon - 1e-6, lat - 1e-6],
            [lon + 1e-6, lat - 1e-6],
            [lon + 1e-6, lat + 1e-6],
            [lon - 1e-6, lat + 1e-6],
        ],
    )
}

/// 3D volume grid size: `VOL3D_N` cells across each horizontal axis, `VOL3D_NZ` up. Big enough to
/// resolve a hail core, small enough to resample in about a second.
const VOL3D_N: usize = 192;
const VOL3D_NZ: usize = 48;

struct Volume3dKey {
    // A live volume can be revised without changing its name or observation timestamp.
    scan: std::sync::Weak<Scan>,
    site: Option<String>,
    moment: Moment,
}

impl PartialEq for Volume3dKey {
    fn eq(&self, other: &Self) -> bool {
        self.scan.ptr_eq(&other.scan) && self.site == other.site && self.moment == other.moment
    }
}

struct Volume3dJob {
    key: Volume3dKey,
    rx: Receiver<anyhow::Result<wxdata::volume3d::Volume3d>>,
}

fn poll_volume3d(
    job: &mut Option<Volume3dJob>, wanted: Option<&Volume3dKey>,
) -> Option<anyhow::Result<wxdata::volume3d::Volume3d>> {
    let running = job.as_ref()?;
    let result = match running.rx.try_recv() {
        Ok(result) => result,
        Err(std::sync::mpsc::TryRecvError::Empty) => return None,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("3D build stopped")),
    };
    let running = job.take().expect("completed 3D job");
    (wanted == Some(&running.key)).then_some(result)
}

/// Squared screen-space hit radius (px²) for a tap/click target of nominal `px` radius. Android
/// finger taps need a fatter target than a mouse cursor, so targets grow ~1.8× there; desktop is
/// unchanged.
fn tap_r2(px: f32) -> f32 {
    let r = if cfg!(target_os = "android") {
        px * 1.8
    } else {
        px
    };
    r * r
}

/// Colour for an EF rating, running the same yellow→red ramp the NWS uses in its own survey maps.
/// Unrateable damage (EFU) draws grey so it can't be mistaken for a weak rating.
fn ef_color(efscale: &str) -> egui::Color32 {
    match wxdata::dat::ef_number(efscale) {
        Some(0) => egui::Color32::from_rgb(120, 200, 120),
        Some(1) => egui::Color32::from_rgb(240, 220, 80),
        Some(2) => egui::Color32::from_rgb(245, 165, 50),
        Some(3) => egui::Color32::from_rgb(240, 100, 50),
        Some(4) => egui::Color32::from_rgb(225, 45, 45),
        Some(_) => egui::Color32::from_rgb(200, 60, 200),
        None => egui::Color32::from_rgb(160, 160, 165),
    }
}

/// The first segment of a geocoder result — "Norman, Cleveland County, Oklahoma, United States"
/// is a fine answer to a query and a terrible name for a pin on a map.
fn short_place_name(s: &str) -> &str {
    s.split(',').next().unwrap_or(s).trim()
}

/// Which severe-weather overlays are shown.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OverlayFilters {
    pub show_alerts: bool,
    pub alert_cats: [bool; 6],
    /// Map visibility of warning, watch and advisory polygons, respectively.
    pub alert_areas: [bool; 3],
    /// SPC categorical outlook day (0 = off, else 1–3).
    pub outlook_day: u8,
    /// Day-1 outlook hazard: categorical risk, or a tornado/wind/hail probability grid.
    pub outlook_kind: wxdata::spc::OutlookKind,
    /// Public NOAA SPC fire-weather outlook (0 = off, 1–8 = forecast day).
    pub fire_weather_day: u8,
    pub fire_weather_kind: wxdata::fire_weather::Kind,
    /// Public NOAA CPC temperature/precipitation outlook. None keeps it off.
    pub cpc_period: Option<wxdata::cpc::Period>,
    pub cpc_variable: wxdata::cpc::Variable,
    /// Display opacity for CPC outlook polygons, 0–100 percent.
    pub cpc_opacity_pct: u8,
    pub show_mds: bool,
    /// SPC tornado and severe thunderstorm watches in effect.
    pub show_watches: bool,
    /// WPC Winter Storm Severity Index day (0 = off, 1–3 = single day, 4 = combined).
    pub wssi_day: u8,
    /// WPC probability of at least 4 inches of snow in 24 hours (0 = off).
    pub winter_snow_day: u8,
    /// WPC probability of at least 0.25 inches of ice in 24 hours (0 = off).
    pub winter_ice_day: u8,
    /// WPC Excessive Rainfall Outlook day (0 = off, else 1–5).
    pub ero_day: u8,
    /// A published WPC archive filename, or None for the current outlook.
    pub ero_archive: Option<String>,
    /// Fill opacity for WPC excessive-rainfall outlook polygons, 0–100 percent.
    pub ero_opacity_pct: u8,
    /// Screen-space width of WPC excessive-rainfall outlook outlines.
    pub ero_border_px: f32,
    /// Level 3 storm cells (clickable dots: storm tracking, hail, mesocyclone).
    pub show_cells: bool,
    /// SCIT forecast tracks (painter-only; no overlay rebuild).
    pub show_tracks: bool,
    /// Storm arrival-time cones: project cell motion forward + ETA to watched markers.
    pub show_arrival_cones: bool,
    /// Optical-flow nowcast: advect the current reflectivity echo forward by the mean storm motion.
    pub show_nowcast: bool,
    /// Nowcast lead time in minutes (how far ahead to extrapolate).
    pub nowcast_lead_min: u8,
    /// Auto tornado-debris-signature detection (low CC collocated with high reflectivity).
    pub show_tds: bool,
    /// Flag velocity rotation couplets (client-side gate-to-gate azimuthal shear).
    pub show_couplets: bool,
    /// Flag three-body scatter spikes (hail spikes) off the lowest tilt.
    pub show_tbss: bool,
    /// Flag ZDR columns — rain lofted above the freezing level, an updraft proxy.
    pub show_zdr_columns: bool,
}

impl OverlayFilters {
    fn shows_alert_area(&self, kind: wxdata::overlay::FeatureKind) -> bool {
        use wxdata::overlay::FeatureKind;
        match kind {
            FeatureKind::Warning => self.alert_areas[0],
            FeatureKind::Watch | FeatureKind::WatchBox => self.alert_areas[1],
            FeatureKind::Advisory => self.alert_areas[2],
            _ => true,
        }
    }
}

impl Default for OverlayFilters {
    fn default() -> Self {
        Self {
            show_alerts: true,
            alert_cats: [true; 6],
            alert_areas: [true; 3],
            outlook_day: 0, // SPC outlook off by default; user opts in from Layer options
            outlook_kind: wxdata::spc::OutlookKind::Categorical,
            fire_weather_day: 0,
            fire_weather_kind: wxdata::fire_weather::Kind::Conditions,
            cpc_period: None,
            cpc_variable: wxdata::cpc::Variable::Temperature,
            cpc_opacity_pct: 100,
            wssi_day: 0, // off by default, like the SPC outlook
            winter_snow_day: 0,
            winter_ice_day: 0,
            ero_day: 0,
            ero_archive: None,
            ero_opacity_pct: 100,
            ero_border_px: 1.6,

            show_mds: true,
            show_watches: true,
            show_cells: true,
            show_tracks: true,
            show_arrival_cones: false,
            show_nowcast: false,
            nowcast_lead_min: 15,
            show_tds: false,
            show_couplets: false,
            show_tbss: false,
            show_zdr_columns: false,
        }
    }
}

/// How many TFR shapes to fetch per refresh.
///
/// The FAA lists ~135 active restrictions and each shape is a separate document, so a first load
/// cannot be one request. Shapes never change once issued, so this only paces that first load: a
/// few refresh cycles and the set is complete and stays complete.
const TFR_BATCH: usize = 25;

struct ChaserVideoCheck {
    requested: Instant,
    result: Option<Result<wxdata::youtube::Status, String>>,
}

#[derive(Debug, Clone, Copy)]
enum FireLayer { Perimeters, Incidents }

impl FireLayer {
    const BOTH: [Self; 2] = [Self::Perimeters, Self::Incidents];

    fn lane(self) -> RequestLane {
        RequestLane::Feed(match self {
            Self::Perimeters => "Wildfire perimeters",
            Self::Incidents => "Wildfire incidents",
        })
    }
}

#[derive(Default, Clone, Copy)]
struct FireRefresh {
    next: Option<Instant>,
    last_success: Option<Instant>,
}

impl FireRefresh {
    fn finish(&mut self, now: Instant, success: bool) {
        if success { self.last_success = Some(now); }
        self.next = Some(now + Duration::from_secs(if success { 900 } else { 30 }));
    }
}

#[derive(Clone, Copy, Default)]
struct AlertCoverage {
    nws_zones: bool,
    nws_backup: bool,
    canada: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DisplayedOverlayFrame {
    Live,
    WaitingForScan,
    Scan(i64),
}

#[derive(PartialEq)]
struct AlertListKey {
    frame: DisplayedOverlayFrame,
    bounds: (f64, f64, f64, f64),
    overlays: u64,
    archive: u64,
    directory_markers: Option<u64>,
}

struct VisibleAlerts {
    key: AlertListKey,
    entries: Vec<ui::warning_window::AlertListEntry>,
    map_count: usize,
    escalation: u8,
}

#[derive(Default)]
struct ArchiveWarningRequests {
    wanted: std::collections::HashMap<i64, ArchiveWarningRequest>,
}

struct ArchiveWarningRequest {
    since: Instant,
    last_wanted: Instant,
    slot: Option<usize>,
    retry_at: Option<Instant>,
}

impl ArchiveWarningRequests {
    fn set_wanted(&mut self, frames: &[DisplayedOverlayFrame], now: Instant) -> Vec<usize> {
        const PLAYBACK_GRACE: Duration = Duration::from_millis(400);
        let has_archive = frames.iter().any(|frame| frame.warning_window().is_some());
        let mut cancelled = Vec::new();
        self.wanted.retain(|window, request| {
            if frames.iter().any(|frame| frame.warning_window() == Some(*window)) {
                request.last_wanted = now;
                return true;
            }
            // A short loop can alternate windows faster than the fetch debounce.
            if has_archive && now.duration_since(request.last_wanted) < PLAYBACK_GRACE { return true; }
            cancelled.extend(request.slot);
            false
        });
        for window in frames.iter().filter_map(|frame| frame.warning_window()) {
            self.wanted.entry(window).or_insert(ArchiveWarningRequest {
                since: now, last_wanted: now, slot: None, retry_at: None,
            });
        }
        cancelled
    }

    fn finish(&mut self, slot: usize, retry_at: Option<Instant>) -> bool {
        let Some(request) = self.wanted.values_mut().find(|r| r.slot == Some(slot)) else { return false; };
        request.slot = None;
        request.retry_at = retry_at;
        true
    }
}

type DamageSurveyKey = ((f64, f64, f64, f64), chrono::NaiveDate);

#[derive(Default)]
struct DamageSurveyRequest {
    wanted: Option<DamageSurveyKey>,
    inflight: Option<DamageSurveyKey>,
    loaded: Option<DamageSurveyKey>,
    retry_at: Option<Instant>,
}

impl DamageSurveyRequest {
    fn select(&mut self, wanted: Option<DamageSurveyKey>) -> bool {
        if self.wanted == wanted { return false; }
        self.wanted = wanted;
        self.retry_at = None;
        self.inflight.take().is_some()
    }

    fn next(&self, now: Instant) -> Result<Option<DamageSurveyKey>, Duration> {
        if self.wanted == self.loaded || self.inflight.is_some() { return Ok(None); }
        if let Some(retry) = self.retry_at.filter(|retry| *retry > now) { return Err(retry - now); }
        Ok(self.wanted)
    }

    fn begin(&mut self, key: DamageSurveyKey) { self.inflight = Some(key); }

    fn finish(&mut self, key: DamageSurveyKey) -> bool {
        if self.inflight != Some(key) { return false; }
        self.inflight = None;
        self.loaded = Some(key);
        self.retry_at = None;
        true
    }

    fn fail(&mut self, now: Instant) {
        if self.inflight.take().is_some() { self.retry_at = Some(now + Duration::from_secs(15)); }
    }

    fn shows(&self, key: Option<DamageSurveyKey>) -> bool {
        key.is_some() && self.wanted == key && self.loaded == key
    }
}

enum ImageTarget {
    Placefile(String),
    Detail(u64),
    Webcam(u64, Option<DateTime<Utc>>),
}

#[derive(PartialEq, Eq)]
struct PaneOverlayKey {
    shared_generation: u64,
    archive_generation: u64,
    frame: DisplayedOverlayFrame,
    live_minute: i64,
}
type WarningMeshKey = (u64, i32, crate::settings::Theme, crate::settings::AlertStyle);

struct PaneOverlay {
    key: PaneOverlayKey,
    revision: u64,
    alerts: Vec<GeoFeature>,
    track_indices: Vec<usize>,
}

impl DisplayedOverlayFrame {
    fn at(following: bool, time: Option<DateTime<Utc>>) -> Self {
        if following { Self::Live }
        else { time.map_or(Self::WaitingForScan, |t| Self::Scan(t.timestamp())) }
    }

    fn live_warning_head(view: &MapView) -> bool {
        view.timeline.following && !view.timeline.playing && view.timeline.at_head()
    }

    fn lightweight_live_warnings(view: &MapView) -> bool {
        LIGHTWEIGHT_VIEWER && view.timeline.following
    }

    fn warnings(view: &MapView) -> Self {
        if !view.show_radar {
            return Self::at(Self::live_warning_head(view), view.displayed_time());
        }
        let time = view.presented_time();
        let live = Self::live_warning_head(view) && (time.is_none() || view.presented_as_live()
            || (time == view.displayed_time() && view.decoded_live_frame()));
        Self::at(live, time)
    }

    fn warnings_for_upload(view: &MapView, comparison_time: Option<DateTime<Utc>>) -> Self {
        let live = comparison_time.is_none() && (Self::lightweight_live_warnings(view)
            || (Self::live_warning_head(view) && view.decoded_live_frame()));
        Self::at(live, comparison_time.or_else(|| view.displayed_time()))
    }

    fn warning_window(self) -> Option<i64> {
        match self {
            Self::Scan(time) => Some(wxdata::archive_warnings::window_start(time)),
            _ => None,
        }
    }

    fn warning_time(self) -> DateTime<Utc> {
        match self {
            Self::Scan(time) => DateTime::from_timestamp(time, 0).unwrap_or_else(Utc::now),
            _ => Utc::now(),
        }
    }

    fn features<'a>(
        self,
        live: &'a [GeoFeature],
        archived: &'a LruCache<i64, Vec<GeoFeature>>,
    ) -> &'a [GeoFeature] {
        match self {
            Self::Live => live,
            Self::WaitingForScan => &[],
            Self::Scan(time) => archived.peek(&time).map_or(&[], Vec::as_slice),
        }
    }

    fn report_bucket(self) -> Option<i64> {
        match self {
            Self::Scan(time) => Some(time.div_euclid(1800)),
            _ => None,
        }
    }

    fn reports<'a>(
        self, live: &'a [wxdata::spc::StormReport],
        archived: &'a LruCache<i64, Vec<wxdata::spc::StormReport>>,
    ) -> &'a [wxdata::spc::StormReport] {
        let Self::Scan(scan) = self else {
            return if self == Self::Live { live } else { &[] };
        };
        let Some(reports) = archived.peek(&scan.div_euclid(1800)) else { return &[] };
        // Archived buckets are sorted newest first, with undated reports last.
        let first = reports.partition_point(|r| r.valid_time.is_some_and(|t| t.timestamp() > scan));
        let end = reports.partition_point(|r| r.valid_time.is_some_and(|t| t.timestamp() >= scan - 6 * 3600));
        &reports[first..end]
    }

    fn notice(
        self,
        archived: &LruCache<i64, Vec<GeoFeature>>,
        failed: Option<i64>,
    ) -> Option<&'static str> {
        match self {
            Self::Live => None,
            Self::WaitingForScan => Some("Waiting for the archived radar scan…"),
            Self::Scan(time) if archived.contains(&time) => None,
            Self::Scan(time) if failed == Some(time) => Some("Archived warnings unavailable. Retrying…"),
            Self::Scan(_) => Some("Loading archived warnings…"),
        }
    }
}

#[cfg(test)]
#[test]
fn archive_warning_state_never_substitutes_another_scan() {
    use DisplayedOverlayFrame::{Live, Scan, WaitingForScan};
    let live = vec![GeoFeature {
        rings: Vec::new(),
        fill: [0; 4],
        stroke: [0; 4],
        kind: overlay::FeatureKind::Warning,
        title: "Warning only in live data".into(),
        detail: String::new(),
        alert: None,
    }];
    let mut archived = LruCache::new(NonZeroUsize::new(2).unwrap());
    archived.put(100, live.clone());
    assert_eq!(Live.features(&live, &archived).len(), 1);
    assert!(WaitingForScan.features(&live, &archived).is_empty());
    assert!(!Scan(100).features(&live, &archived).is_empty());
    assert!(Scan(101).features(&live, &archived).is_empty());
    assert!(Scan(101).notice(&archived, Some(100)).unwrap().contains("Loading"));
    assert!(Scan(101).notice(&archived, Some(101)).unwrap().contains("unavailable"));
    archived.put(101, Vec::new());
    assert_eq!(Scan(101).notice(&archived, Some(101)), None);
}

#[cfg(test)]
#[test]
fn archived_reports_follow_painted_scan_across_midnight_without_future_or_live_data() {
    let origin = "2013-05-21T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let report = |offset| {
        let t = origin + chrono::Duration::minutes(offset);
        wxdata::spc::StormReport { kind: wxdata::spc::ReportKind::Hail, lat: 1., lon: 2.,
            issued_at: None, product_id: None, source: None, wfo: None, qualifier: None,
            valid_time: Some(t), time: String::new(), magnitude: String::new(),
            location: String::new(), county: String::new(), state: String::new(), comments: String::new() }
    };
    let live = [report(24 * 60)];
    let mut archived = LruCache::new(NonZeroUsize::new(2).unwrap());
    let displayed = DisplayedOverlayFrame::at(false, Some(origin + chrono::Duration::minutes(2)));
    assert!(displayed.reports(&live, &archived).is_empty());
    archived.put(displayed.report_bucket().unwrap(), vec![
        report(25), report(2), report(0), report(2 - 360), report(1 - 360),
    ]);
    let visible = displayed.reports(&live, &archived);
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[0].valid_time, report(2).valid_time);
    assert_eq!(visible[2].valid_time, report(2 - 360).valid_time);
    let later = DisplayedOverlayFrame::at(false, Some(origin + chrono::Duration::minutes(25)));
    assert_eq!(later.reports(&live, &archived)[0].valid_time, report(25).valid_time);
    assert!(DisplayedOverlayFrame::at(false, None).reports(&live, &archived).is_empty());
    assert_eq!(DisplayedOverlayFrame::at(true, None).reports(&live, &archived)[0].valid_time, live[0].valid_time);
}

#[cfg(test)]
#[test]
fn wildfire_subfeeds_recover_independently_without_advancing_last_good_time() {
    let mut feeds = [FireRefresh::default(); 2];
    let now = Instant::now();
    feeds[0].finish(now, true);
    feeds[1].finish(now, true);
    let later = now + Duration::from_secs(900);
    feeds[0].finish(later, false);
    feeds[1].finish(later, true);
    assert_eq!(feeds[0].last_success, Some(now));
    assert_eq!(feeds[0].next, Some(later + Duration::from_secs(30)));
    assert_eq!(feeds[1].last_success, Some(later));
    assert_eq!(feeds[1].next, Some(later + Duration::from_secs(900)));
    let perimeters = OverlaySource::Fires(FireLayer::Perimeters, [0.; 4]);
    let incidents = OverlaySource::Fires(FireLayer::Incidents, [0.; 4]);
    assert_ne!(perimeters.lane(), incidents.lane());
}

impl AlertCoverage {
    // A radius may straddle a provider boundary even if the pin is covered.
    fn covers_watch(self, bounds: (f64, f64, f64, f64)) -> bool {
        let (w, s, e, n) = bounds;
        self.covers(bounds) && [(w,s), (w,n), (e,s), (e,n)]
            .into_iter().all(|(x,y)| self.covers((x,y,x,y)))
    }

    fn covers(self, bounds: (f64, f64, f64, f64)) -> bool {
        let (west, south, east, north) = bounds;
        let touches_nws = [
            (-125., 24., -66., 50.), (-180., 51., -130., 72.),
            (-161., 18., -154., 23.), (-69., 17., -64., 19.),
            (144., 13., 147., 21.), (-172., -15., -168., -10.),
        ].into_iter().any(|(x0, y0, x1, y1)| west <= x1 && east >= x0 && south <= y1 && north >= y0);
        let touches_canada = wxdata::eccc::in_view(bounds);
        // Keyless MeteoAlarm omits some countries and bulletins without inline polygons.
        (touches_nws || touches_canada)
            && (!touches_nws || self.nws_zones)
            && (!touches_canada || self.canada)
            && wxdata::meteoalarm::countries_in_view(bounds).is_empty()
    }
}

/// A background result plus the identity of the request that produced it.
enum OverlayDelivery {
    /// Work that is inline or already carries enough identity to reject itself at the receiver.
    Immediate(OverlayMsg),
    /// Current live polygons while additional boundaries or regions are still loading.
    AlertPreview {
        generation: u64,
        features: Vec<GeoFeature>,
    },
    MrmsFrame {
        layer: crate::render::FieldLayer,
        at: Option<DateTime<Utc>>,
        generation: u64,
        frame: Box<MrmsLoopFrame>,
    },
    Fetched {
        lane: RequestLane,
        generation: u64,
        result: Result<OverlayMsg, String>,
    },
}

fn overlay_result_error(result: &Result<OverlayMsg, String>) -> Option<&str> {
    match result {
        Err(error) | Ok(OverlayMsg::Obs(_, Err(error))) => Some(error),
        _ => None,
    }
}

fn registered_display_field(
    frame: &wxdata::field::FieldFrame,
    max_dim: usize,
) -> Option<wxdata::mrms::MrmsField> {
    match frame.descriptor.value_kind {
        wxdata::field::ValueKind::Categorical | wxdata::field::ValueKind::Mask => {
            (frame.grid.nx.max(frame.grid.ny) > max_dim).then(|| frame.field().subsampled(max_dim))
        }
        _ => frame.field().decimated_display(max_dim),
    }
}

#[derive(Clone, Copy)]
enum MrmsWindowEdge {
    After(DateTime<Utc>),
    Before(DateTime<Utc>),
}

fn mrms_history_frames<T, F: std::future::Future<Output = T>>(
    mut keys: Vec<String>,
    selected: Option<&str>,
    edge: Option<MrmsWindowEdge>,
    fetch: impl FnMut(String) -> F,
) -> impl futures_util::Stream<Item = T> {
    use futures_util::StreamExt;
    if let Some(edge) = edge {
        keys.retain(|key| wxdata::mrms::key_time(key).is_some_and(|time| match edge {
            MrmsWindowEdge::After(from) => time > from,
            MrmsWindowEdge::Before(from) => time < from,
        }));
        if matches!(edge, MrmsWindowEdge::Before(_)) {
            keys.reverse();
        }
        // Crossing an archive boundary must present the nearest scan in that direction first.
        return futures_util::stream::iter(keys).map(fetch).buffered(3).left_stream();
    }
    keys.reverse();
    if let Some(index) = selected.and_then(|selected| keys.iter().position(|key| key == selected)) {
        keys[..=index].rotate_right(1);
    }
    futures_util::stream::iter(keys).map(fetch).buffer_unordered(3).right_stream()
}

/// What a primary pointer gesture on the map does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum MapTool {
    /// Interrogate storm cells / overlay features (the default).
    #[default]
    Interrogate,
    /// Measure great-circle distance/bearing between two clicks.
    Measure,
    /// Place a storm center, then a forecast endpoint; edit motion and cone in the tool chip.
    StormTrack,
    /// Select opposite corners and calculate exact native-value area statistics.
    RegionStats,
    /// Drop a location marker at the clicked point.
    Marker,
    /// Draw a two-click line, then reconstruct a vertical cross-section along it.
    CrossSection,
    /// Click a point to pull an HRRR point sounding (Skew-T / hodograph).
    Sounding,
    /// Click to set your position for chase mode (follow-me + nearest-radar handoff).
    Chase,
    /// Click start, optional waypoints, and destination for road routing.
    Route,
    /// Click a point for the plain NWS forecast there (7-day + hourly).
    Forecast,
    /// Click a point to list historical tornado tracks near it (SPC climatology).
    Climatology,
    /// Freehand annotation: drag to draw a line on the map (session-only).
    Draw,
    /// Click out a watch zone vertex by vertex; double-click (or Enter) closes and names it.
    AlertZone,
    /// Drag outward from a point to frame it, then return to normal map navigation.
    BoxZoom,
}

/// User-drawn motion estimate, independent of the provider's automatic cell tracks.
struct ManualStormTrack {
    origin: Option<[f64; 2]>,
    endpoint_set: bool,
    bearing_deg: f64,
    speed_kt: f64,
    horizon_min: u16,
    cone_half_angle_deg: f64,
    /// 0 = kt, 1 = mph, 2 = km/h.
    speed_unit: u8,
}

impl Default for ManualStormTrack {
    fn default() -> Self {
        Self { origin: None, endpoint_set: false, bearing_deg: 0.0, speed_kt: 30.0, horizon_min: 60, cone_half_angle_deg: 15.0, speed_unit: 0 }
    }
}

impl ManualStormTrack {
    fn click(&mut self, point: [f64; 2]) {
        let Some(origin) = self.origin else {
            self.origin = Some(point);
            self.endpoint_set = false;
            return;
        };
        if self.endpoint_set {
            self.origin = Some(point);
            self.endpoint_set = false;
            return;
        }
        let (distance_km, bearing) = crate::geo::great_circle(origin, point);
        self.bearing_deg = bearing;
        self.speed_kt = (distance_km / (self.horizon_min as f64 / 60.0) / 1.852).clamp(0.0, 150.0);
        self.endpoint_set = true;
    }

    fn point_at(&self, minutes: u16) -> Option<[f64; 2]> {
        let origin = self.origin?;
        Some(crate::geo::destination_point(origin, self.bearing_deg, self.speed_kt * 1.852 * minutes as f64 / 60.0))
    }
}

/// What a computed blockage raster was built for. Any change here (site, tilt, or a pan/zoom past
/// the quantization) makes the resident raster stale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlockageKey {
    site: String,
    /// Tilt elevation in millidegrees (an integer so the key can be compared).
    tilt_mdeg: i32,
    /// The world-space rect, in units of 1e-7 world (~2 m at the equator).
    world: [i64; 4],
}

/// A placefile label/marker the egui painter draws over the map.
pub(crate) struct PlaceLabel {
    pub color: egui::Color32,
    pub pos: [f64; 2],
    /// `Object:` anchor: when set, `pos` is a pixel offset from this point rather than a position.
    pub anchor: Option<[f64; 2]>,
    pub hover: String,
    pub kind: PlaceLabelKind,
}

/// What a [`PlaceLabel`] draws.
pub(crate) enum PlaceLabelKind {
    Text(String),
    /// An icon with no usable sheet (none declared, or the image hasn't loaded): ring + dot.
    Marker,
    /// One cell of a loaded icon sheet, rotated `angle` degrees clockwise.
    Sprite {
        tex: egui::TextureId,
        uv: egui::Rect,
        size: egui::Vec2,
        hot: egui::Vec2,
        angle: f32,
    },
}

/// How loud a [`Toast`] is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Error,
}

/// Auxiliary-feed failures waiting to be told to the user.
///
/// A global rather than a channel: these happen in half a dozen spawned tasks across three
/// different message enums, and none of them owns a sender. The app drains it once a frame.
///
/// ponytail: unbounded and process-wide, which is fine for something drained every frame and
/// gated to one toast per feed. A sender per task is the upgrade if it ever needs ordering
/// against the other messages.
static FEED_ERRORS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// How many undrained feed errors are kept. More than fits on screen, far less than a failing
/// network produces over an afternoon.
const MAX_FEED_ERRORS: usize = 64;

/// Log an auxiliary feed's failure and queue it for the user.
///
/// "Auxiliary" means a feed whose failure leaves the rest of its layer standing — buoys inside
/// the station plot, Windy inside the webcams. Those used to fail into the log alone, which is
/// indistinguishable from the feed simply having nothing to show.
pub(crate) fn note_feed_error(feed: impl Into<String>, err: impl std::fmt::Display) {
    let feed = feed.into();
    log::warn!("{feed}: {err}");
    if let Ok(mut q) = FEED_ERRORS.lock() {
        // Bounded because the drain is per frame and frames are not guaranteed: a hidden browser
        // tab does not draw, and a network that is failing produces one of these per feed per
        // refresh. The newest are the ones worth showing when the frames come back.
        if q.len() >= MAX_FEED_ERRORS {
            q.remove(0);
        }
        q.push((feed, err.to_string()));
    }
}

/// A short-lived note about something the user just did.
pub(crate) struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub at: Instant,
}

/// The ZDR-column cache: the volume it was computed for, its columns, and the bright band the
/// same pass found.
/// A place the proximity alerts watch: a saved marker, or wherever the GPS says you are.
struct WatchedPoint {
    /// The marker's stable id; cooldowns key on this, never on the name.
    id: String,
    name: String,
    lon: f64,
    lat: f64,
    radius_mi: f64,
}

/// Cooldown key for the follow-GPS pseudo-marker, which has no entry in the settings.
const GPS_POINT_ID: &str = "gps";

/// A volume key with the detector thresholds folded in, so moving a slider recomputes instead of
/// handing back the answer to the previous question.
type TunedKey = ((usize, String, usize), u64);

type ZdrCache = (
    TunedKey,
    Vec<wxdata::dualpol::ZdrColumnHit>,
    Option<wxdata::dualpol::BrightBand>,
);

fn retain_zdr_cache(cache: &mut Option<ZdrCache>, key: &TunedKey, has_levels: bool) {
    if !has_levels || cache.as_ref().is_some_and(|(cached, ..)| cached != key) {
        *cache = None;
    }
}

/// Per-field-layer UI + fetch state (toggle, pending upload, refresh clock).
#[derive(Default)]
pub(crate) struct FieldState {
    pub pending: Option<crate::render::MrmsUpload>,
    /// The displayed grid stays available for palette changes, including paused playback.
    reflectivity_upload: Option<uploads::ReflectivityUpload>,
    /// Original LUT and shared grid for restoring derived-layer colors without a refetch.
    palette_grid: Option<(Option<&'static str>, crate::render::MrmsUpload)>,
    /// Native values and provenance for registry-backed products. GPU uploads remain display-only.
    pub frame: Option<wxdata::field::FieldFrame>,
    /// Small common metadata retained for direct-color fields that have no scalar `FieldFrame`.
    pub metadata: Option<(wxdata::field::GridSpec, wxdata::field::DataStamp)>,
    mrms_measurement: Option<MrmsMeasurement>,
    pub last_fetch: Option<Instant>,
    /// Analysis time used by the current native-satellite request (`None` inside = live).
    pub requested_time: Option<Option<DateTime<Utc>>>,
    pub requested_scene: Option<wxdata::abi::Scene>,
    /// Station selector for a pane-local Level III grid.
    pub requested_site: Option<String>,
    /// Since when no pane has drawn this layer. Its GPU texture (up to 8192 px of R8) is freed
    /// after [`FIELD_EVICT`]; before this, thirty-five layers could stay resident until exit.
    pub off_since: Option<Instant>,
}

struct MrmsLoop {
    layer: crate::render::FieldLayer,
    frames: Vec<MrmsLoopFrame>,
    history_generation: u64,
    follow_newest_history: bool,
    index: usize,
    playing: bool,
    last_step: Instant,
    paint_token: u64,
    queued_live: Option<(u64, Vec<MrmsLoopFrame>)>,
    queued_live_complete: bool,
    requested_at: Option<DateTime<Utc>>,
    follow_through_archive: bool,
    reverse_playback: bool,
    follow_from: Option<DateTime<Utc>>,
    backward_from: Option<DateTime<Utc>>,
    error: Option<String>,
    loading: bool,
}

#[derive(Clone)]
struct MrmsLoopFrame {
    grid: wxdata::field::GridSpec,
    stamp: wxdata::field::DataStamp,
    descriptor: &'static wxdata::field::FieldDescriptor,
    upload: crate::render::MrmsUpload,
    palette_gen: u64,
}

#[derive(Clone, Copy)]
enum MrmsMeasurement {
    Needed,
    Playing,
    Loading,
    Retry(Instant),
}

impl FieldState {
    fn measurement_status(&self) -> Option<&'static str> {
        Some(match self.mrms_measurement? {
            MrmsMeasurement::Needed | MrmsMeasurement::Loading => "Preparing measurement",
            MrmsMeasurement::Playing => "Pause playback to measure",
            MrmsMeasurement::Retry(_) => "Measurement unavailable · retrying",
        })
    }

    fn accept_mrms_measurement(&mut self, frame: wxdata::field::FieldFrame) -> bool {
        if self.mrms_measurement.is_none() || self.metadata.as_ref().is_none_or(|(grid, stamp)| {
            *grid != frame.grid || stamp.source_identity != frame.stamp.source_identity
                || stamp.valid_time != frame.stamp.valid_time
        }) {
            return false;
        }
        self.frame = Some(frame);
        self.mrms_measurement = None;
        true
    }

    fn evict_if_unused(&mut self, wanted: bool, now: Instant, ctx: &egui::Context) -> bool {
        if wanted {
            self.off_since = None;
            return false;
        }
        if self.frame.is_none() && self.metadata.is_none() && self.pending.is_none()
            && self.reflectivity_upload.is_none() && self.palette_grid.is_none()
            && self.last_fetch.is_none() && self.mrms_measurement.is_none()
        {
            return false;
        }
        let since = *self.off_since.get_or_insert(now);
        let remaining = FIELD_EVICT.saturating_sub(now.saturating_duration_since(since));
        if !remaining.is_zero() {
            ctx.request_repaint_after(remaining);
            return false;
        }
        self.frame = None;
        self.metadata = None;
        self.mrms_measurement = None;
        self.pending = None;
        self.reflectivity_upload = None;
        self.palette_grid = None;
        self.last_fetch = None;
        self.off_since = None;
        true
    }

    fn select_site(&mut self, site: Option<&str>) {
        if self.requested_site.as_deref() == site { return; }
        self.frame = None;
        self.metadata = None;
        self.mrms_measurement = None;
        self.pending = None;
        self.palette_grid = None;
        self.last_fetch = None;
        self.requested_site = site.map(str::to_owned);
    }
}

struct RegionAnalysis {
    product: &'static str,
    units: &'static str,
    valid: DateTime<Utc>,
    stats: wxdata::field::RegionStats,
    correlation: Option<RegionCorrelation>,
}

struct RegionCorrelation {
    product: &'static str,
    units: &'static str,
    stats: wxdata::field::CorrelationStats,
}

struct RadarTimeSeries {
    moment: Moment,
    lon: f64,
    lat: f64,
    samples: Vec<wxdata::level2::NativeTimeSample>,
}

/// How long a field layer stays uploaded after the last pane turns it off. Long enough that
/// toggling a layer to compare it against another doesn't re-fetch, short enough that an
/// afternoon of browsing doesn't end with every layer's texture still on the GPU.
const FIELD_EVICT: std::time::Duration = std::time::Duration::from_secs(300);

use crate::cloud::SyncMsg;

/// Where a pending screenshot is delivered: saved to a file, or copied to the clipboard, or
/// captured as one frame of a loop-GIF export.
enum ShotDest {
    File(std::path::PathBuf),
    #[cfg(target_arch = "wasm32")]
    Download,
    Clipboard,
    Loop { source: String, token: u64, request: egui::UserData },
    /// Pushed to the user's ntfy topic as an attachment, captioned with this title.
    Push(String),
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    StudioPush(String),
    /// Written silently for the Android home-screen widget to pick up.
    #[cfg(target_os = "android")]
    Widget(std::path::PathBuf),
}

impl ShotDest {
    fn capture_data(&self) -> egui::UserData {
        match self {
            Self::Loop { request, .. } => request.clone(),
            _ => egui::UserData::default(),
        }
    }
}

/// In-progress loop export (GIF or MP4): steps the active timeline, grabbing one screenshot per
/// frame.
struct LoopExport {
    aspect: u8,
    view_index: usize,
    dest: std::path::PathBuf,
    format: crate::loopexport::LoopFormat,
    cursor: crate::timeline::ExportCursor,
    prior_cut: Option<crate::view::RecoveryCut>,
    targets: Vec<String>,
    frames: Vec<image::RgbaImage>,
    capture_dimensions: Option<((u32, u32), (u32, u32))>,
    /// Slots still to capture (counts down as frames are grabbed).
    remaining: usize,
    requested_count: usize,
    wait_started: wxdata::clock::Instant,
    /// A screenshot has been requested; waiting for its event.
    capturing: bool,
    /// Playback speed the scrubber was set to when the export started — the exported clip plays
    /// at the speed the user was watching, instead of a hardcoded 5 fps.
    fps: f32,
    site: Option<String>,
    product: String,
    units: &'static str,
    tilt: usize,
    center: [f64; 2],
    zoom: f64,
    sources: Vec<String>,
}

struct LoopEncoding {
    control: crate::loopexport::ExportControl,
    total: usize,
    #[cfg(not(target_arch = "wasm32"))]
    dest: std::path::PathBuf,
    #[cfg(target_arch = "wasm32")]
    cancel_browser: js_sys::Function,
}

#[derive(Default)]
struct PlacefileGates {
    times: Vec<DateTime<Utc>>,
    ranges: Vec<f32>,
}

impl PlacefileGates {
    fn new<'a>(items: impl Iterator<Item = &'a wxdata::placefile::PlaceItem>) -> Self {
        let mut gates = Self::default();
        for item in items {
            if let Some((start, end)) = item.time {
                gates.times.push(start);
                // TimeRange includes both endpoints.
                if let Some(after_end) = end.checked_add_signed(chrono::Duration::nanoseconds(1)) {
                    gates.times.push(after_end);
                }
            }
            if item.threshold_nmi > 0.0 { gates.ranges.push(item.threshold_nmi); }
        }
        gates.times.sort_unstable();
        gates.times.dedup();
        gates.ranges.sort_unstable_by(f32::total_cmp);
        gates.ranges.dedup();
        gates
    }

    fn view(&self, now: DateTime<Utc>, range: f32) -> PlacefileView {
        PlacefileView { now, range, bucket: [
            self.times.partition_point(|&time| time <= now),
            self.ranges.partition_point(|&threshold| threshold < range),
        ] }
    }
}

#[derive(Clone, Copy)]
struct PlacefileView {
    now: DateTime<Utc>,
    range: f32,
    bucket: [usize; 2],
}

impl PlacefileView {
    fn shows(self, item: &wxdata::placefile::PlaceItem) -> bool {
        !(item.threshold_nmi > 0.0 && self.range > item.threshold_nmi)
            && item.time.is_none_or(|(start, end)| self.now >= start && self.now <= end)
    }
}

#[cfg(test)]
#[test]
fn placefile_buckets_track_exact_visibility_and_reuse_the_mesh_between_boundaries() {
    let start = "2026-11-19T22:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let end = start + chrono::Duration::minutes(5);
    let tick = chrono::Duration::nanoseconds(1);
    let item = wxdata::placefile::PlaceItem {
        time: Some((start, end)), threshold_nmi: 41.25, anchor: None, properties: None,
        kind: wxdata::placefile::PlaceKind::Line { color: [255; 4], width: 1.0, pts: Vec::new() },
    };
    let gates = PlacefileGates::new(std::iter::once(&item));
    let before = gates.view(start - tick, 41.25);
    let first = gates.view(start, 41.25);
    let last = gates.view(end, 41.25);
    let after = gates.view(end + tick, 41.25);
    let farther = gates.view(start, 41.26);
    assert!(!before.shows(&item) && !after.shows(&item) && !farther.shows(&item));
    assert!(first.shows(&item) && last.shows(&item));
    assert_eq!(first.bucket, last.bucket);
    for hidden in [before, after, farther] { assert_ne!(hidden.bucket, first.bucket); }
    assert_eq!(gates.times.get(before.bucket[0]), Some(&start));
    assert_eq!(gates.times.get(first.bucket[0]), Some(&(end + tick)));
    assert_eq!(gates.times.get(after.bucket[0]), None);
    assert_eq!(PlacefileGates::default().view(start, 1.0).bucket,
        PlacefileGates::default().view(end, 200.0).bucket);
}

/// A placefile the app has fetched and is tracking (mirrors a PlacefileConfig by URL).
struct LoadedPlacefile {
    /// A URL, or the synthetic `plugin:<name>` key for a plugin-produced overlay.
    url: String,
    enabled: bool,
    pf: wxdata::placefile::Placefile,
    last_fetch: Option<Instant>,
    loaded: bool,
    /// Why the last load failed, if it did.
    error: Option<String>,
    attributes: Vec<String>,
}

struct ReplayPlacefile {
    config: crate::settings::PlacefileConfig,
    file: wxdata::placefile::Placefile,
}

/// A saved replay may supply a different version of a live GIS overlay with the same name.
fn configured_placefiles<'a>(
    configs: &'a [crate::settings::PlacefileConfig],
    live: &'a [LoadedPlacefile],
    replay: &'a [ReplayPlacefile],
) -> impl Iterator<Item = (&'a wxdata::placefile::Placefile, f32)> {
    let configured = configs.iter().filter_map(|config| {
        if let Some(archived) = replay.iter().find(|layer| layer.config.url == config.url) {
            return archived.config.enabled.then_some((&archived.file, archived.config.opacity));
        }
        let layer = live.iter().find(|layer| layer.url == config.url && layer.enabled)?;
        Some((&layer.pf, config.opacity))
    });
    let additional = replay.iter()
        .filter(|layer| layer.config.enabled && !configs.iter().any(|config| config.url == layer.config.url))
        .map(|layer| (&layer.file, layer.config.opacity));
    configured.chain(additional)
}

#[test]
fn replay_overlays_shadow_live_sources_without_replacing_them() {
    let config = crate::settings::PlacefileConfig {
        url: "gis:routes.geojson".into(),
        enabled: true,
        opacity: 1.0,
        gis_label_field: None,
        gis_color_field: None,
        gis_valid_start_field: None,
        gis_valid_end_field: None,
    };
    let current = LoadedPlacefile {
        url: config.url.clone(),
        enabled: true,
        pf: wxdata::placefile::Placefile { title: "current routes".into(), ..Default::default() },
        last_fetch: None,
        loaded: true,
        error: None,
        attributes: Vec::new(),
    };
    let recorded = ReplayPlacefile {
        config: crate::settings::PlacefileConfig { opacity: 0.5, ..config.clone() },
        file: wxdata::placefile::Placefile { title: "saved routes".into(), ..Default::default() },
    };
    let (configs, live, replay) = ([config], [current], [recorded]);
    let names = |archive: &[ReplayPlacefile]| {
        configured_placefiles(&configs, &live, archive)
            .map(|(file, opacity)| (file.title.clone(), opacity))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&replay), vec![("saved routes".to_string(), 0.5)]);
    assert_eq!(names(&[]), vec![("current routes".to_string(), 1.0)]);
}

#[cfg(target_arch = "wasm32")]
struct ReplayPlacefiles {
    pack: Arc<crate::webcache::Pack>,
    layers: Vec<ReplayPlacefile>,
}

use crate::imports::stored_gis;

/// Scrubbing loads neighboring scans on either side, nearest first.
const SCRUB_PREFETCH_OFFSETS: &[isize] = &[1, -1, 2, -2];

fn cached_loop_tail(frames: &[Identifier], window: usize, cached: impl Fn(&str) -> bool) -> usize {
    let tail = &frames[frames.len().saturating_sub(window.max(1))..];
    tail.iter().rev().take_while(|id| cached(id.name())).count()
}

fn lightweight_autoplay_ready(ready: usize, wanted: usize, listed: usize, head_painted: bool) -> bool {
    // A new feed can list fewer scans than the saved frame count. Wait for that entire
    // available tail and its first paint, but never start an animation with just one scan.
    head_painted && ready >= wanted.min(listed).max(2)
}

/// Upper bound for browser live replay. The current scan's measured gate payload and the web
/// budget still decide which choices are available; small scans can use the full frame catalog.
const WEB_LOOP_WINDOW: usize = 250;
/// Desktop's largest selectable loop, plus two slots below for the head and an in-flight scan.
/// The separate encoded-payload budget still evicts large scans before this count is reached.
pub const NATIVE_LOOP_WINDOW: usize = 250;
pub const NATIVE_SCAN_CACHE_CAPACITY: usize = NATIVE_LOOP_WINDOW + 2;

/// Session limits only. The user's saved loop length and web budget travel between devices.
struct RadarLimits {
    payload_bytes: usize,
    binned_bytes_per_pane: usize,
    live_frames: usize,
    cache_scans: usize,
    /// Background downloads in addition to the live head and the selected frame.
    prefetch: usize,
}

impl RadarLimits {
    #[cfg(target_arch = "wasm32")]
    fn current(settings: &Settings) -> Self {
        Self::web(settings.web_radar_memory_mib, crate::family_hub())
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn web(saved_mib: usize, family_hub: bool) -> Self {
        // Gate bytes exclude the worker's decode scratch, GPU textures and per-pane sweeps.
        // Bound small Level III loops by count as well as large Level II volumes by bytes.
        let live_frames = if family_hub { 4 } else { WEB_LOOP_WINDOW };
        Self {
            payload_bytes: (if family_hub { 128 } else { saved_mib.clamp(192, 768) }) * 1024 * 1024,
            binned_bytes_per_pane: (if family_hub { 16 } else { 32 }) * 1024 * 1024,
            live_frames,
            cache_scans: live_frames + 4,
            prefetch: if family_hub { 1 } else { 2 },
        }
    }

    #[cfg(any(test, target_os = "android"))]
    fn android(memory_mib: usize) -> Self {
        // Keep the original floor on small phones. A full Level II scan can exceed
        // 46 MiB, so allow up to 1/32 of RAM for gates on larger devices.
        let payload_mib = (memory_mib / 32).clamp(96, 256);
        let live_frames = 6;
        Self {
            payload_bytes: payload_mib * 1024 * 1024,
            binned_bytes_per_pane: 16 * 1024 * 1024,
            live_frames,
            // Reflectivity and velocity are distinct Level III objects in a linked pair.
            cache_scans: 2 * live_frames + 2,
            prefetch: 2,
        }
    }

    #[cfg(target_os = "android")]
    fn current(_: &Settings) -> Self {
        static MEMORY_MIB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        Self::android(*MEMORY_MIB.get_or_init(|| {
            std::fs::read_to_string("/proc/meminfo").ok().and_then(|info| {
                let total = info.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
                total.split_whitespace().next()?.parse::<usize>().ok()
            }).unwrap_or(0) / 1024
        }))
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn current(_: &Settings) -> Self {
        Self { payload_bytes: NATIVE_RADAR_PAYLOAD_BUDGET, binned_bytes_per_pane: 64 * 1024 * 1024,
            live_frames: NATIVE_LOOP_WINDOW, cache_scans: NATIVE_SCAN_CACHE_CAPACITY, prefetch: 4 }
    }

    fn live_window(&self, scan_bytes: usize) -> usize {
        web_loop_window_for_bytes(scan_bytes, self.payload_bytes).min(self.live_frames)
    }
}

fn web_loop_window_for_bytes(scan_bytes: usize, budget: usize) -> usize {
    // Let the initial listing cover the default loop before the first measured scan.
    if scan_bytes == 0 { return crate::settings::DEFAULT_LIVE_LOOP_FRAMES; }
    // Leave space for the displayed live head and background work during a rolling loop.
    (budget / scan_bytes).saturating_sub(2).clamp(1, WEB_LOOP_WINDOW)
}

fn shared_head_source(views: &[MapView], idx: usize, poll_secs: u64) -> Option<usize> {
    let target = &views[idx];
    if !target.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
        || !target.timeline.following || target.timeline.live_looping()
        || target.feed_recovery.probe.is_some() { return None; }
    views.iter().enumerate().filter(|(i, source)| {
        *i != idx && target.site.is_some() && source.site == target.site
            && source.loaded_site == source.site
            && source.preview_base_product == target.preview_base_product
            && source.feed_recovery.requested() == target.feed_recovery.requested()
            && source.timeline.following && !source.timeline.live_looping()
            && source.retained_station.is_none() && !source.loading && source.error.is_none()
            && source.feed_recovery.probe.is_none()
            && source.head_request.pending_name().is_none()
            && source.last_poll.is_some_and(|at| at.elapsed().as_secs() < poll_secs)
            && source.volume.as_ref().is_some_and(|volume| {
                volume.live_status.is_none()
                    && match target.preview_base_product {
                        Some(moment) => wxdata::level3::is_base_frame_for(&volume.name, moment),
                        None => !wxdata::level3::is_base_frame(&volume.name),
                    }
                    && target.volume.as_ref().filter(|_| target.retained_station.is_none())
                        .is_none_or(|current| current.time <= volume.time)
            })
    }).max_by_key(|(_, source)| source.volume.as_ref().map(|volume| volume.time))
        .map(|(i, _)| i)
}

/// Provider freshness compares acquisition with acquisition, never an archive's volume-start key.
fn newest_radial_time(scan: &Scan) -> Option<DateTime<Utc>> {
    scan.sweeps().iter().flat_map(|sweep| sweep.radials())
        .map(|radial| radial.collection_timestamp()).max()
        .and_then(DateTime::from_timestamp_millis)
}

/// What is currently uploaded to the GPU, so we only re-bin/re-upload on a real change.
/// The trailing option is the storm-motion (east, north) m/s for storm-relative velocity.
///
/// The palette generation is deliberately *not* in here — it rides alongside in `pane_lut`, so
/// a color-table change re-bakes the 3 KB LUT without re-binning or re-uploading the sweep.
type ShownKey = (
    String,
    Moment,
    usize,
    Option<f32>,
    bool,
    Option<(u32, u32)>,
    bool,
    // CC/ZDR use this slot for the matched reflectivity cutoff (0 = unavailable).
    // Precipitation-tint generation: `None` when the tint is off, else the grid revision, so a
    // new precipitation-type grid or toggling the tint rebuilds the image.
    Option<u32>,
    Option<i64>,
    Option<u64>,
    bool,
);

/// An in-progress offline chase-pack download: the worker outcome channel, a cancel flag the
/// workers poll, and running tallies for the Map ▸ offline-pack progress bar.
struct ChasePack {
    rx: Receiver<Result<u64, String>>,
    manifest: crate::offline::MapPack,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    total: u64,
    done: u64,
    errors: u64,
    bytes: u64,
}

/// Build a windy.com permalink for a map position.
///
/// Grammar, from Windy's own URL-parameters documentation and matching the share links their
/// satellite view produces: `https://www.windy.com/?{overlay},{lat},{lon},{zoom}`. `lat,lon,zoom`
/// are required and must appear in that order; the overlay is optional and goes first. Two rules
/// worth keeping: **latitude comes before longitude** (the opposite of this codebase's own
/// `(lon, lat)` convention, which is exactly how that gets written backwards), and coordinates
/// must carry a decimal part or Windy ignores them.
///
/// Windy's zoom tops out at 18 and its overlay names are its own — `radar`, `satellite` and `cape`
/// all resolve, alongside the documented `wind`, `temp`, `rain` and friends.
fn windy_url(overlay: &str, lon: f64, lat: f64, zoom: f64) -> String {
    let z = zoom.round().clamp(3.0, 18.0) as u32;
    format!("https://www.windy.com/?{overlay},{lat:.3},{lon:.3},{z}")
}

/// `?embed` in the query string: this build is a chromeless pane inside another page's iframe.
/// Read once at startup — nobody flips it at runtime.
#[cfg(target_arch = "wasm32")]
fn is_embed() -> bool {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .is_some_and(|s| s.trim_start_matches('?').split('&').any(|p| p == "embed"))
}

fn resumable_start_view(view: &crate::settings::StartView) -> bool {
    (view.site.is_empty() || wxdata::sites::site_by_id(&view.site).is_some())
        && view.x.is_finite() && view.y.is_finite() && view.zoom.is_finite()
}

fn clear_worldwide_auto_source(ctx: &egui::Context, pane: usize) {
    ctx.data_mut(|data| {
        data.remove::<bool>(egui::Id::new(("worldwide_auto_source", pane)));
        data.remove::<(crate::tiles::BasemapStyle, f64)>(egui::Id::new(("worldwide_source_candidate", pane)));
    });
}

/// Browser fetch has no reqwest deadline; completing with an empty result permits another refresh.
async fn timed_imagery_catalog(
    deadline: Duration,
    fetch: impl std::future::Future<Output = Vec<DateTime<Utc>>>,
) -> Vec<DateTime<Utc>> {
    wxdata::task::timeout(deadline, fetch).await.unwrap_or_else(|error| {
        log::warn!("Imagery frame catalog: {error}");
        Vec::new()
    })
}

/// Composite imagery has no station gate values; clear native requests and products together.
fn configure_composite_view(view: &mut MapView, style: crate::tiles::BasemapStyle) {
    view.site = None;
    view.begin_station_switch();
    view.show_radar = false;
    view.fields_on.clear();
    view.custom_product = None;
    view.srv = false;
    view.tilt = 0;
    view.timeline.frames.clear();
    view.timeline.playing = false;
    view.loading = false;
    view.satellite = Default::default();
    view.satellite.follow_radar = false;
    view.satellite.source_slug = Some(style.slug().into());
    view.camera_placed = true;
    view.basemap = style;
}

#[cfg(not(target_arch = "wasm32"))]
fn is_embed() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
fn program_output() -> Option<String> {
    let query = web_sys::window()?.location().search().ok()?;
    query.trim_start_matches('?').split('&').find_map(|part| {
        let revision = part.strip_prefix("obs-output=")?;
        revision.parse::<u64>().ok().map(|_| revision.to_owned())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn program_output() -> Option<String> { None }

/// URL scheme for a shared view. One parser serves all three ways a view arrives: the
/// `HOOKECHO_GOTO` env var, the `goto.txt` the Android notification tap writes (which uses the
/// site-less `,lon,lat,zoom` form), and a tapped `hookecho://goto/…` link.
const GOTO_SCHEME: &str = "hookecho://goto/";

/// A parsed deep link. `moment`/`tilt` stay `None` unless the link named them, so a link that
/// only says where to look leaves the product the viewer already had.
struct Goto {
    site: String,
    lon: f64,
    lat: f64,
    zoom: f64,
    time: Option<DateTime<Utc>>,
    moment: Option<Moment>,
    tilt: Option<usize>,
    basemap: Option<String>,
    /// Omitted in old links, so those preserve the recipient's current camera orientation.
    globe: Option<bool>,
    pitch_deg: Option<f64>,
    bearing_deg: Option<f64>,
    /// Outer `None`: the link said nothing about the threshold, so the viewer keeps its own.
    /// Inner `None`: the link said `thr:off`, which turns the threshold off on purpose.
    threshold: Option<Option<f32>>,
    srv: bool,
}

/// Parse `[hookecho://goto/]SITE[,lon,lat,zoom][,extra…]`, where each extra is an RFC3339 time, a
/// moment code (`VEL`), a tilt index, a basemap (`bm:dark`), camera orientation
/// (`proj:merc`, `pitch:42`, `brg:90`), a threshold (`thr:25` / `thr:off`)
/// or the literal `srv` — sniffed by shape, so their order does not matter. A bare `SITE` flies to the site itself; the site may be
/// empty when lon/lat are given.
fn parse_goto(v: &str) -> Option<Goto> {
    let v = v.trim().strip_prefix(GOTO_SCHEME).unwrap_or(v.trim());
    // Chat clients and mail readers hand the link back percent-encoded, commas and the time's
    // colons included, so decode the whole thing before splitting. No field here can legitimately
    // hold a comma, which is what makes decoding first the safe direction. Anything that isn't a
    // valid escape survives as typed, so a stray `%` doesn't lose the link.
    let decoded = percent_encoding::percent_decode_str(v).decode_utf8_lossy();
    let p: Vec<String> = decoded.split(',').map(|s| s.trim().to_string()).collect();
    let mut g = if p.len() == 1 {
        let s = wxdata::sites::site_by_id(&p[0])?;
        // Same zoom a cold start picks for the default site.
        Goto {
            site: s.id.to_string(),
            lon: s.longitude as f64,
            lat: s.latitude as f64,
            zoom: 8.0,
            time: None,
            moment: None,
            tilt: None,
            basemap: None,
            globe: None,
            pitch_deg: None,
            bearing_deg: None,
            threshold: None,
            srv: false,
        }
    } else {
        let (Some(site), Some(Ok(lon)), Some(Ok(lat)), Some(Ok(zoom))) = (
            p.first(),
            p.get(1).map(|s| s.parse()),
            p.get(2).map(|s| s.parse()),
            p.get(3).map(|s| s.parse()),
        ) else {
            return None;
        };
        let requested_site = site.to_ascii_uppercase();
        let site = if requested_site.is_empty() {
            requested_site
        } else if let Some(site) = wxdata::sites::site_by_id(&requested_site) {
            site.id.to_string()
        } else {
            let nearest = crate::geo::nearest_site_id(lon, lat).unwrap_or_default();
            log::warn!("goto: unknown radar site {requested_site:?}; using nearest {nearest:?}");
            nearest
        };
        Goto {
            site,
            lon,
            lat,
            zoom,
            time: None,
            moment: None,
            tilt: None,
            basemap: None,
            globe: None,
            pitch_deg: None,
            bearing_deg: None,
            threshold: None,
            srv: false,
        }
    };
    for s in p.iter().skip(4).filter(|s| !s.is_empty()) {
        if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
            g.time = Some(t.with_timezone(&Utc));
        } else if let Some(m) = Moment::from_code(s) {
            g.moment = Some(m);
        } else if let Ok(i) = s.parse::<usize>() {
            g.tilt = Some(i);
        } else if let Some(slug) = s.strip_prefix("bm:") {
            g.basemap = Some(slug.to_string());
        } else if let Some(projection) = s.strip_prefix("proj:") {
            g.globe = match projection { "globe" => Some(true), "merc" => Some(false), _ => None };
        } else if let Some(value) = s.strip_prefix("pitch:") {
            g.pitch_deg = value.parse::<f64>().ok().filter(|v| v.is_finite());
        } else if let Some(value) = s.strip_prefix("brg:") {
            g.bearing_deg = value.parse::<f64>().ok().filter(|v| v.is_finite());
        } else if let Some(t) = s.strip_prefix("thr:") {
            // The value is in the moment's own unit, which is what the slider stores: dBZ for
            // reflectivity, m/s for velocity. Not the display unit — a link must mean the same
            // thing whichever Units the recipient has set.
            g.threshold = if t.eq_ignore_ascii_case("off") {
                Some(None)
            } else if let Ok(v) = t.parse::<f32>() {
                Some(Some(v))
            } else {
                log::warn!("goto: want thr:<number> or thr:off, got {s:?}");
                None
            };
        } else if s.eq_ignore_ascii_case("srv") {
            g.srv = true;
        } else {
            log::warn!("goto: ignoring unrecognized field {s:?}");
        }
    }
    Some(g)
}

/// The shareable link for a view. Native gets the `hookecho://` scheme the OS has registered; the
/// browser build gets its own origin with the state in the fragment, which never leaves the client
/// — no server, cache or worker ever sees where someone is looking.
#[cfg(test)]
fn goto_link(g: &Goto) -> String {
    let site = &g.site;
    let (lon, lat, zoom) = (g.lon, g.lat, g.zoom);
    let t = g
        .time
        .map(|t| format!(",{}", t.to_rfc3339()))
        .unwrap_or_default();
    // Defaults stay out of the link: a field that isn't there leaves the recipient's own alone,
    // which is the whole contract of the trailing fields.
    let m = match g.moment {
        Some(m) if m != Moment::Reflectivity => format!(",{}", m.short_name()),
        _ => String::new(),
    };
    let z = match g.tilt {
        Some(i) if i != 0 => format!(",{i}"),
        _ => String::new(),
    };
    // Only an active threshold travels. Sharing "no threshold" as `thr:off` would override the
    // recipient's own setting with a default nobody chose.
    let thr = g
        .threshold
        .flatten()
        .map(|v| format!(",thr:{v}"))
        .unwrap_or_default();
    let basemap = g.basemap.as_ref().map(|s| format!(",bm:{s}")).unwrap_or_default();
    let projection = g.globe.map(|globe| if globe { ",proj:globe" } else { ",proj:merc" }).unwrap_or("");
    let pitch = g.pitch_deg.map(|v| format!(",pitch:{v:.1}")).unwrap_or_default();
    let bearing = g.bearing_deg.map(|v| format!(",brg:{v:.1}")).unwrap_or_default();
    let srv = if g.srv { ",srv" } else { "" };
    let body = format!("{site},{lon:.4},{lat:.4},{zoom:.1}{t}{m}{z}{thr}{basemap}{projection}{pitch}{bearing}{srv}");
    #[cfg(target_arch = "wasm32")]
    {
        let origin = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_default();
        format!("{origin}/#goto={body}")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        format!("{GOTO_SCHEME}{body}")
    }
}

/// The credit line a radar network's licence asks for, or `None` for one that asks for nothing
/// (NOAA's WSR-88Ds and TDWRs are public domain). One arm per source, added as sources are.
///
/// ponytail: a function, not a NOTICE file or a licence registry. Attribution belongs on the map
/// beside the data it covers; if a distribution ever needs a bundled notice, generate it from here.
fn data_attribution(site_id: &str) -> Option<&'static str> {
    match wxdata::sites::network(site_id) {
        wxdata::sites::Network::Dwd => Some("Radar data © Deutscher Wetterdienst (DL-DE/BY-2.0)"),
        // ORD publishes every member's data under one licence, and the credit EUMETNET asks for
        // names the network rather than the twenty national services behind it.
        wxdata::sites::Network::Opera => {
            Some("Radar data © EUMETNET OPERA / OpenRadarData (CC BY 4.0)")
        }
        _ => None,
    }
}

/// How a lightning flash looks at `age_secs`: bright white-hot when it just happened, fading to a
/// dim orange ember by the end of the window. The brightness IS the recency cue — a map of
/// same-colored dots says where lightning has been, not where it is now.
/// Most strikes kept at once. A continent-wide topic on an active night runs tens of thousands
/// an hour, and the painter walks the whole deque every frame.
const STRIKE_CAP: usize = 20_000;

/// How long a strike stays on the map. Same window as the GLM feed, so the two layers age alike.
const STRIKE_WINDOW_SECS: i64 = 900;

/// Cyan-white for a fresh strike fading to deep blue, deliberately nothing like [`glm_style`]'s
/// white-to-orange: with both layers on, colour is the only thing telling optical flashes from
/// ground strikes.
fn strike_style(age_secs: f32) -> (egui::Color32, f32) {
    let t = (age_secs / STRIKE_WINDOW_SECS as f32).clamp(0.0, 1.0);
    let r = 3.4 - 1.4 * t;
    let lerp = |a: f32, b: f32| (a + (b - a) * t) as u8;
    (
        egui::Color32::from_rgba_unmultiplied(
            lerp(225.0, 40.0),
            lerp(250.0, 90.0),
            lerp(255.0, 220.0),
            lerp(255.0, 70.0),
        ),
        r,
    )
}

fn glm_style(age_secs: f32) -> (egui::Color32, f32) {
    const WINDOW: f32 = 900.0; // 15 minutes, matching the feed
    let t = (age_secs / WINDOW).clamp(0.0, 1.0);
    // Newest flashes get a slightly bigger dot so a live storm reads at a glance.
    let r = 3.4 - 1.4 * t;
    let lerp = |a: f32, b: f32| (a + (b - a) * t) as u8;
    let alpha = lerp(255.0, 70.0);
    (
        egui::Color32::from_rgba_unmultiplied(
            lerp(255.0, 235.0),
            lerp(250.0, 140.0),
            lerp(210.0, 40.0),
            alpha,
        ),
        r,
    )
}

/// The first `want` indices of `elevations` at distinct angles (0.1\u{b0} tolerance), lowest
/// first. SAILS/MRLE repeat the lowest cut mid-volume, so a naive `0..4` yields duplicates.
fn distinct_tilts(elevations: &[f32], want: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::with_capacity(want);
    for (i, &a) in elevations.iter().enumerate() {
        if out.len() == want {
            break;
        }
        if !out.iter().any(|&j| (elevations[j] - a).abs() < 0.1) {
            out.push(i);
        }
    }
    out
}

/// How many buttons the right-edge control column shows — the badge lane stacks below them.
const CONTROL_BUTTONS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode { Radar, Analyst }

impl ViewMode {
    fn for_layout(analyst_open: bool, panes: usize) -> Self {
        if analyst_open || panes > 1 { Self::Analyst } else { Self::Radar }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum PanelSection { #[default] Radar, Overlays, Alerts, Tools }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct ModeSession {
    workspace: crate::workspace::Workspace,
    panes: Vec<PaneSession>,
    inspector: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SceneState {
    filters: OverlayFilters,
    products: crate::workspace::SceneProducts,
    lock_source_frame: bool,
    link_satellite_times: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RecoverySnapshot {
    version: u8,
    session: ModeSession,
    analyst: bool,
    playing: Vec<bool>,
    speed: Vec<f32>,
    loop_enabled: Vec<bool>,
    #[serde(default)]
    scene: Option<Box<SceneState>>,
}

#[derive(serde::Serialize)]
enum UndoEntry {
    Layout {
        snapshot: RecoverySnapshot,
        active_workspace: Option<String>,
        case: Option<Box<CaseUndo>>,
    },
    Marker { marker: crate::settings::Marker, index: usize },
}

#[derive(serde::Serialize)]
struct CaseUndo {
    strokes: Vec<Stroke2d>,
    draw_undo: Vec<Vec<Stroke2d>>,
    draw_redo: Vec<Vec<Stroke2d>>,
    added_bookmarks: Vec<crate::settings::Bookmark>,
    radar_session: Option<ModeSession>,
    analyst_session: Option<ModeSession>,
    return_workspace: Option<ModeSession>,
    archives: Vec<Option<CaseArchive>>,
}

#[derive(serde::Serialize)]
struct CaseArchive {
    key: (String, chrono::NaiveDate),
    frames: Vec<String>,
    playhead: usize,
    replay: Option<(usize, usize)>,
    shared_source: Option<String>,
    #[cfg(target_arch = "wasm32")]
    #[serde(skip)]
    offline_replay: Option<Arc<crate::webcache::Pack>>,
}

impl CaseArchive {
    fn capture(view: &MapView) -> Option<Self> {
        let timeline = &view.timeline;
        let key = timeline.frames_key.as_ref()?;
        if timeline.following || timeline.seek_target.is_some() || timeline.frames.is_empty()
            || view.site.as_deref() != Some(key.0.as_str()) || timeline.date != key.1
        {
            return None;
        }
        Some(Self {
            key: key.clone(),
            frames: timeline.frames.iter().map(|frame| frame.name().to_owned()).collect(),
            playhead: timeline.playhead,
            replay: timeline.replay,
            shared_source: timeline.shared_source.as_ref().map(|source| source.name().to_owned()),
            #[cfg(target_arch = "wasm32")]
            offline_replay: timeline.offline_replay.clone(),
        })
    }

    fn restore(self, timeline: &mut crate::timeline::Timeline) {
        timeline.frames_key = Some(self.key);
        timeline.frames = self.frames.into_iter().map(Identifier::new).collect();
        timeline.playhead = self.playhead;
        timeline.replay = self.replay;
        if timeline.replay.is_some() {
            timeline.replay_time_range = None;
        }
        timeline.seek_target = None;
        timeline.shared_source = self.shared_source.map(Identifier::new);
        #[cfg(target_arch = "wasm32")]
        { timeline.offline_replay = self.offline_replay; }
    }
}

impl RecoverySnapshot {
    fn start_live(&mut self, saved_basemap: &str) {
        self.session.workspace.upgrade_default_basemap(saved_basemap);
        let today = Utc::now().date_naive();
        for (view, pane) in self.session.workspace.panes.iter_mut().zip(&mut self.session.panes) {
            view.satellite.time = None;
            view.satellite.follow_radar = true;
            pane.date = today;
            pane.following = true;
            pane.time = None;
            pane.cut = None;
            pane.cut_volume_ms = None;
            pane.cut_playback = false;
            pane.cut_index = 0;
            pane.forecast_hour = None;
            pane.replay_times = None;
        }
        self.playing.fill(false);
    }

    fn valid(&self) -> bool {
        self.version == 1
            && !self.session.workspace.panes.is_empty()
            && self.session.workspace.panes.len() <= crate::workspace::MAX_PANES
            && self.session.panes.len() == self.session.workspace.panes.len()
            && self.playing.len() == self.session.panes.len()
            && self.speed.len() == self.session.panes.len()
            && self.loop_enabled.len() == self.session.panes.len()
            && self.scene.as_ref().is_none_or(|scene| {
                let f = &scene.filters;
                scene.products.validate().is_ok()
                    && scene.products.storm_motion.len() == self.session.panes.len()
                    && scene.products.storm_motion.iter().all(|(direction, speed)|
                        direction.is_finite() && (0.0..=360.0).contains(direction)
                            && speed.is_finite() && (0.0..=300.0).contains(speed))
                    && f.outlook_day <= 8 && f.fire_weather_day <= 8 && f.wssi_day <= 4
                    && f.winter_snow_day <= 3 && f.winter_ice_day <= 3 && f.ero_day <= 5
                    && f.cpc_opacity_pct <= 100 && f.ero_opacity_pct <= 100
                    && f.ero_border_px.is_finite() && (0.1..=10.0).contains(&f.ero_border_px)
                    && f.nowcast_lead_min <= 120
            })
            && self.session.workspace.panes.iter().all(|pane| pane.lon.is_finite() && pane.lat.is_finite() && pane.zoom.is_finite())
            && self.speed.iter().all(|speed| speed.is_finite() && *speed > 0.0 && *speed <= 60.0)
    }
}

type MarkerGeocodeResult = Result<Vec<(String, String, f64, f64)>, String>;
type GeocodeReply = (u64, Result<(String, f64, f64), String>);
type IpGeoReply = ((f64, f64), (f64, f64), f64, Option<String>);
type NdfdProbeReply = Result<(Option<f64>, &'static str, &'static str, chrono::DateTime<Utc>, f64, f64), String>;

/// A place lookup may take seconds. Apply its answer only to the pane and map state that
/// requested it; a later pane switch, pan, zoom or site change is a newer navigation intent.
struct GeocodeNavigation {
    request_id: u64,
    view_index: usize,
    camera: crate::render::mercator::Camera,
    site: Option<String>,
}

impl GeocodeNavigation {
    fn still_current(&self, active: usize, view: &crate::view::MapView) -> bool {
        self.view_index == active
            && self.camera.center == view.camera.center
            && self.camera.zoom == view.camera.zoom
            && self.camera.globe == view.camera.globe
            && self.camera.pitch_deg == view.camera.pitch_deg
            && self.camera.bearing_deg == view.camera.bearing_deg
            && self.site == view.site
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct PaneSession {
    #[serde(default)]
    storm_motion: Option<(f32, f32)>,
    #[serde(default)]
    dealias_override: Option<bool>,
    thresholds: [Option<f32>; Moment::ALL.len()],
    threshold_enabled: [bool; Moment::ALL.len()],
    date: chrono::NaiveDate,
    following: bool,
    time: Option<chrono::DateTime<chrono::Utc>>,
    show_radar: bool,
    follow_low_cut: bool,
    cut: Option<(i64, Moment, usize)>,
    #[serde(default)]
    forecast_hour: Option<u8>,
    #[serde(default)]
    cut_volume_ms: Option<i64>,
    #[serde(default)]
    cut_playback: bool,
    #[serde(default)]
    cut_index: usize,
    #[serde(default)]
    replay_times: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

impl PaneSession {
    /// Start a processing comparison at one archive volume, never two independently moving heads.
    fn velocity_comparison(view: &MapView) -> Option<Self> {
        let volume = view.volume.as_ref().filter(|_| view.retained_station.is_none())?;
        let mut session = Self::capture(view);
        session.following = false;
        session.date = volume.time.date_naive();
        session.time = Some(volume.time);
        session.forecast_hour = None;
        session.replay_times = None;
        session.follow_low_cut = false;
        session.cut_playback = false;
        session.cut_index = 0;
        session.cut_volume_ms = Some(volume.time.timestamp_millis());
        session.cut = view.cut_selection.filter(|(ended, moment, tilt)| {
            *moment == Moment::Velocity && view.moment == Moment::Velocity
                && view.custom_product.is_none() && *tilt == view.tilt
                && volume.cuts.iter().any(|cut| cut.ended_at_ms == *ended
                    && level2::cut_has_moment(&volume.scan, *cut, Moment::Velocity)
                    && volume.elevations.get(*tilt).is_some_and(|angle| (*angle - cut.elevation_deg).abs() < 0.15))
        });
        Some(session)
    }

    fn capture(view: &MapView) -> Self {
        Self {
            storm_motion: Some((view.storm_dir_deg, view.storm_speed_kt)),
            dealias_override: view.dealias_override,
            thresholds: view.thresholds,
            threshold_enabled: view.threshold_enabled,
            date: view.timeline.date,
            following: view.timeline.following,
            time: view.timeline.selected_time(),
            show_radar: view.show_radar,
            follow_low_cut: view.follow_low_cut,
            cut: view.cut_selection.or_else(|| view.recovery_cut.as_ref().map(|pending| pending.selection)),
            forecast_hour: view.timeline.forecast_hour(),
            cut_volume_ms: view.volume.as_ref().map(|volume| volume.time.timestamp_millis())
                .or_else(|| view.recovery_cut.as_ref().map(|pending| pending.volume_ms)),
            cut_playback: view.timeline.cut_playback,
            cut_index: view.timeline.cut_index,
            replay_times: view.timeline.replay.and_then(|(from, to)| {
                view.timeline.frames.get(from)?.date_time().zip(view.timeline.frames.get(to)?.date_time())
            }).or(view.timeline.replay_time_range),
        }
    }

    fn restore(self, view: &mut MapView) {
        if let Some((direction, speed)) = self.storm_motion.filter(|(direction, speed)|
            direction.is_finite() && (0.0..=360.0).contains(direction)
                && speed.is_finite() && (0.0..=300.0).contains(speed)) {
            view.storm_dir_deg = direction;
            view.storm_speed_kt = speed;
        }
        view.dealias_override = self.dealias_override;
        view.thresholds = self.thresholds;
        view.threshold_enabled = self.threshold_enabled;
        view.timeline.date = self.date;
        view.timeline.following = self.following;
        view.timeline.seek_target = if self.following { None } else { self.time };
        view.timeline.seek_forecast_hour = self.forecast_hour;
        view.timeline.cut_playback = self.cut_playback;
        view.timeline.cut_index = self.cut_index;
        view.timeline.cut_count = 0;
        view.timeline.replay = None;
        view.timeline.replay_time_range = self.replay_times;
        view.timeline.frames_key = None;
        view.timeline.frames.clear();
        view.timeline.listing = false;
        view.timeline.playing = false;
        view.show_radar = self.show_radar;
        view.follow_low_cut = self.follow_low_cut;
        view.cut_selection = None;
        view.recovery_cut = self.cut.zip(self.cut_volume_ms.or_else(|| self.time.map(|time| time.timestamp_millis())))
            .map(|(selection, volume_ms)| crate::view::RecoveryCut { site: view.site.clone(), volume_ms, selection });
    }
}

const LIGHTWEIGHT_VIEWER: bool = cfg!(feature = "lightweight-viewer");

#[derive(Clone, Copy, PartialEq)]
struct AppliedTheme {
    colorway: crate::workspace_style::Colorway,
    menu: crate::settings::Theme,
    system_dark: bool,
    density: crate::ui::m3::Density,
    accent: Option<[u8; 3]>,
}

pub struct HookEchoApp {
    compass: field::Compass,
    lean_warnings: lean_warnings::LeanWarnings,
    /// The native runtime, kept alive for as long as the app is. Work is spawned through
    /// `spawner`, which is the same thing natively and the browser's event loop on the web.
    #[cfg(not(target_arch = "wasm32"))]
    _rt: Runtime,
    spawner: crate::rt::Spawner,
    tiles: TileManager,
    ndfd_legends: ui::ndfd_legend::NdfdLegends,
    vtiles: crate::vector_tiles::VectorTileManager,
    pane_vtiles: Vec<crate::vector_tiles::VectorTileManager>,
    /// One shared label-occupancy pass for the whole frame — see [`crate::labelplace`].
    labels: crate::labelplace::Placer,
    settings: Settings,
    saved: Settings,
    views: Vec<MapView>,
    active: usize,
    /// Exact map rectangles from the last central-panel paint, used to label every pane in
    /// exported comparison images without guessing around the analyst docks.
    pane_bounds: Vec<egui::Rect>,
    msg_rx: Receiver<DataMsg>,
    msg_tx: Sender<DataMsg>,
    /// Geocode results for the marker window's address search: `(label, lat, lon)` or an error.
    /// About window + the once-per-session release check.
    about_open: bool,
    update_state: ui::about_window::UpdateState,
    /// Update chip dismissed this session (see `chrome::chips::update_chip`).
    update_chip_hidden: bool,
    update_tx: Sender<ui::about_window::UpdateState>,
    update_rx: Receiver<ui::about_window::UpdateState>,
    geocode_tx: Sender<GeocodeReply>,
    geocode_rx: Receiver<GeocodeReply>,
    marker_geocode_tx: Sender<MarkerGeocodeResult>,
    marker_geocode_rx: Receiver<MarkerGeocodeResult>,
    /// Edge geo-IP and the camera/site at request time. Apply only while the user still has
    /// that initial view; never fed on native, where the saved view is the answer.
    #[cfg(target_arch = "wasm32")]
    ipgeo_tx: Sender<IpGeoReply>,
    ipgeo_rx: Receiver<IpGeoReply>,
    /// In-progress offline chase-pack tile download (basemap pre-cache for the current view).
    chasepack: Option<ChasePack>,
    /// Per-pane "what's uploaded" key, so each pane re-bins/re-uploads only on a real change.
    pane_shown: std::collections::HashMap<usize, ShownKey>,
    /// Palette generation currently baked into each pane's LUT (see [`ShownKey`]).
    pane_lut: std::collections::HashMap<usize, u64>,
    pane_upload_tokens: std::collections::HashMap<usize, u64>,
    linked_playback_wait: Option<(String, Instant)>,
    radar_provider: crate::settings::RadarFeed,
    /// Lazily measured shared scan payloads; weak identities do not retain volumes.
    radar_memory: crate::radar_memory::Inventory,
    radar_memory_highwater: usize,
    radar_cache_evictions: u64,
    /// Compiled recipe per pane; full definition comparison covers all dependencies.
    pane_custom_recipe: std::collections::HashMap<usize, std::sync::Arc<wxdata::product_dsl::Product>>,
    /// Weak scan identity avoids retaining decoded volumes or reusing an allocation address.
    pane_custom_input: std::collections::HashMap<usize, crate::custom_cache::Input<Scan>>,
    /// Last evaluated custom sweep per pane, retained for cursor sampling.
    pane_custom_sweep: std::collections::HashMap<usize, BinnedSweep>,
    /// Last palette and accessibility settings applied to the interface.
    theme_applied: Option<AppliedTheme>,
    /// When the settings tree was last diffed against the saved copy.
    settings_checked: Option<Instant>,
    /// Frame counter, only used to invalidate within-frame memos.
    frame_nr: u64,
    palette_cache: Option<(u64, std::sync::Arc<[PaletteEntry]>)>,
    /// Visible city/town labels, keyed by tile world copies and the label-set generation.
    #[allow(clippy::type_complexity)]
    vlabel_cache: Vec<Option<(
        (Vec<crate::render::VisibleTile>, u64),
        std::sync::Arc<crate::labelplace::BasemapLabels>,
    )>>,
    /// Last result of each per-volume detector, keyed by what it depends on (see `volume_key`).
    #[allow(clippy::type_complexity)]
    nowcast_cache: Option<(
        ((usize, String, usize), usize, u8, Option<(u32, u32)>, u64),
        Vec<(f64, f64, egui::Color32)>,
    )>,
    tds_cache: Option<((usize, String, usize), Vec<wxdata::tds::TdsHit>)>,
    /// Same shape as `tds_cache`, for the hail-spike detector.
    tbss_cache: Option<(TunedKey, Vec<wxdata::dualpol::TbssHit>)>,
    /// ZDR columns, plus the bright band read off the same volume's CC — both cost a full pass
    /// over every tilt, so they share one cache and are computed together.
    zdr_cache: Option<ZdrCache>,
    couplet_cache: Option<((usize, String, usize), Vec<wxdata::rotation::CoupletHit>)>,
    /// Cells found per decoded volume, so a track built over a dozen frames flood-fills each
    /// sweep once rather than once a frame.
    celltrack_cache: LruCache<String, Vec<wxdata::celltrack::Blob>>,
    /// The tracks themselves, with the frame list they were built from.
    #[allow(clippy::type_complexity)]
    tracks_cache: Option<((usize, String, usize), Vec<String>, Vec<wxdata::celltrack::Track>)>,
    show_local_tracks: bool,
    site_dialog: Option<ui::site_dialog::SiteDialog>,
    firstrun: ui::firstrun::FirstRun,
    /// The optional spotlight tour, and where the chrome drew the things it points at this frame.
    tour: ui::tour::Tour,
    setup: Option<lean_chrome::setup::Setup>,
    layout_draft: Option<lean_chrome::layout::Draft>,
    instrument_plan: Option<lean_chrome::layout::Plan>,
    quick_start_offer: bool,
    tour_anchors: ui::tour::TourAnchors,
    settings_window: ui::settings_window::SettingsWindow,
    /// Active color tables (one per moment); reloaded when the palette settings change.
    palettes: Palettes,
    /// Live chunk stream for the active view: (view index, site, the generation it was spawned
    /// at). Cancellation is a counter bump rather than a task abort, because the browser has no
    /// abort — `spawn_local` hands back nothing to hold. The stream reads the counter before
    /// every chunk fetch and ends itself when it no longer recognizes its own generation.
    live_stream: Option<(usize, String, u64)>,
    /// Bumped to cancel whatever stream is running. Shared with the spawned task.
    live_gen: Arc<std::sync::atomic::AtomicU64>,
    last_stream_attempt: Option<Instant>,
    /// Decoded-volume LRU keyed by AWS object name, so scrubbing back and forth on the
    /// timeline doesn't re-download. ~10 volumes; each ~a few MB.
    scan_loads: Arc<wxdata::shared_read::Pool<Scan>>,
    scan_cache: LruCache<String, Arc<Scan>>,
    /// Loop frames being fetched ahead of the playhead, with when they were kicked off.
    ///
    /// Shared with the fetch tasks so each one gives its slot back when it ends, however it ends.
    /// The book used to be main-thread-only and expire on a timer, which meant a download slower
    /// than the timer lost its entry while still running — and the next tick started it again,
    /// and the one after that, without bound. The age-out survives as a backstop for a task that
    /// is genuinely gone.
    prefetching: Arc<Mutex<PrefetchBook>>,
    voice: lean_chrome::voice::Controller,
    map_keys: pane_input::MapKeys,
    /// Browser only: the opening loop has not started yet. Cleared the moment it does, or when a
    /// deep link says the visitor asked for one specific moment rather than "show me now".
    autoplay_pending: bool,
    /// When this process started drawing — used to bound how long boot work may be deferred.
    boot_at: Instant,
    // --- Overlays (severe-weather layers; geographic, shared across views) ---
    http: reqwest::Client,
    overlay_rx: Receiver<OverlayDelivery>,
    overlay_tx: Sender<OverlayDelivery>,
    /// Rejects a background reply once a newer request in its lane has started.
    overlay_requests: std::sync::Mutex<RequestBook>,
    filters: OverlayFilters,
    alert_features: Vec<GeoFeature>,
    alert_coverage: AlertCoverage,
    alert_retry_at: Option<Instant>,
    /// Archived storm-based warnings keyed by UTC scan time (whole seconds).
    arch_warns: LruCache<i64, Vec<GeoFeature>>,
    arch_warning_windows: LruCache<i64, wxdata::archive_warnings::WarningWindow>,
    arch_warning_requests: ArchiveWarningRequests,
    warning_timeline: warning_timeline::WarningTimeline,
    archive_warning_generation: u64,
    /// Archived local storm reports (feature CC) keyed by 30-min UTC bucket (ts/1800); shown while
    /// the active pane is scrubbed off-live (each bucket = the 6 h of reports ending there).
    arch_lsr: LruCache<i64, Vec<wxdata::spc::StormReport>>,
    arch_lsr_inflight: Option<i64>,
    arch_lsr_retry: Option<(i64, Instant)>,
    /// The layer actually painted for each SPC forecast day.
    outlook_layers: [Option<(wxdata::spc::OutlookKind, Arc<wxdata::spc::OutlookLayer>)>; 8],
    outlook_context: Option<outlook::Context>,
    fire_weather_features: Vec<GeoFeature>,
    cpc_features: Vec<GeoFeature>,
    md_features: Vec<GeoFeature>,
    /// Watch boxes in effect, one feature per county row the service returns.
    watch_features: Vec<GeoFeature>,
    /// Winter Storm Severity Index polygons for the selected day.
    wssi_features: Vec<GeoFeature>,
    winter_snow_features: Vec<GeoFeature>,
    winter_ice_features: Vec<GeoFeature>,
    /// Excessive Rainfall Outlook polygons for the selected day.
    ero_features: Vec<GeoFeature>,
    ero_loaded: Option<(u8, Option<String>)>,
    ero_issues: Vec<wxdata::ero::ArchiveIssue>,
    /// Crowd precipitation-type reports (mPING), and their fetch clock.
    show_mping: bool,
    mping_reports: Vec<wxdata::mping::Report>,
    mping_last_fetch: Option<Instant>,
    /// Hurricane-hunter flight-track observations: toggle, obs, fetch clock.
    show_recon: bool,
    recon: Vec<wxdata::recon::HdobOb>,
    recon_last_fetch: Option<Instant>,
    /// Tropical wind-field threshold (34/50/64 kt), or `None` for no wind field, and whether
    /// to draw the potential storm-surge flooding polygons.
    tropical_wind_kt: Option<u8>,
    tropical_surge: bool,
    /// Pilot reports: toggle, current reports, fetch clock (rides the METAR view bbox).
    show_pireps: bool,
    pireps: Vec<wxdata::aviation::Pirep>,
    pirep_last_fetch: Option<Instant>,
    /// ProbSevere storm-probability polygons + badges (toggle + refresh clock).
    show_probsevere: bool,
    probsevere: Vec<GeoFeature>,
    probsevere_last_fetch: Option<Instant>,
    /// The filtered features shared across panes. Time-dependent warnings are merged per pane.
    overlays: Vec<GeoFeature>,
    overlay_gen: u64,
    alert_overlay_index: usize,
    pane_overlays: [Option<Arc<PaneOverlay>>; crate::workspace::MAX_PANES],
    pane_warning_meshes: [Option<(WarningMeshKey, Arc<OverlayUpload>)>; crate::workspace::MAX_PANES],
    pane_overlay_revision: u64,
    field_atlas: [crate::field_atlas::Cache; crate::workspace::MAX_PANES],
    built_gen: u64,
    built_zoom_bucket: i32,
    built_placefile_bucket: [usize; 2],
    built_theme: crate::settings::Theme,
    built_alert_style: (crate::settings::AlertStyle, Option<i64>),
    pending_overlay: Option<OverlayUpload>,
    overlay_ready: bool,
    overlay_last_fetch: Option<Instant>,
    detail: Option<Detail>,
    next_detail_photo: u64,
    /// Open "Storm {id} Attributes" window (a clicked storm cell).
    cell_popup: Option<Cell>,
    /// Stable identity of the marker being edited in the map popup.
    marker_popup: Option<String>,
    /// Which global model the global layers read, and how far into its run.
    global_model: wxdata::global::GlobalModel,
    global_fcst_hour: u16,
    analysis_source: wxdata::rtma::Source,
    /// The (model, hour) each global layer was last fetched for, so a change refetches at once.
    global_layer_key:
        std::collections::HashMap<crate::render::FieldLayer, (wxdata::global::GlobalModel, u16)>,
    gefs_distribution: Option<wxdata::global::GefsPointPlume>,
    gefs_postage: Option<wxdata::global::GefsPostageStamps>,
    /// What the difference layer differences, and the two valid times its last fetch compared —
    /// the pair rarely shares a cycle, and a difference between two instants has to say so.
    diff_field: crate::fielddiff::DiffField,
    diff_valid: Option<(String, String)>,
    /// When `goto.txt` was last looked for — see the poll in `update`.
    goto_poll: Option<Instant>,
    /// The `#goto=` fragment last applied, web only — so a kiosk tab that never navigates away
    /// (a Home Assistant browser card, a wallpanel display) picks up a new link the same way a
    /// fresh tab does. See the poll in `update` and `apply_goto_hash`'s doc comment.
    #[cfg(target_arch = "wasm32")]
    last_goto_hash: Option<String>,
    /// The last difference grid, kept on the CPU after upload so the cursor can read a number off
    /// it. A diverging color says "the models disagree here"; only a value says by how much.
    diff_grid: Option<wxdata::mrms::MrmsField>,
    /// The field the difference layer was last fetched for, so a change refetches at once.
    diff_key: Option<(crate::fielddiff::DiffField, u16)>,
    /// Where the open sounding was taken, so a forecast-hour change can refetch the same point.
    sounding_at: Option<(f64, f64)>,
    /// Vertices clicked so far with the watch-zone tool, `[lon, lat]`. Empty when not drawing.
    zone_pts: Vec<[f64; 2]>,
    /// A finished ring waiting for the user to name it.
    zone_naming: Option<(Vec<[f64; 2]>, String)>,
    /// Which of `settings.alert_polygons` the tapped-zone popup is editing.
    zone_popup: Option<usize>,
    /// A spotter dot tapped this frame, opened after the radar pane's borrows end.
    pending_spotter: Option<wxdata::spotters::Spotter>,
    /// The one open live-video window, if any (a marker's or a chase partner's stream).
    // ponytail: one at a time; a Vec of players when someone wants a wall of streams.
    video_player: Option<ui::video_window::VideoPlayer>,
    camera_replay: crate::camera_replay::State,
    cells_window: ui::cells_window::CellsWindow,
    help_hub: ui::help_hub::HelpHub,
    rules_window: ui::rules_window::RulesWindow,
    /// The one slide-over surface every browsable tool page renders into.
    drawer: ui::drawer::Drawer,
    /// Anchors for the cards that answer a click on the map.
    popovers: ui::popover::Popovers,
    /// Warning verification lab and its in-flight query.
    verify_window: ui::verify_window::VerifyWindow,
    verify_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::verify::Verification, String>>>,
    /// Which moment the cross-section slices (session state, not persisted).
    xsection_moment: Moment,
    /// Storm-follow camera: the `(site, last-snapshot cell, since)` the active pane is tracking.
    /// Each new volume recenters on this cell; a manual pan or site change cancels it.
    follow_cell: Option<(String, Cell, Instant)>,
    /// Transient "follow ended" note `(text, shown-at)`; renders in the follow badge slot ~5 s.
    follow_notice: Option<(String, Instant)>,
    /// Open "Active Warnings" window (clicked warning/watch polygons).
    warning_popup: Option<ui::warning_window::AlertMargin>,
    warning_context: warning_context::WarningContext,
    storm_inspector: storm_inspector::StormInspector,
    environment_tools: environment_tools::EnvironmentalTools,
    visible_alerts: Option<VisibleAlerts>,
    /// Bounded, session-local history and unresolved radar errors across panes.
    radar_issues: chrome::RadarIssueLog,
    /// Search text in the mobile navigation drawer's registry list.
    /// Forecast hour each HRRR-backed field layer was last fetched for, so scrubbing the tail
    /// refetches instead of showing a stale hour until the cadence expires.
    hrrr_layer_hour: std::collections::HashMap<crate::render::FieldLayer, u8>,
    /// Level 3 clickable storm cells for `cells_site` (the active site when last fetched).
    storm_cells: Vec<Cell>,
    cell_warnings: CellWarningCache,
    cells_site: Option<String>,
    /// Per-cell-id trend history (VIL/top/dBZ across volumes); cleared when the site changes.
    cell_trends: std::collections::HashMap<String, Vec<ui::cell_window::CellSample>>,
    /// Last `ui_scale` pushed to egui, to tell slider changes apart from keyboard zoom.
    ui_scale_applied: f32,
    /// Android: whether the focused text editor has requested the soft keyboard.
    ime_shown: bool,
    /// Android: clipboard text read via JNI, queued for injection as an egui Paste event.
    pending_paste: Option<String>,
    /// Android: the text field that was focused when Paste was tapped. Tapping the button steals
    /// focus, so we re-focus this the frame the Paste event is delivered (else it lands nowhere).
    paste_target: Option<egui::Id>,
    /// Loaded placefile overlays (reconciled from `settings.placefiles` by URL).
    placefiles: Vec<LoadedPlacefile>,
    #[cfg(target_arch = "wasm32")]
    replay_placefiles: Option<ReplayPlacefiles>,
    placefile_gates: Option<PlacefileGates>,
    placefile_label_cache: Option<([usize; 2], std::sync::Arc<[PlaceLabel]>)>,
    placefile_window: ui::placefile_window::PlacefileWindow,
    /// Last map viewport size (px), used to estimate the view range for placefile thresholds.
    last_viewport: (f32, f32),
    /// Active left-click map tool.
    tool: MapTool,
    /// Measure-tool clicked endpoints in `[lon, lat]` (max 2).
    measure: Vec<[f64; 2]>,
    manual_storm_track: ManualStormTrack,
    /// Opposite corners and cached native-value statistics for the selected registered field.
    region_points: Vec<[f64; 2]>,
    region_analysis: Option<RegionAnalysis>,
    region_pending_field: Option<(usize, crate::render::FieldLayer, String)>,
    radar_scatter: Option<wxdata::level2::MomentPairs>,
    radar_time_series: Option<RadarTimeSeries>,
    detector_history: std::collections::VecDeque<crate::detector_history::Snapshot>,
    detector_history_key: Option<(usize, String, usize)>,
    /// Freehand annotation strokes, in lon/lat so they stick to the ground through pan and zoom.
    /// Session-only by design: this is for pointing at a storm on a stream, not a saved document.
    strokes: Vec<Stroke2d>,
    draw_eraser: bool,
    draw_erase_last: Option<(f32, f32)>,
    draw_undo: Vec<Vec<Stroke2d>>,
    draw_redo: Vec<Vec<Stroke2d>>,
    draw_gesture_active: bool,
    /// Clicked start/waypoints/destination and provider-returned road alternatives.
    route_waypoints: Vec<[f64; 2]>,
    routes: Vec<wxdata::route::Route>,
    route_rx: Option<std::sync::mpsc::Receiver<Result<Vec<wxdata::route::Route>, String>>>,
    /// The colour the next stroke gets.
    draw_color: egui::Color32,
    /// Screen-space width of the next annotation stroke.
    draw_width: f32,
    marker_window: ui::marker_window::MarkerWindow,
    event_window: ui::event_window::EventWindow,
    chase_replay: ui::chase_replay::ChaseReplay,
    palette_editor: ui::palette_editor::PaletteEditor,
    digest_window: ui::digest_window::DigestWindow,
    digest_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    sounding_abort: Option<futures_util::future::AbortHandle>,
    sounding_window: ui::sounding_window::SoundingWindow,
    sounding_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::sounding::Sounding, String>>>,
    objective_sounding_rx: Option<std::sync::mpsc::Receiver<Option<(wxdata::sounding::Sounding, crate::fielddiff::ObjectiveSurfacePoint)>>>,
    objective_sounding: Option<(wxdata::sounding::Sounding, crate::fielddiff::ObjectiveSurfacePoint)>,
    objective_sounding_abort: Option<futures_util::future::AbortHandle>,
    /// The observed RAOB fetched alongside the HRRR profile, for the same click.
    raob_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::sounding::Sounding, String>>>,
    /// Last spoken storm-position update: when, and the distance in whole miles it reported.
    spoke_pos: Option<(Instant, i32)>,
    /// Detections seen recently, for compound rules to ask "and was there also…". Trimmed to the
    /// compound window every pass, so it stays a handful of entries.
    recent_hits: Vec<(
        crate::settings::RuleTrigger,
        crate::rules::Detection,
        Instant,
    )>,
    /// Chase mode: follow a position, auto-switching the active pane to the nearest radar.
    chase_mode: bool,
    chase_pos: Option<(f64, f64)>,
    /// Breadcrumb track of this session's fixes (see `settings.chase_log`).
    chase_track: crate::chaselog::Track,
    /// The site last warmed ahead of a chase handoff, and when — so a fix every two seconds does
    /// not queue a download every two seconds.
    warmed_site: Option<(String, Instant)>,
    /// Tornado climatology: the loaded SPC track database (lazy), a pending async load, the last
    /// query result + its center, a window-open flag, and a query queued while the CSV loads.
    climo_tracks: Option<std::sync::Arc<Vec<wxdata::torclimo::TornadoTrack>>>,
    climo_rx:
        Option<std::sync::mpsc::Receiver<Result<Vec<wxdata::torclimo::TornadoTrack>, String>>>,
    climo_hits: Vec<wxdata::torclimo::TornadoTrack>,
    climo_center: Option<(f64, f64)>,
    climo_open: bool,
    climo_loading: bool,
    climo_error: Option<String>,
    climo_pending_query: Option<(f64, f64)>,
    /// Warning history for the same clicked point (IEM VTEC by-point), fetched alongside the
    /// tornado tracks. `Some(rx)` while the request is in flight.
    climo_warn: Option<wxdata::archive_warnings::PointSummary>,
    climo_warn_rx:
        Option<std::sync::mpsc::Receiver<Result<wxdata::archive_warnings::PointSummary, String>>>,
    chase_applied: Option<(f64, f64)>,
    /// Live position stream from gpsd, when the user has connected it.
    gps_rx: Option<crate::gps::Stream>,
    /// Google Drive settings sync: the saved tokens, the last-agreed state, an in-flight
    /// sign-in's code pair, the line shown in the Sync tab, worker replies, and the poll clock.
    sync_tokens: Option<crate::cloud::Tokens>,
    sync_state: crate::cloud::SyncState,
    sync_login: Option<crate::cloud::Pending>,
    sync_status: String,
    sync_session: crate::cloud::SyncSession,
    sync_checked: Option<wxdata::clock::Instant>,
    /// Position sharing (LAN broadcast + optional relay), started on first use.
    share: Option<crate::share::Share>,
    /// Everyone else's last known position, keyed by their device id.
    peers: std::collections::HashMap<String, crate::share::Peer>,
    /// When we last put our own fix on the wire (both transports share the cadence).
    share_sent: Option<wxdata::clock::Instant>,
    /// Independently fetched frame catalogs for each pane.
    goes: Vec<crate::satellite_time::Catalog>,
    /// The previous flash-extent grid, kept only so the lightning jump has something to subtract.
    glm_fed_prev: Option<wxdata::mrms::MrmsField>,
    /// When the app last checked which home-screen widgets need updates.
    #[cfg(target_os = "android")]
    widget_shot_at: Option<Instant>,
    #[cfg(target_os = "android")]
    widget_writer: Arc<tokio::sync::Semaphore>,
    /// A warning that wants a radar picture pushed after it (see `settings.ntfy_snapshot`).
    snapshot_push: Option<String>,
    /// Per-location cooldown for the rotation-near-a-watched-place alert.
    rotation_alerted: std::collections::HashMap<String, Instant>,
    /// Site and volume start time of the last new-scan chime (see `scan_chime`).
    last_chime: Option<(String, chrono::DateTime<Utc>)>,
    /// Pushes held back by quiet hours, replayed as one summary when the window ends.
    ///
    /// A `Mutex` because `notify_alert` takes `&self` (ten call sites); a lock beats threading
    /// `&mut` through all of them.
    /// Held across a restart through `Settings::quiet_pending`, written on exit: a quiet window
    /// that spans a relaunch still owes its catch-up.
    quiet_queue: std::sync::Mutex<Vec<(String, String)>>,
    /// Outbreak rollup state. A `Mutex` for the same reason `quiet_queue` is one: `notify_alert`
    /// takes `&self`.
    rollup: std::sync::Mutex<crate::alert_rollup::Rollup>,
    /// Whether the last frame was inside quiet hours, so the end of the window is an edge.
    was_quiet: bool,
    /// Where a requested screenshot should go once the image event arrives.
    screenshot_pending: Option<ShotDest>,
    /// A capture waiting on the share-card footer to be on screen: the destination, and how many
    /// more frames to draw the footer before asking for the image (see `share_card_footer`).
    share_card: Option<(ShotDest, u8)>,
    /// The web renderer fulfills screenshot commands one frame later; retain the footer until
    /// the Screenshot event arrives rather than removing it in the command frame.
    share_card_capture_frames: u8,
    studio_aspect: u8,
    loop_export: Option<LoopExport>,
    loop_encoding: Option<LoopEncoding>,
    import_pending: Option<Receiver<Result<crate::imports::Prepared, String>>>,
    loop_encode_tx: Sender<Result<String, String>>,
    loop_encode_rx: Receiver<Result<String, String>>,
    /// When true, all panes share the active pane's camera.
    link_cameras: bool,
    /// When true, all panes follow the active pane's valid time.
    link_times: bool,
    /// When times are linked, prefer the identical radar source object where another pane has it.
    lock_source_frame: bool,
    /// Geographic cursor shared by linked panes, so the same point can be compared at a glance.
    linked_probe: Option<[f64; 2]>,
    // Temporary Analysis UI state. Neither action changes the shared four-pane layout.
    analysis_focus: bool,
    analysis_pin: Option<[f64; 2]>,
    analysis_pick: bool,
    velocity_pins: velocity_pins::VelocityPins,
    radar_comparison: radar_compare::RadarComparison,
    storm_history: storm_history::StormHistory,
    radar_inspection: radar_inspection::RadarInspection,
    /// The always-on-top mini-loop window is open (desktop only; see `mini_loop_viewport`).
    mini_loop: bool,
    /// The mini loop's own camera while it is open; `None` until it borrows the pane's.
    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
    mini_cam: Option<crate::render::mercator::Camera>,
    /// The report left by a previous run that panicked, shown once until dismissed.
    crash_report: Option<String>,
    /// National gridded field layers (MRMS mosaic, rotation, MESH, AzShear, lightning), each with
    /// its own toggle + pending GPU upload + refresh throttle. Keyed by [`crate::render::FieldLayer`].
    fields: std::collections::HashMap<crate::render::FieldLayer, FieldState>,
    mrms_loops: Vec<MrmsLoop>,
    pane_fields: std::collections::HashMap<(usize, crate::render::FieldLayer), FieldState>,
    /// Selected rotation-track accumulation window (minutes): 30, 60, or 120.
    rotation_minutes: u16,
    reflectivity_trail: wxdata::trail::ExtremaTrail,
    reflectivity_trail_result: Option<wxdata::trail::TrailResult>,
    reflectivity_trail_minutes: u16,
    reflectivity_trail_threshold: f32,
    /// Selected hail-swath accumulation window (minutes); see [`wxdata::mrms::hail_swath`].
    hail_minutes: u16,
    /// Minimum estimated MESH hail size to display, in whole inches; zero shows the full swath.
    hail_threshold_inches: u8,
    /// Environment suite (HRRR CAPE/SRH): CAPE uses the mixed-layer (90-0 mb) parcel when true,
    /// else surface-based; SRH depth in km (1 = 0-1 km, 3 = 0-3 km). Changing either clears the
    /// layer's last_fetch so the next frame refetches.
    env_cape_ml: bool,
    env_srh_km: u8,
    /// Where the environment fields and contours come from: the HRRR forecast, or the RAP f00
    /// analysis (13 km, observation-assimilated — "mesoanalysis"). Changing it refetches both.
    env_model: wxdata::hrrr::Model,
    /// What the locally derived products (VIL/VILD/echo tops) were last computed from:
    /// `(volume name, echo-top threshold, enabled-layer mask, melting level)`. Any of them moving
    /// recomputes.
    derived_key: Option<DerivedKey>,
    /// Per-station thermodynamics shared by hail grids and ZDR columns.
    freezing: FreezingLevelCache,
    /// Accumulation window (hours) for the observed snowfall analysis, and the one last fetched.
    snow_hours: u16,
    snow_fetched: Option<u16>,
    /// Surface obs (METAR station plots, feature U): toggle, current obs, fetch clock + bbox.
    show_metar: bool,
    metars: Vec<wxdata::metar::SurfaceOb>,
    /// Raw TAF text by ICAO, for the station tooltips (empty where a station files none).
    tafs: std::collections::HashMap<String, String>,
    metar_last_fetch: Option<Instant>,
    /// The `(lat0, lon0, lat1, lon1)` bbox the current `metars` were fetched for.
    metar_bounds: Option<(f64, f64, f64, f64)>,
    /// River flood gauges (NWPS): toggle, current gauges, fetch clock + bbox (mirrors METAR).
    show_gauges: bool,
    gauges: Vec<wxdata::river::Gauge>,
    gauge_last_fetch: Option<Instant>,
    gauge_bounds: Option<(f64, f64, f64, f64)>,
    /// HRRR model contours: selected field, current polylines, valid time, fetch clock, and the
    /// kind the current lines were fetched for (drives refetch-on-change).
    contour_kind: ContourKind,
    contours: Vec<wxdata::contour::ContourLine>,
    contour_valid: Option<DateTime<Utc>>,
    contour_last_fetch: Option<Instant>,
    contour_fetched_kind: Option<(ContourKind, wxdata::hrrr::Model, wxdata::rtma::Source, crate::settings::TempUnit)>,
    /// NHC tropical suite (feature V): toggle, fetched data, refresh clock. On by default like
    /// the other severe layers — an active hurricane is not something to have to go and enable.
    show_tropical: bool,
    tropical: Option<wxdata::tropical::TropicalData>,
    tropical_last_fetch: Option<Instant>,
    /// County power outages (ODIN): on by default like the tropical suite — it draws nothing
    /// until a county is significantly dark, so a quiet day costs one fetch and no pixels.
    show_outages: bool,
    outage_features: Vec<overlay::GeoFeature>,
    outages_last_fetch: Option<Instant>,
    /// CAPPI slice window (feature AA): toggle, selected altitude (km), rendered texture, and the
    /// key `(volume name, altitude bits)` the texture was built for (re-slice on change).
    show_cappi: bool,
    cappi_alt_km: f32,
    cappi_tex: Option<egui::TextureHandle>,
    cappi_key: Option<(String, u32)>,
    /// HRRR "future radar": selected forecast hour, last-fetched hour, run/valid times, clock.
    hrrr_fcst_hour: u8,
    refs_fcst_hour: u8,
    refs_dbz_threshold: u8,
    refs_key: Option<(u8, u8)>,
    hrrr_fetched_hour: Option<u8>,
    national_loop: national_loop::ForecastLoop,
    national_timeline: national_timeline::Timeline,
    hrrr_run: Option<DateTime<Utc>>,
    hrrr_valid: Option<DateTime<Utc>>,
    hrrr_last_fetch: Option<Instant>,
    /// True while the HRRR layer is being driven by a forecast-tail scrub (vs. the manual toggle).
    hrrr_by_timeline: bool,
    /// Tray-menu command channel (Linux StatusNotifier); `None` if no tray host is available.
    tray_rx: std::sync::mpsc::Receiver<crate::tray::TrayCmd>,
    /// Last state pushed to the tray, so an unchanged frame sends nothing.
    tray_state: crate::tray::TrayState,
    /// True once a StatusNotifier host has taken the tray item; registration is async, so this
    /// can flip after the first frames.
    tray_present: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Set by the tray "Quit" item so the close-to-tray handler lets the window actually close.
    really_quit: bool,
    /// Local storm-report markers (live IEM LSR feed, trailing 6 h) + toggle + refresh clock.
    show_storm_reports: bool,
    storm_reports: Vec<wxdata::spc::StormReport>,
    reports_last_fetch: Option<Instant>,
    /// Aviation SIGMET/AIRMET overlay (feature GG): toggle, features, refresh clock.
    show_aviation: bool,
    aviation_features: Vec<GeoFeature>,
    aviation_last_fetch: Option<Instant>,
    /// FAA Temporary Flight Restrictions: toggle, shapes by NOTAM id, refresh clock, and how
    /// many shapes are still unfetched (the first load comes in batches).
    /// MRMS surface precipitation classes for the reflectivity tint, kept whether or not the
    /// precipitation-type layer itself is shown. Behind an `Arc` so a pane can take a cheap
    /// handle to it while the volume it is drawing is mutably borrowed.
    precip_flag_grid: Option<std::sync::Arc<PrecipGrid>>,
    /// Bumped whenever `precip_flag_grid` is replaced, so a pane knows its upload is stale.
    precip_flag_gen: u32,
    show_tfr: bool,
    tfr_features: std::collections::HashMap<String, GeoFeature>,
    tfr_last_fetch: Option<Instant>,
    tfr_pending: usize,
    /// Area Forecast Discussion window (feature DD): open flag, fetched text, in-flight receiver.
    afd_open: bool,
    afd: Option<wxdata::afd::Afd>,
    afd_error: Option<String>,
    afd_busy: bool,
    afd_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::afd::Afd, String>>>,
    cpc_discussion: ui::cpc_discussion_window::CpcDiscussionWindow,
    cpc_discussion_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::cpc::Discussion, String>>>,
    fire_weather_discussion: ui::fire_weather_discussion_window::FireWeatherDiscussionWindow,
    fire_weather_discussion_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::fire_weather::Discussion, String>>>,
    ero_discussion: ui::ero_discussion_window::EroDiscussionWindow,
    ero_discussion_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::ero::Discussion, String>>>,
    /// NHC public advisory / forecast discussion reader.
    tropical_window: ui::tropical_window::TropicalWindow,
    tropical_text_rx: Option<std::sync::mpsc::Receiver<Result<wxdata::tropical::Advisory, String>>>,
    /// Range rings + azimuth spokes around the active site (feature HH).
    show_range_rings: bool,
    show_scan_boundary: bool,
    /// Optional live-scan azimuth age ring in the analyst workbench.
    show_scan_progress: bool,
    /// Draw all NEXRAD radar sites on the map; clicking one switches the pane to that radar.
    show_radar_sites: bool,
    /// Beam-vs-terrain blockage shading: the resident raster, what it was built for, and the
    /// world rect it covers. Built off-thread (it fetches DEM tiles), so it arrives on a channel.
    show_blockage: bool,
    blockage_tex: Option<(BlockageKey, egui::TextureHandle, [f64; 4])>,
    /// Key of the build in flight, and when it started — one at a time, and never more often than
    /// every 600 ms, so a continuous pan doesn't queue a raster per frame.
    blockage_pending: Option<(BlockageKey, Instant)>,
    blockage_rx: Receiver<(BlockageKey, [f64; 4], egui::ColorImage)>,
    blockage_tx: Sender<(BlockageKey, [f64; 4], egui::ColorImage)>,
    /// Layers panel (floating, searchable layer picker): open flag + its search text.
    /// Viewport minus the docked bars, refreshed each frame — floating `Area`s constrain to this
    /// instead of `content_rect`, which egui measures before panels take their bite.
    chrome_rect: egui::Rect,
    layers_query: String,
    /// Ctrl+K command palette: open flag, query, and the highlighted row.
    /// Set by Ctrl+K so the drawer grabs the search field on the frame it opens.
    /// Is the floating left panel showing? Runtime state, not a setting: the map is the app,
    /// and a panel you left open yesterday shouldn't cover it today.
    panel_open: bool,
    /// Optional analyst layout; the plain map remains the startup default.
    analyst_open: bool,
    analyst_inspector_open: bool,
    radar_session: Option<ModeSession>,
    analyst_session: Option<ModeSession>,
    workspace_return_session: Option<ModeSession>,
    recovery_json: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    persistence: crate::persistence::Writer,
    #[cfg(not(target_arch = "wasm32"))]
    queued_settings: Option<Arc<Settings>>,
    #[cfg(target_arch = "wasm32")]
    browser_gis_pending: Option<std::sync::mpsc::Receiver<Result<crate::webcache::GisWrites, String>>>,
    #[cfg(target_arch = "wasm32")]
    browser_settings_retry: Option<Instant>,
    #[cfg(not(target_arch = "wasm32"))]
    queued_recovery: Option<Arc<String>>,
    #[cfg(not(target_arch = "wasm32"))]
    persistence_focused: bool,
    undo_history: std::collections::VecDeque<(UndoEntry, usize)>,
    undo_suspended: bool,
    interaction_history: std::collections::VecDeque<serde_json::Value>,
    active_workspace: Option<String>,
    panel_section: PanelSection,
    /// Is the background picker slid out beside the control column?
    basemap_open: bool,
    sidebar_focus_search: bool,
    /// The `?` keyboard cheat sheet is up.
    show_cheatsheet: bool,
    /// The Hotkeys settings tab is waiting for the next keypress to bind; the global hotkey table
    /// stands down while it is.
    capture_key: bool,
    /// Top search pill: the place query and a transient "flew to …" status.
    place_query: String,
    place_status: Option<(String, Instant)>,
    /// After a search flies somewhere, the offer to keep it: `(name, lat, lon, when)`. Searching is
    /// how you look around, so dropping a pin every time would litter the map — this asks first.
    save_offer: Option<(String, f64, f64, Instant)>,
    /// The newest pending place-navigation lookup. Older replies must never move the map.
    geocode_nav: Option<GeocodeNavigation>,
    geocode_request_next: u64,
    /// Layer manager window (per-placefile enable/order/opacity).
    layer_window_open: bool,
    /// Placefile icon-sheet textures by URL. `None` = fetch in flight or failed (negative-cached
    /// so a broken sheet isn't retried every frame), same idiom as `marker_icon_tex`.
    pf_icon_tex: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pf_icon_rx: Receiver<(ImageTarget, egui::ColorImage)>,
    pf_icon_tx: Sender<(ImageTarget, egui::ColorImage)>,
    /// Select the saved workspace once eframe has supplied the real viewport.
    initial_layout_pending: bool,
    phone_active: bool,
    /// Android: hide all floating chrome to view the whole radar (toggled by the eye button).
    mobile_chrome_hidden: bool,
    /// Touch: when and where the last tap landed, so a drag that starts right on top of it is
    /// read as the second half of a double-tap-drag zoom rather than a pan.
    last_tap: Option<(f64, egui::Pos2)>,
    /// Preserve the first click's station if loading recenters the map before the second click.
    last_site_tap: Option<(usize, &'static str)>,
    /// Wait for the double-click window before opening chrome over a station marker.
    station_inspector_due: Option<f64>,
    /// Touch: the anchor of a double-tap-drag zoom in progress (`None` = a drag pans).
    tap_zoom: Option<egui::Pos2>,
    box_zoom: Option<box_zoom::Drag>,
    /// Rects covered by floating chrome this frame. Raw wheel/pinch input must not
    /// reach the map beneath these surfaces, including gaps between menu widgets.
    mobile_occlusion: Vec<egui::Rect>,
    /// When the last two-finger gesture ended. Lifting one finger of a pinch leaves the other
    /// one down, which egui immediately reads as a click and a fresh drag — an interrogate popup
    /// and a jump for what was only the end of a zoom. A short cooldown eats both.
    last_gesture_end: Option<wxdata::clock::Instant>,
    /// Spotter Network positions + toggle + refresh clock (filtered to active site at draw).
    show_spotters: bool,
    /// FAA WeatherCams: the toggle, the sites in view, and the bbox//time they were fetched for.
    show_webcams: bool,
    /// Public fixed-camera stream list for the current map view.
    show_stream_dashboard: bool,
    show_chaser_dashboard: bool,
    stream_inside_warnings: bool,
    webcams: Vec<wxdata::webcams::CamSite>,
    webcam_bounds: Option<(f64, f64, f64, f64)>,
    webcam_last_fetch: Option<Instant>,
    webcam_detail_last_fetch: Option<Instant>,
    /// WFIGS wildfires: perimeters (tessellated with the other overlay polygons), incident points,
    /// and the bbox/clock they were fetched for.
    show_fires: bool,
    fire_perims: Vec<GeoFeature>,
    fire_incidents: Vec<wxdata::wfigs::FireIncident>,
    fire_bounds: Option<(f64, f64, f64, f64)>,
    fire_refresh: [FireRefresh; 2],
    /// AirNow AQI dots: toggle, the obs in view, and the bbox/clock they were fetched for. Needs
    /// a user key; without one the layer never fetches.
    show_aqi: bool,
    aqi: Vec<wxdata::airnow::AqiOb>,
    aqi_bounds: Option<(f64, f64, f64, f64)>,
    aqi_last_fetch: Option<Instant>,
    /// Live station cards: the toggle, the layer state, and the poll clocks behind it.
    show_stations: bool,
    stations: crate::stationlayer::Layer,
    station_last_poll: Option<Instant>,
    station_last_center: Option<(f64, f64)>,
    station_last_regional: Option<bool>,
    ppef_last_fetch: Option<Instant>,
    dotcam_bounds: Option<(f64, f64, f64, f64)>,
    dotcam_last_fetch: Option<Instant>,
    dotcam_detail_last_fetch: Option<Instant>,
    /// NOAA Weather Radio: the running player (dropping it stops playback) and the relay picked
    /// in the drawer.
    #[cfg(not(target_arch = "wasm32"))]
    nwr: Option<crate::nwr::Player>,
    nwr_pick: String,
    /// NWS damage surveys: the toggle, the last result, and the `(bbox, day)` it was fetched for
    /// (surveys never change, so the key alone decides when to refetch).
    show_dat: bool,
    dat_points: Vec<wxdata::dat::DamagePoint>,
    dat_tracks: Vec<wxdata::dat::DamageTrack>,
    dat_request: DamageSurveyRequest,
    /// Multi-radar mosaic: which sites the last composite used, the oldest scan in it, the view it
    /// was built for — panning off the composite refetches instead of leaving a stale picture.
    mosaic_sites: Vec<String>,
    mosaic_oldest: Option<chrono::DateTime<chrono::Utc>>,
    mosaic_provenance: Option<wxdata::mosaic::Provenance>,
    mosaic_bounds: Option<(f64, f64, f64, f64)>,
    spotters: Vec<wxdata::spotters::Spotter>,
    chaser_video_checks: std::collections::HashMap<String, ChaserVideoCheck>,
    spotters_last_fetch: Option<Instant>,
    radar_site_status: Option<wxdata::radar_status::Report>,
    radar_site_status_last_fetch: Option<Instant>,
    /// Sensor dashboard: open flag, latest fetch (Ok/Err), the site it's for, and a refresh clock.
    show_sensors: bool,
    sensor_data: Option<Result<wxdata::obs::StationObs, String>>,
    sensor_history: ui::sensor_window::PointHistory,
    sensor_site: Option<String>,
    sensor_last_fetch: Option<Instant>,
    sensor_hrrr_station: Option<String>,
    sensor_hrrr_last_fetch: Option<Instant>,
    sensor_rtma_station: Option<String>,
    sensor_rtma_last_fetch: Option<Instant>,
    sensor_gfs_station: Option<String>,
    sensor_gfs_last_fetch: Option<Instant>,
    /// VAD hodograph: open flag, latest profile, its site, and a refresh clock.
    show_hodo: bool,
    hodo_data: Vec<wxdata::level3::VwpLevel>,
    /// Profiles collected this session, oldest→newest. The radar only ever publishes the newest
    /// one, so a time-height view has to be accumulated live.
    hodo_history:
        std::collections::VecDeque<(chrono::DateTime<Utc>, Vec<wxdata::level3::VwpLevel>)>,
    hodo_tab: ui::hodograph_window::Tab,
    /// Tap-for-forecast: window state, the tapped point, the in-flight fetch, and a short cache
    /// keyed by rounded lat/lon.
    forecast_open: bool,
    forecast_history: ui::sensor_window::PointHistory,
    forecast_history_fetch: Option<Instant>,
    forecast_at: Option<(f64, f64)>,
    forecast_label: Option<String>,
    forecast_marker: Option<String>,
    forecast_state: ui::forecast_window::State,
    #[allow(clippy::type_complexity)]
    forecast_rx: Option<(
        (i32, i32),
        std::sync::mpsc::Receiver<Result<wxdata::forecast::PointForecast, String>>,
    )>,
    /// NOAA raster-point value for an interrogated NDFD map pixel. Replacing the receiver on a
    /// second tap drops any older reply, so a slow first request cannot overwrite the new point.
    ndfd_probe_rx: Option<std::sync::mpsc::Receiver<NdfdProbeReply>>,
    forecast_cache:
        std::collections::HashMap<(i32, i32), (Instant, wxdata::forecast::PointForecast)>,
    /// Current conditions for the same tapped point, fetched beside the forecast and cached the
    /// same way. Separate from the Obs overlay, which is radar-site-scoped and only live when that
    /// overlay is on.
    #[allow(clippy::type_complexity)]
    forecast_obs_rx: Option<(
        (i32, i32),
        std::sync::mpsc::Receiver<wxdata::obs::StationObs>,
    )>,
    forecast_obs_cache:
        std::collections::HashMap<(i32, i32), (Instant, wxdata::obs::StationObs)>,
    /// Rain-arrival alerting: per-point persistence/cooldown state, plus the current ETAs for the
    /// on-map chip.
    rain_detector: crate::rain_arrival::Detector,
    /// Fast path for unchanged decoded data. Alert confirmation uses the cut's acquisition time.
    rain_key: Option<(usize, std::sync::Weak<Scan>)>,
    /// When the flash-extent grid was last built. Its own clock, because a rule can want the
    /// grid while the layer that used to own the cadence is off.
    glm_fed_last: Option<Instant>,
    /// Same per-volume guard for the user's scan rules: evaluated once per volume, not per frame.
    rules_key: Option<(usize, String, usize)>,
    /// When each rule last fired, keyed `"{rule id}:{place}"` — a rule watching two places gets
    /// to speak about both.
    rules_fired: std::collections::HashMap<String, Instant>,
    rain_eta: Vec<(String, f32)>,
    /// Minute-by-minute rain over the forecast point, and the (volume, point, motion) key it was
    /// computed for — the walk samples the whole sweep, so it runs once per volume, not per frame.
    minute_profile: Option<Vec<Option<f32>>>,
    minute_key: Option<String>,
    /// WPC surface analysis overlay: fronts + pressure centers, refreshed a few times an hour.
    show_fronts: bool,
    fronts: Option<wxdata::fronts::SurfaceAnalysis>,
    fronts_last_fetch: Option<Instant>,
    show_jet_stream: bool,
    jet_stream: Option<Box<jet_stream::JetStream>>,
    jet_last_fetch: Option<Instant>,
    /// GOES satellite lightning: the rolling flash window and its poll clock. The feed lives
    /// behind a mutex because the poll runs on the tokio runtime while the painter reads it.
    show_glm: bool,
    glm: std::sync::Arc<std::sync::Mutex<wxdata::glm::GlmFeed>>,
    glm_last_poll: Option<Instant>,
    glm_polling: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Ground strikes as they arrive over MQTT, oldest first. Nothing fills this unless the user
    /// points `strikes_topic` at a broker that carries them — the app never talks to a strike
    /// network itself.
    show_strikes: bool,
    strikes: std::collections::VecDeque<(f64, f64, chrono::DateTime<chrono::Utc>)>,
    /// Animated wind particles. The grids are shared; the particle sets are per pane, because each
    /// pane has its own camera. Nothing here persists to settings — neither do fronts or GLM.
    show_wind: bool,
    wind: Option<crate::wind_draw::WindField>,
    wind_level: wxdata::hrrr::WindLevel,
    wind_particles: std::collections::HashMap<usize, crate::wind_draw::Particles>,
    /// Whether the particles are advected on the GPU. `HOOKECHO_CPU_WIND=1` forces the CPU mesh,
    /// which is also what runs if the GPU layer ever fails to build.
    wind_on_gpu: bool,
    /// The wind field the GPU copy was uploaded from, so a frame that has not changed is not
    /// re-warped and re-uploaded.
    wind_uploaded: Option<(chrono::DateTime<chrono::Utc>, u8, wxdata::hrrr::WindLevel)>,
    /// What the current grids are of, so a level or forecast-hour change refetches at once.
    wind_fetched: Option<(wxdata::hrrr::WindLevel, u8)>,
    wind_last_fetch: Option<Instant>,
    /// When the in-flight fetch started, or `None` if none is. One at a time: 10 m u+v is 4.5 MB
    /// an hour, and a fast scrub across the forecast tail would otherwise queue ~82 MB of GRIB
    /// behind itself. A timestamp rather than a flag because `spawn_overlay` drops fetch errors
    /// into the log — a plain flag would never be cleared on failure and would wedge the layer.
    wind_inflight: Option<Instant>,
    /// Previous frame's instant, and the clamped timestep derived from it. Computed once per
    /// frame so every pane advects by the same amount.
    wind_last_frame: Option<Instant>,
    wind_dt: f32,
    hodo_site: Option<String>,
    hodo_last_fetch: Option<Instant>,
    /// Streamer/OBS mode: hide all chrome (drawer/pills/docks), leaving only the map.
    obs_mode: bool,
    #[cfg(target_arch = "wasm32")]
    program_scene_applied: bool,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    broadcast: broadcast::Broadcast,
    blend_job: Option<([f64; 2], forecast_briefing::Job<wxdata::blend::Blend>)>,
    forecast_tools: forecast_tools::Tools,
    weather_layers: weather_layers::WeatherLayers,
    map_tools: map_tools::Tools,
    monitor: Option<lean_chrome::monitor::Monitor>,
    forecast_briefing: forecast_briefing::BriefingUi,
    forecast_lab: forecast_lab::Lab,
    /// `?embed` in the browser build: chromeless map inside someone else's iframe (StormDesk).
    /// Hides chrome like OBS mode, and idles at one frame a minute until the visitor touches it —
    /// an embedded radar repainting at 10 fps costs the host page a whole core.
    embed: bool,
    /// Set by the first interaction with an embedded map: from then on it repaints normally.
    embed_live: bool,
    /// When the user last did anything — the input the idle heartbeat listens for. Also what
    /// "a gesture is in progress" is read from.
    last_input: Instant,
    /// A drag, touch, scroll or pinch is active this frame. Read at the top of `ui`, because the overlay
    /// tessellation asks it before any pane has drawn.
    gesture_live: bool,
    map_input_active: bool,
    map_upload_budget: crate::map_work::UploadBudget,
    /// Perf readout state: whether `HOOKECHO_PERF=1` asked for the window, the frame count and
    /// mark the frames-per-minute number is derived from, and the last idle interval requested.
    #[cfg(not(target_arch = "wasm32"))]
    perf: PerfReadout,
    renderer_info: String,
    #[cfg(target_os = "android")]
    map_builder: Option<std::thread::JoinHandle<RenderResources>>,
    /// Last pane state posted to the parent frame, so only real changes cross the boundary.
    #[cfg(target_arch = "wasm32")]
    last_posted: Option<crate::workspace::PaneSnap>,
    /// Auto-tour: cycle the camera through active-warning centroids while in OBS mode.
    obs_tour: bool,
    obs_tour_last: Option<Instant>,
    obs_tour_idx: usize,
    /// Highest observed impact tier per VTEC event; ordinary continuations stay silent.
    known_warning_tiers: std::collections::HashMap<String, u8>,
    local_warnings: local_alerts::LocalWarnings,
    warning_pulse: warning_pulse::WarningPulse,
    warning_tones: warning_tones::WarningTones,
    /// False until the first alert fetch seeds `known_warning_tiers` (avoids alerting on startup).
    warnings_seeded: bool,
    spoken_alerts: crate::spoken_alerts::SpokenAlerts,
    spoken_check: Option<Instant>,
    /// Per-location cooldown clock for the lightning-proximity alarm (re-alert after it goes quiet).
    lightning_alerted: std::collections::HashMap<String, Instant>,
    /// Recently alerted debris locations, so partial live scans cannot re-alert the same storm.
    tds_alerted: Vec<(f64, f64, Instant)>,
    /// True while a rotation couplet is currently detected (rising-edge alarm latch).
    rot_active: bool,
    /// Active new-warning banners (event, area, first-seen time); expire after a while.
    warning_banners: Vec<(String, String, Instant)>,
    /// Transient results of things the user just did (export saved, encode failed). The third
    /// lane, distinct from the warning banners (weather) and the error chip (radar feed).
    toasts: Vec<Toast>,
    /// Last settings-write failure already shown. Keeping the dirty snapshot means the next
    /// one-second save tick retries; remembering the text prevents a toast every second.
    settings_save_error: Option<String>,
    adaptive: crate::adaptive::AdaptiveQuality,
    /// Auxiliary feeds already reported to the user; see [`HookEchoApp::drain_feed_errors`].
    feed_errors_told: std::collections::HashMap<String, Instant>,
    /// Right-dock active-alerts panel toggle.
    show_alert_panel: bool,
    /// Cross-section tool: clicked endpoints `[lon,lat]` (max 2), the built section + its texture.
    xsection_pts: Vec<[f64; 2]>,
    xsection: Option<wxdata::xsection::CrossSection>,
    xsection_tex: Option<egui::TextureHandle>,
    xsection_beams: bool,
    /// Lazily-loaded textures for uploaded marker icons, keyed by filename. `None` = load failed
    /// (negative-cached so a missing/corrupt file isn't retried every frame).
    marker_icon_tex: ui::marker_window::IconTextures,
    /// 3D raymarch view: open flag, orbit camera (az/el degrees + distance), and a pending
    /// volume upload (taken by the first paint after a rebuild).
    show_3d: bool,
    vol3d: ui::volume3d_window::Volume3dState,
    /// A completed request is reusable while the active station, scan and moment still match.
    vol3d_finished: Option<(Volume3dKey, bool)>,
    vol3d_job: Option<Volume3dJob>,
    /// The built volume's dBZ span, which the window's threshold slider works in.
    vol3d_range: (f32, f32),
    vol3d_pending: Option<crate::render3d::Volume3dUpload>,
    /// GPU 2D texture-size cap (device limit), used to clamp field-grid decimation on mobile GPUs.
    max_texture_dim: u32,
    /// Whether this device can hold the 3D texture the raymarch window needs. See its assignment
    /// in `new` — it is a property of the adapter that turned up, not of the platform.
    volume3d_supported: bool,
}

/// Bounded observations around the analysis probe even when the map shows the whole country.
/// 1.5° latitude reaches past the objective blend's 150 km cutoff at U.S. latitudes.
fn analysis_station_bbox(lon: f64, lat: f64) -> (f64, f64, f64, f64) {
    let dlat = 1.5;
    let dlon = dlat / lat.to_radians().cos().abs().max(0.25);
    (lat - dlat, lon - dlon, lat + dlat, lon + dlon)
}

impl HookEchoApp {
    /// Volume poll cadence, doubled on a metered link. A phone on mobile data pulls a multi-MB
    /// volume every interval; halving that rate costs at most a couple of minutes of latency on
    /// the live head, which the chunk stream covers anyway when it is running.
    fn poll_interval_secs(&self) -> u64 {
        self.settings.effective_poll_interval_secs(crate::platform::is_metered())
    }

    /// Largest edge a national field grid may keep. Bounded by what the GPU will accept, and
    /// then hard-capped: at 8192 a single f32 grid is ~268 MB of RAM before it is ever indexed,
    /// which neither a phone nor a browser tab should be asked to hold — and the Adreno 750
    /// reports 16384, so the device limit alone never bit. 4096 is still finer than either
    /// screen can show.
    fn field_texture_cap(&self) -> usize {
        let ceiling = if cfg!(target_os = "android") || cfg!(target_arch = "wasm32") {
            // The browser is in the phone's bracket here, not the desktop's: an 8192 f32 grid is
            // ~268 MB staged before it is ever indexed, and a wasm heap only grows.
            4096
        } else {
            8192
        };
        (self.max_texture_dim as usize).min(ceiling)
    }

    /// Which moments the active pane's volume carries. All true when nothing is loaded, so an
    /// empty pane still offers the full product list.
    fn available_moments(&self) -> [bool; Moment::ALL.len()] {
        if self.worldwide_view() { return [false; Moment::ALL.len()]; }
        // The pane's remembered union, not this instant's volume: a half-arrived live volume
        // carries fewer moments than the radar sends, and the rows must not blink.
        self.views[self.active].moments()
    }

    /// Lon/lat bounds `(min_lon, min_lat, max_lon, max_lat)` of the active pane's viewport.
    fn view_bounds(&self) -> (f64, f64, f64, f64) {
        self.pane_view_bounds(self.active, self.last_viewport)
    }

    fn pane_view_bounds(&self, pane: usize, vp: (f32, f32)) -> (f64, f64, f64, f64) {
        use crate::render::mercator::world_to_lonlat;
        let cam = &self.views[pane].camera;
        let ((wx0, wy0), (wx1, wy1)) = cam.visible_bounds(vp);
        let (lon0, lat0) = world_to_lonlat(wx0, wy0);
        let (lon1, lat1) = world_to_lonlat(wx1, wy1);
        (
            lon0.min(lon1),
            lat0.min(lat1),
            lon0.max(lon1),
            lat0.max(lat1),
        )
    }

    /// Whether distances should read in kilometres: they should everywhere the US networks do not
    /// reach, which the active pane's radar tells us for free. No setting, because a setting here
    /// is one more thing to get wrong — someone watching Hamburg wants kilometres, and someone
    /// watching Oklahoma wants miles, and the pane already knows which one they are looking at.
    ///
    /// A pane with no site loaded reads as the US, which is what every path assumed before there
    /// was more than one network.
    fn metric(&self) -> bool {
        self.metric_in(self.active)
    }

    /// The same question for a specific pane, which is what a per-pane drawing (the measure tool)
    /// wants: split panes can show Oklahoma beside Bavaria.
    fn metric_in(&self, idx: usize) -> bool {
        if self.views[idx].site.is_none() && self.views[idx].basemap.weather_product_kind().is_some() { return true; }
        !matches!(
            self.views[idx]
                .site
                .as_deref()
                .map_or(wxdata::sites::Network::Nexrad, wxdata::sites::network),
            wxdata::sites::Network::Nexrad | wxdata::sites::Network::Tdwr
        )
    }

    /// Lon/lat box `±radius_km` around the active pane's radar site (its coverage area), or `None`
    /// when no site is selected. Used to scope new-warning banners to the viewed radar.
    fn active_site_bounds(&self, radius_km: f64) -> Option<(f64, f64, f64, f64)> {
        let site = self.views[self.active].site.as_deref()?;
        let s = wxdata::sites::site_by_id(site)?;
        let (lat, lon) = (s.latitude as f64, s.longitude as f64);
        let dlat = radius_km / 111.0;
        let dlon = radius_km / (111.0 * lat.to_radians().cos().abs().max(0.01));
        Some((lon - dlon, lat - dlat, lon + dlon, lat + dlat))
    }

    fn alerts_in_view(&mut self) -> &VisibleAlerts {
        let directory_open = matches!(self.warning_popup, Some(ui::warning_window::AlertMargin::Directory { .. }));
        let key = AlertListKey {
            frame: self.archive_warning_frame(),
            bounds: self.view_bounds(),
            overlays: self.overlay_gen,
            archive: self.archive_warning_generation,
            directory_markers: directory_open.then(|| local_alerts::marker_key(&self.settings.markers)),
        };
        if self.visible_alerts.as_ref().is_none_or(|cached| cached.key != key) {
            let (entries, map_count, escalation) = if directory_open {
                let (rows, map_count, escalation) = ui::alert_panel::directory_feed(
                    self.active_alert_features(), key.bounds, &self.settings.markers,
                );
                let entries = rows.into_iter().map(|(row, place)| {
                    let place = place.map(|index| &self.settings.markers[index]);
                    let cue = (key.frame == DisplayedOverlayFrame::Live)
                        .then(|| self.local_warnings.cue(row.info)).flatten();
                    ui::warning_window::AlertListEntry::new(row, place, cue)
                }).collect();
                (entries, map_count, escalation)
            } else {
                let rows = ui::alert_panel::rows_in_view(self.active_alert_features(), key.bounds);
                (Vec::new(), rows.len(), rows.first().map_or(0, |row| row.esc))
            };
            self.visible_alerts = Some(VisibleAlerts { key, entries, map_count, escalation });
        }
        self.visible_alerts.as_ref().expect("visible alerts populated")
    }

    fn alert_badge(&mut self) -> (usize, u8) {
        let alerts = self.alerts_in_view();
        (alerts.map_count, alerts.escalation)
    }

    /// Thin right-edge colorbar: the active pane's moment scale, docked so it never covers the map.
    /// Docked timeline scrubber (desktop): transport + scrub + live badge in a full-width bar
    /// under the map. The date picker, loop and speed are one right-click away on the
    /// LIVE/ARCHIVE badge — the transport is the 95% case and gets the pixels.
    /// [`Settings::tz_for`] for the active pane — the zone for chrome that isn't per-pane.
    pub(crate) fn active_tz(&self) -> Option<wxdata::tz::Tz> {
        self.settings
            .tz_for(self.views[self.active].site.as_deref())
    }
}

/// A zoom-bucket crossing waits for the gesture to end; new geometry does not.
fn should_retess(gesture_live: bool, geometry_changed: bool, bucket_changed: bool) -> bool {
    geometry_changed || (bucket_changed && !gesture_live)
}

fn frame_result_is_current(timeline: &crate::timeline::Timeline, name: &str) -> bool {
    timeline.current().is_some_and(|frame| frame.name() == name)
}

// A previous timestamp may stay visible during refresh; a different measurement must not.
fn same_radar_measurement(shown: &ShownKey, wanted: &ShownKey) -> bool {
    shown.1 == wanted.1 && shown.2 == wanted.2 && shown.5 == wanted.5
        && shown.6 == wanted.6 && shown.8 == wanted.8 && shown.9 == wanted.9
}

#[cfg(test)]
#[test]
fn pending_radar_never_labels_the_previous_product_as_a_new_measurement() {
    let shown: ShownKey = ("old scan".into(), Moment::Reflectivity, 0, None, false, None, false, None, None, None, false);
    let mut wanted = shown.clone();
    wanted.0 = "new scan".into();
    assert!(same_radar_measurement(&shown, &wanted), "retain coverage during a scan refresh");
    wanted.1 = Moment::Velocity;
    assert!(!same_radar_measurement(&shown, &wanted), "reflectivity cannot be presented as velocity");
    wanted = shown.clone();
    wanted.2 = 1;
    assert!(!same_radar_measurement(&shown, &wanted), "a tilt change must wait for that cut");
    wanted = shown.clone();
    wanted.9 = Some(123);
    assert!(!same_radar_measurement(&shown, &wanted), "a custom recipe changes the measurement");
}

fn should_advance_timeline(next_pending: bool, gesture_live: bool) -> bool {
    !next_pending && !gesture_live
}

fn linked_pane_presented(
    view: &MapView, shown: Option<&ShownKey>, token: u64, painted: u64, limit: Option<u32>,
) -> bool {
    if !view.show_radar || view.site.is_none() { return true; }
    view.alignment_acceptable(limit) && radar_frame_painted(view, shown, token, painted)
}

fn radar_frame_painted(view: &MapView, shown: Option<&ShownKey>, token: u64, painted: u64) -> bool {
    view.timeline.current().is_some_and(|requested| view.displays_frame(requested))
        && view.volume.as_ref().is_some_and(|volume| !volume.display_pending())
        && current_radar_measurement_painted(view, shown, token, painted)
}

fn current_radar_measurement_painted(view: &MapView, shown: Option<&ShownKey>, token: u64, painted: u64) -> bool {
    let Some(volume) = &view.volume else { return false; };
    view.show_radar && view.timeline.forecast_hour().is_none()
        && token != 0 && painted == token
        && shown.is_some_and(|shown| shown.0 == volume.name
            && shown.2 == view.tilt && shown.8 == view.selected_cut_ms()
            && (view.custom_product.is_some() && shown.9.is_some()
                || view.custom_product.is_none() && shown.9.is_none() && shown.1 == view.moment))
}

/// A missing pane may delay a loop, but must never park it permanently.
fn wait_for_linked_presentation(
    waiting: &mut Option<(String, Instant)>, key: String, ready: bool, now: Instant,
) -> bool {
    if ready { *waiting = None; return false; }
    if waiting.as_ref().is_none_or(|(previous, _)| *previous != key) {
        *waiting = Some((key, now));
    }
    waiting.as_ref().is_some_and(|(_, since)| now.duration_since(*since) < std::time::Duration::from_secs(8))
}

/// Map color for a tornado's F/EF magnitude (green→yellow→orange→red→violet; gray = unknown).
fn tornado_mag_color(mag: i8) -> egui::Color32 {
    match mag {
        0 => egui::Color32::from_rgb(120, 200, 120),
        1 => egui::Color32::from_rgb(230, 220, 80),
        2 => egui::Color32::from_rgb(240, 170, 50),
        3 => egui::Color32::from_rgb(235, 90, 60),
        4 => egui::Color32::from_rgb(220, 50, 90),
        5 => egui::Color32::from_rgb(200, 60, 220),
        _ => egui::Color32::from_rgb(150, 150, 160),
    }
}

/// Load the SPC tornado-track database, preferring an on-disk cache; on a cache miss, download the
/// CSV and write it for next time. Parsing is the same either way.
async fn load_or_fetch_climo(
    http: &reqwest::Client,
    cache: Option<std::path::PathBuf>,
) -> anyhow::Result<Vec<wxdata::torclimo::TornadoTrack>> {
    if let Some(path) = &cache {
        if let Ok(csv) = std::fs::read_to_string(path) {
            return Ok(wxdata::torclimo::parse_tracks(&csv));
        }
    }
    // Cache miss: download once, parse, and persist the raw CSV.
    let csv = http
        .get("https://www.spc.noaa.gov/wcm/data/1950-2022_actual_tornadoes.csv")
        .header("User-Agent", wxdata::alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    if let Some(path) = &cache {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, &csv);
    }
    Ok(wxdata::torclimo::parse_tracks(&csv))
}

fn rgba32(c: [u8; 4]) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

#[derive(Default)]
struct CellWarningCache {
    generation: Option<u64>,
    bounds: Vec<(usize, (f64, f64, f64, f64))>,
    positions: Vec<Option<(u64, u64, bool)>>,
    #[cfg(test)]
    distance_checks: usize,
}

impl CellWarningCache {
    fn is_warned(&mut self, generation: u64, features: &[GeoFeature], index: usize, lon: f64, lat: f64) -> bool {
        // Overlay rebuilds cover alert and cell updates; panes and animation frames share results.
        if self.generation != Some(generation) {
            self.bounds = features.iter().enumerate().filter_map(|(i, feature)| {
                (feature.kind == overlay::FeatureKind::Warning)
                    .then(|| feature.bbox().map(|bbox| (i, bbox)))
                    .flatten()
            }).collect();
            self.positions.clear();
            self.generation = Some(generation);
        }
        if let Some(Some((x, y, warned))) = self.positions.get(index) {
            if (*x, *y) == (lon.to_bits(), lat.to_bits()) { return *warned; }
        }
        // Match distance_km's local projection, including its polar scale clamp.
        let dy = 0.5 / 111.194_927;
        let dx = dy / lat.to_radians().cos().max(0.01);
        let warned = self.bounds.iter().any(|&(i, (x0, y0, x1, y1))| {
            if lat < y0 - dy || lat > y1 + dy
                || !overlay::longitude_ranges_overlap(x0 - dx, x1 + dx, lon, lon) {
                return false;
            }
            #[cfg(test)]
            { self.distance_checks += 1; }
            features[i].distance_km(lon, lat) < 0.5
        });
        if self.positions.len() <= index { self.positions.resize(index + 1, None); }
        self.positions[index] = Some((lon.to_bits(), lat.to_bits(), warned));
        warned
    }
}

fn cell_color(kind: CellKind) -> [u8; 4] {
    match kind {
        CellKind::Storm => [255, 235, 60, 255], // yellow
        CellKind::Hail => [80, 220, 120, 255],  // green
        CellKind::Meso => [141, 242, 214, 255], // Field Atlas rotation
    }
}

fn cell_glance_label(cell: &Cell) -> String {
    let indicator = if cell.tvs.as_deref().is_some_and(|v| !v.trim().is_empty()) {
        "TVS".to_string()
    } else if cell.meso.as_deref().is_some_and(|v| !v.trim().is_empty()) {
        "MESO".to_string()
    } else if let Some(hail) = cell.hail_in.filter(|v| *v > 0.0) {
        format!("{hail:.1}\" hail")
    } else if let Some(dbz) = cell.max_dbz {
        format!("{dbz:.0} dBZ")
    } else {
        String::new()
    };
    if indicator.is_empty() { cell.id.clone() } else { format!("{}  {indicator}", cell.id) }
}

fn cell_label_dbz(cell: &Cell) -> Option<f32> {
    (cell.kind == CellKind::Storm
        && cell.tvs.as_deref().is_none_or(|v| v.trim().is_empty())
        && cell.meso.as_deref().is_none_or(|v| v.trim().is_empty()))
        .then_some(cell.max_dbz?)
        .filter(|dbz| dbz.is_finite())
}

fn cell_strength_label_size(hail: Option<f32>) -> egui::Vec2 {
    if hail.is_some() { egui::vec2(98.0, 43.0) } else { egui::vec2(86.0, 31.0) }
}

fn draw_cell_strength_label(painter: &egui::Painter, p: egui::Pos2, id: &str, dbz: f32, hail: Option<f32>) {
    let size = cell_strength_label_size(hail);
    let rect = egui::Rect::from_min_size(p + egui::vec2(8.0, -8.0 - size.y), size);
    painter.rect_filled(rect, 6.0, egui::Color32::from_rgba_unmultiplied(12, 39, 56, 245));
    painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(247, 215, 120)), egui::StrokeKind::Inside);
    painter.text(rect.min + egui::vec2(7.0, 5.0), egui::Align2::LEFT_TOP, id,
        egui::FontId::monospace(10.0), egui::Color32::from_rgb(255, 219, 107));
    painter.text(rect.right_top() + egui::vec2(-7.0, 5.0), egui::Align2::RIGHT_TOP,
        format!("{dbz:.0} dBZ"), egui::FontId::proportional(12.0), egui::Color32::from_rgb(255, 225, 123));
    if let Some(hail) = hail {
        painter.text(rect.min + egui::vec2(7.0, 22.0), egui::Align2::LEFT_TOP,
            format!("{hail:.1}\" hail"), egui::FontId::proportional(10.0), egui::Color32::from_rgb(210, 225, 235));
    }
    let bar = egui::Rect::from_min_size(rect.min + egui::vec2(7.0, size.y - 7.0), egui::vec2(size.x - 14.0, 3.0));
    painter.rect_filled(bar, 2.0, egui::Color32::from_rgb(69, 96, 117));
    let filled = bar.width() * (dbz / 70.0).clamp(0.0, 1.0);
    for (start, end, color) in [
        (0.0, 0.33, egui::Color32::from_rgb(116, 219, 168)),
        (0.33, 0.66, egui::Color32::from_rgb(249, 228, 105)),
        (0.66, 1.0, egui::Color32::from_rgb(255, 194, 92)),
    ] {
        let left = bar.left() + bar.width() * start;
        let right = (bar.left() + bar.width() * end).min(bar.left() + filled);
        if right > left {
            painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, bar.top()), egui::pos2(right, bar.bottom())), 1.0, color);
        }
    }
}

fn cell_strength(cell: &Cell) -> i32 {
    if cell.tvs.as_deref().is_some_and(|v| !v.trim().is_empty()) {
        50_000
    } else if cell.meso.as_deref().is_some_and(|v| !v.trim().is_empty()) {
        40_000
    } else if let Some(hail) = cell.hail_in {
        30_000 + (hail * 100.0) as i32
    } else {
        cell.max_dbz.map_or(0, |v| (v * 100.0) as i32)
    }
}

/// The storm cell (with a non-empty SCIT id) nearest to `(lon, lat)` within `max_km`, if any.
/// Used by the storm-follow camera to reacquire a tracked cell after SCIT renumbers it.
fn nearest_cell(cells: &[Cell], lon: f64, lat: f64, max_km: f64) -> Option<&Cell> {
    cells
        .iter()
        .filter(|c| !c.id.is_empty())
        .map(|c| (c, crate::geo::great_circle([lon, lat], [c.lon, c.lat]).0))
        .filter(|(_, km)| *km <= max_km)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(c, _)| c)
}

/// The widget's storm line: the nearest tracked cell to `(lon, lat)`, in the words a glance can
/// read — "R3 12 mi SSW, moving NE 35 mph". `None` when nothing is being tracked nearby, which
/// the widget renders as no line at all rather than as "no storms" (the app may simply have been
/// looking at another part of the country).
#[cfg(any(target_os = "android", test))]
fn widget_storm_line(cells: &[Cell], lon: f64, lat: f64, metric: bool) -> Option<String> {
    let c = nearest_cell(cells, lon, lat, 300.0)?;
    let (km, bearing) = crate::geo::great_circle([c.lon, c.lat], [lon, lat]);
    // Bearing is measured from the cell to you, so the compass point is the side of you the storm
    // sits on once it is flipped back.
    let from = crate::geo::compass(((bearing + 180.0) % 360.0) as f32);
    let mut line = format!(
        "{} {} {from}",
        if c.id.is_empty() { &c.title } else { &c.id },
        crate::geo::fmt_distance(km, metric, 0)
    );
    if let (Some(dir), Some(kt)) = (c.mvt_deg, c.mvt_kt) {
        if kt >= 1.0 {
            line.push_str(&format!(
                ", moving {} {:.0} mph",
                crate::geo::compass(dir),
                kt * 1.150_779
            ));
        }
    }
    Some(line)
}

/// The longest consecutive segment of a screen-space polyline (for placing a contour label).
fn longest_segment(pts: &[egui::Pos2]) -> Option<(egui::Pos2, egui::Pos2)> {
    pts.windows(2).map(|w| (w[0], w[1])).max_by(|a, b| {
        a.0.distance(a.1)
            .partial_cmp(&b.0.distance(b.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Marker color for an SPC storm-report kind.
fn report_color(kind: wxdata::spc::ReportKind) -> [u8; 4] {
    use wxdata::spc::ReportKind as R;
    match kind {
        R::Tornado => [230, 40, 40, 255], // red
        R::Wind => [70, 130, 240, 255],   // blue
        R::Hail => [70, 210, 110, 255],   // green
        R::Flood => [0, 150, 90, 255],    // dark green
        R::Other => [180, 180, 180, 255], // gray
    }
}

/// Display-unit factor and label for a moment: velocity/spectrum-width honor the Units
/// setting (internal data stays m/s), everything else uses its native unit.
pub(crate) fn display_units(moment: Moment, settings: &Settings) -> (f32, &'static str) {
    match moment {
        Moment::Velocity | Moment::SpectrumWidth => (
            settings.velocity_unit.factor_from_ms(),
            settings.velocity_unit.label(),
        ),
        _ => (1.0, moment.units()),
    }
}

/// A coarse "N ago" string for volume age.
/// The GOES frame closest to `t`, or `None` when the nearest one is too far off to be the same
/// weather (or there are no frames yet).
///
/// GIBS geostationary layers are 10-minute imagery; half an hour of tolerance covers a gap in the
/// index or a radar volume from a slow VCP without ever pairing a scan with imagery from another
/// part of the day. `None` means "leave it on the latest", which is the pre-existing behaviour.
#[cfg(test)]
fn nearest_goes(times: &[chrono::DateTime<Utc>], t: chrono::DateTime<Utc>) -> Option<chrono::DateTime<Utc>> {
    crate::satellite_time::nearest(times, t)
}

/// Compass point for a bearing in degrees from north (used in alarm text).
fn cardinal(bearing_deg: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    POINTS[(((bearing_deg % 360.0 + 360.0) % 360.0) / 45.0).round() as usize % 8]
}

pub(crate) fn humanize(secs: i64) -> String {
    const DAY: i64 = 86_400;
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 2 * DAY {
        format!("{}h{}m", secs / 3600, (secs % 3600) / 60)
    } else if secs < 365 * DAY {
        // Scrub back to a historic event and the hours keep counting: a 2011 storm read
        // "133672h40m ago", which is technically true and completely useless.
        format!("{}d", secs / DAY)
    } else {
        format!("{:.1}y", secs as f64 / (365.25 * DAY as f64))
    }
}

/// True if the feature's bounding box overlaps `box = (min_lon, min_lat, max_lon, max_lat)`.
/// Features with no geometry (no bbox) are treated as not overlapping.
fn feature_in_box(f: &GeoFeature, bx: (f64, f64, f64, f64)) -> bool {
    let Some((x0, y0, x1, y1)) = f.bbox() else {
        return false;
    };
    let (bx0, by0, bx1, by1) = bx;
    y1 >= by0 && y0 <= by1 && overlay::longitude_ranges_overlap(x0, x1, bx0, bx1)
}

/// Keep every county/polygon part available until all notification geography has been checked.
fn warning_events(feats: &[GeoFeature]) -> Vec<(&overlay::AlertInfo, Vec<&GeoFeature>)> {
    let mut indices = std::collections::HashMap::new();
    let mut events: Vec<(&overlay::AlertInfo, Vec<&GeoFeature>)> = Vec::new();
    for feature in feats {
        if feature.kind != overlay::FeatureKind::Warning
            || feature.rings.first().is_none_or(|ring| ring.len() < 3)
        {
            continue;
        }
        let Some(alert) = feature.alert.as_ref() else { continue };
        let index = *indices.entry(alert.event_key()).or_insert_with(|| {
            events.push((alert, Vec::new()));
            events.len() - 1
        });
        let (current, parts) = &mut events[index];
        if alert.id != current.id && alerts::escalation(alert) > alerts::escalation(current) {
            *current = alert;
        }
        parts.push(feature);
    }
    events
}

/// NWS impact tags can escalate in a CON update; UPG identifies a replaced product instead.
fn record_warning_tier(
    known: &mut std::collections::HashMap<String, u8>,
    alert: &overlay::AlertInfo,
) -> bool {
    let tier = alerts::escalation(alert);
    match known.entry(alert.event_key()) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(tier);
            true
        }
        std::collections::hash_map::Entry::Occupied(mut entry) => {
            if tier > *entry.get() {
                entry.insert(tier);
                true
            } else {
                false
            }
        }
    }
}

/// Seed startup silently, but leave an unmatched event pending: a failed county lookup may
/// supply its relevant polygon on the next refresh without changing the event's impact tier.
fn take_warning_notification(
    known: &mut std::collections::HashMap<String, u8>,
    alert: &overlay::AlertInfo,
    seeded: bool,
    relevant: bool,
) -> bool {
    if !seeded {
        record_warning_tier(known, alert);
        return false;
    }
    relevant && record_warning_tier(known, alert)
}

fn nearest_warning_part<'a>(parts: &[&'a GeoFeature], lon: f64, lat: f64) -> Option<(&'a GeoFeature, f64)> {
    parts.iter().map(|part| (*part, part.distance_km(lon, lat)))
        .filter(|(_, distance)| distance.is_finite())
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
}

fn warning_zone_part<'a>(parts: &[&'a GeoFeature], ring: &[[f64; 2]]) -> Option<&'a GeoFeature> {
    parts.iter().copied().find(|part| part.rings.first()
        .is_some_and(|outer| overlay::rings_intersect(outer, ring)))
}

fn warning_centroid(feature: &GeoFeature) -> Option<[f64; 2]> {
    let ring = feature.rings.first().filter(|ring| !ring.is_empty())?;
    let ring = overlay::continuous_longitudes(ring, ring[0][0]);
    let (x, y) = ring.iter().fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
    Some([overlay::longitude_near(x / ring.len() as f64, 0.0), y / ring.len() as f64])
}

fn histogram_text(bins: &[u32; 16]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let high = bins.iter().copied().max().unwrap_or(0);
    bins.iter()
        .map(|&count| {
            if high == 0 {
                BARS[0]
            } else {
                BARS[((count as usize * (BARS.len() - 1)) / high as usize).min(BARS.len() - 1)]
            }
        })
        .collect()
}

fn draw_scatterplot(
    painter: &egui::Painter,
    top: egui::Pos2,
    pairs: &wxdata::level2::MomentPairs,
) {
    let plot = egui::Rect::from_min_size(top - egui::vec2(70.0, 0.0), egui::vec2(140.0, 80.0));
    painter.rect_filled(plot, 4.0, egui::Color32::from_black_alpha(210));
    painter.rect_stroke(
        plot,
        4.0,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
        egui::StrokeKind::Middle,
    );
    let (mut xmin, mut xmax, mut ymin, mut ymax) =
        (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for &[x, y] in &pairs.points {
        xmin = xmin.min(x);
        xmax = xmax.max(x);
        ymin = ymin.min(y);
        ymax = ymax.max(y);
    }
    let xspan = (xmax - xmin).max(f32::EPSILON);
    let yspan = (ymax - ymin).max(f32::EPSILON);
    let stride = pairs.points.len().div_ceil(1_000).max(1);
    for &[x, y] in pairs.points.iter().step_by(stride) {
        let pos = egui::pos2(
            egui::lerp(plot.left() + 5.0..=plot.right() - 5.0, (x - xmin) / xspan),
            egui::lerp(plot.bottom() - 5.0..=plot.top() + 5.0, (y - ymin) / yspan),
        );
        painter.circle_filled(pos, 1.0, egui::Color32::from_rgb(80, 220, 190));
    }
}

fn draw_time_series(painter: &egui::Painter, top_left: egui::Pos2, series: &RadarTimeSeries) {
    let plot = egui::Rect::from_min_size(top_left, egui::vec2(160.0, 80.0));
    painter.rect_filled(plot, 4.0, egui::Color32::from_black_alpha(210));
    painter.rect_stroke(
        plot,
        4.0,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
        egui::StrokeKind::Middle,
    );
    let Some(first) = series.samples.first() else { return };
    let Some(last) = series.samples.last() else { return };
    let (min, max) = series.samples.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(min, max), sample| (min.min(sample.value), max.max(sample.value)),
    );
    let seconds = (last.time - first.time).num_seconds().max(1) as f32;
    let span = (max - min).max(f32::EPSILON);
    let points = series.samples.iter().map(|sample| {
        egui::pos2(
            egui::lerp(
                plot.left() + 5.0..=plot.right() - 5.0,
                (sample.time - first.time).num_seconds() as f32 / seconds,
            ),
            egui::lerp(
                plot.bottom() - 5.0..=plot.top() + 5.0,
                (sample.value - min) / span,
            ),
        )
    });
    painter.add(egui::Shape::line(
        points.collect(),
        egui::Stroke::new(1.5, egui::Color32::from_rgb(80, 220, 190)),
    ));
    painter.text(
        plot.left_top() + egui::vec2(5.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!("{} {:.1}–{:.1} {}", series.moment.short_name(), min, max, series.moment.units()),
        egui::FontId::proportional(10.0),
        egui::Color32::from_gray(210),
    );
}

fn sampled_height_warning(
    units: &str,
    value: f32,
    coverage: crate::elevation::BeamCoverage,
    site_msl_km: f64,
) -> Option<&'static str> {
    let height_km = match units {
        "km AGL" => value as f64,
        "m MSL" => value as f64 / 1000.0 - site_msl_km,
        _ => return None,
    };
    if height_km < coverage.bottom_km_agl {
        Some("sampled feature is below this radar beam")
    } else if height_km > coverage.top_km_agl {
        Some("sampled feature extends above this radar beam")
    } else {
        None
    }
}

fn warning_is_near_home(f: &GeoFeature, lon: f64, lat: f64) -> bool {
    f.distance_km(lon, lat) <= 30.0 * crate::geo::KM_PER_MILE
}

fn new_warning_sound(
    settings: &Settings,
    urgent: bool,
    storm_warning: bool,
) -> crate::settings::AlertSound {
    if urgent {
        settings.emergency_sound.clone()
    } else if storm_warning {
        settings.storm_warn_sound.clone()
    } else {
        settings.warn_sound.clone()
    }
}

fn nearest_alternate_nexrad(site: &str) -> Option<String> {
    let here = wxdata::sites::site_by_id(site)?;
    wxdata::sites::sites()
        .iter()
        .filter(|candidate| candidate.id != site && wxdata::sites::is_nexrad(candidate.id))
        .min_by(|a, b| {
            let distance = |candidate: &&wxdata::sites::SiteEntry| {
                crate::geo::great_circle(
                    [here.longitude as f64, here.latitude as f64],
                    [candidate.longitude as f64, candidate.latitude as f64],
                ).0
            };
            distance(a).total_cmp(&distance(b))
        })
        .map(|candidate| candidate.id.to_string())
}

fn nearest_tropical_id(
    storms: &[wxdata::tropical::TropicalStorm],
    lon: f64,
    lat: f64,
) -> Option<String> {
    storms
        .iter()
        .min_by(|a, b| {
            let distance = |s: &&wxdata::tropical::TropicalStorm| {
                crate::geo::great_circle([lon, lat], [s.lon, s.lat]).0
            };
            distance(a).total_cmp(&distance(b))
        })
        .map(|s| s.id.clone())
}

impl eframe::App for HookEchoApp {
    /// Flush any settings change the one-second dirty-diff throttle hasn't picked up yet.
    fn on_exit(&mut self) {
        self.cancel_loop_export();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.persistence.flush();
            self.drain_persistence();
        }
        self.checkpoint_recovery();
        // Remember where we were looking, so a relaunch picks up the map where it was left. Only
        // while no explicit startup view is saved — that one is the user's choice, not ours.
        // Written here rather than per-frame: Android's alert service reads this file concurrently.
        #[cfg(not(target_os = "android"))]
        if self.settings.start_view.is_none() {
            log::debug!("remembering the last view for next launch");
            let view = &self.views[self.active];
            if view.site.is_some() || view.basemap.weather_product_kind().is_some() {
                self.settings.last_view = Some(crate::settings::StartView {
                    site: view.site.clone().unwrap_or_default(),
                    x: view.camera.center.0,
                    y: view.camera.center.1,
                    zoom: view.camera.zoom,
                });
            }
        }
        // Anything quiet hours is still holding: it is owed to the user when the window ends, and
        // that can be after a restart.
        // A poisoned lock still holds the data; dropping it here would silently lose
        // notifications the user is owed.
        self.settings.quiet_pending = match self.quiet_queue.lock() {
            Ok(q) => q.clone(),
            Err(p) => p.into_inner().clone(),
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.request_settings_save();
            self.persistence.flush();
            self.drain_persistence();
        }
        #[cfg(target_arch = "wasm32")]
        if self.settings != self.saved { self.settings.save(); }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // Android: feed the status-bar / gesture-bar insets so no UI draws under system chrome.
        crate::platform::apply_safe_area(ctx, raw_input);
        #[cfg(target_os = "android")]
        self.phone_back_input(ctx, raw_input);
        // Android: GameActivity's IME reports edits as editor state, not keystrokes; turn that
        // state into the text/backspace events egui's focused field expects.
        crate::platform::pump_ime(raw_input);
        // Android: clipboard text fetched by the paste bar lands as a real egui Paste event, so
        // the focused text field inserts it exactly like Ctrl+V would.
        if let Some(text) = self.pending_paste.take() {
            raw_input.events.push(egui::Event::Paste(text));
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ui_started = Instant::now();
        let (was_muted, warnings_were_spoken) = (self.settings.mute_alerts, self.settings.speak_warnings);
        crate::profiling::new_frame();
        crate::prof_scope!("ui");
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        self.phone_active = self.phone_mode(ctx);
        #[cfg(target_arch = "wasm32")]
        if LIGHTWEIGHT_VIEWER && !self.embed && lean_chrome::react::wants_scan() {
            self.phone_active = false;
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(theme) = lean_chrome::react::take_theme(ctx) {
            self.set_workspace_theme(theme);
        }
        self.settings.colorway.activate();
        self.drawer.phone = self.phone_active;
        if std::mem::take(&mut self.initial_layout_pending) {
            self.restore_initial_layout(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.drain_persistence();

        // Stamp this frame for the background workers' foreground gate (see
        // `platform::activity`). A frame that follows a gap means the app just came back, so
        // force one refresh rather than making the user wait out the poll interval.
        self.frame_nr = self.frame_nr.wrapping_add(1);
        for (view, token) in self.views.iter_mut().zip(crate::gpu_metrics::painted_tokens()) {
            view.acknowledge_presentation(token);
            view.expire_storm_motion();
        }
        wxdata::stats::bump(wxdata::stats::Counter::FramesDrawn);
        self.map_input_active = !(LIGHTWEIGHT_VIEWER && self.tour.open)
            && map_gesture_on_map(ctx, &self.mobile_occlusion);
        self.gesture_live = self.map_input_active || self.views.iter().any(|v| v.camera_motion.active());
        self.map_upload_budget = crate::map_work::UploadBudget::frame(self.gesture_live);
        if crate::gpu_metrics::device_lost() {
            egui::Window::new("Graphics device lost").collapsible(false).show(ctx, |ui| {
                ui.label("Rendering has stopped. Restart HookEcho to restore the graphics device.");
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.perf.tick(ctx);
        #[cfg(debug_assertions)]
        self.frame_time_overlay(ctx);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let resumed = crate::platform::activity::mark_frame(focused);
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.persistence_focused && !focused {
                self.request_settings_save();
                self.checkpoint_recovery();
            }
            self.persistence_focused = focused;
        }
        let reconnected = crate::platform::network_recovered();
        if reconnected {
            let now = Instant::now();
            for request in self.arch_warning_requests.wanted.values_mut() {
                if let Some(retry_at) = &mut request.retry_at { *retry_at = now; }
            }
            if let Some(retry_at) = &mut self.dat_request.retry_at { *retry_at = now; }
        }
        if let (true, Some((_, retry_at))) = (reconnected, self.arch_lsr_retry.as_mut()) {
            *retry_at = Instant::now();
        }
        if resumed || reconnected {
            self.warning_pulse.quiet_next();
            self.warning_tones.quiet_next();
            wxdata::stats::radar_event(if reconnected { "network_recovered" } else { "foreground_refresh" }, "", serde_json::Value::Null);
            self.last_stream_attempt = None;
            self.overlay_last_fetch = None;
            for v in &mut self.views {
                v.last_poll = None;
            }
            // A resume is also how a notification tap arrives: the activity wrote the target
            // before handing us back the surface.
            self.drain_goto_file(ctx);
        }
        // A deep link that arrives while the app is already on screen never produces a resume, so
        // the drain above would never see it — on Android the activity is reused
        // (`launchMode="singleTask"`) and only `onNewIntent` fires; on desktop the second process
        // hands its link over and exits. ponytail: a one-second stat of a path that usually does
        // not exist, rather than a callback into the event loop.
        if self
            .goto_poll
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1))
        {
            self.goto_poll = Some(Instant::now());
            self.drain_goto_file(ctx);
            #[cfg(target_arch = "wasm32")]
            self.apply_goto_hash(ctx, false);
        }
        // The settings window has no HTTP client or runtime, so the voice-download button raises
        // a flag and the work happens here, on the same spawner everything else fetches on.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = crate::speech::take_voice_request() {
            self.download_voice(id);
        }
        // A file the user picked, from any of the import buttons. Routed here rather than at the
        // button, because on Android the picker is an activity result that lands long after the
        // click — through the same file handover a notification tap uses.
        if let Some(error) = crate::dialog::take_error() {
            self.toast(ToastKind::Error, error);
        }
        if let Some(import) = crate::dialog::take_result() {
            self.apply_import(import, ctx);
        }
        if let Some(result) = self.import_pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err("Import worker stopped".into())),
        }) {
            self.import_pending = None;
            crate::dialog::finish_import();
            match result {
                Ok(prepared) => self.apply_prepared_import(prepared, ctx),
                Err(error) => self.toast(ToastKind::Error, format!("Import failed: {error}")),
            }
        }

        // Android paste: re-focus the text field that lost focus to the Paste-button tap, before
        // any window draws, so the queued Paste event (see `raw_input_hook`) lands in it.
        if let Some(id) = self.paste_target.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }

        // Tray menu commands (Linux StatusNotifier): restore the window or quit for real.
        // Keep the tray menu telling the truth: alert count, mute state, starred sites. Sent only
        // when it changes — every send is a D-Bus round trip on the tray thread.
        {
            let want = crate::tray::TrayState {
                alerts: self.active_alert_features().len(),
                muted: self.settings.mute_alerts,
                starred: self.settings.presets.clone(),
            };
            if self.tray_state != want {
                self.tray_state = want.clone();
                crate::tray::set_state(want);
            }
        }
        {
            // Drained first: the handlers below need `&mut self`, and the receiver lives in it.
            let cmds: Vec<crate::tray::TrayCmd> = self.tray_rx.try_iter().collect();
            for cmd in cmds {
                match cmd {
                    crate::tray::TrayCmd::Show => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    crate::tray::TrayCmd::Quit => {
                        self.really_quit = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    crate::tray::TrayCmd::Mute => {
                        self.apply_action(BindableAction::ToggleMute, ctx);
                    }
                    crate::tray::TrayCmd::Site(id) => {
                        // Same path the site dialog uses: `sync_pane` does the rest next frame.
                        self.views[self.active].site = Some(id);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
            }
        }

        // Strikes age out on their own clock: the deque only shrinks here, so a quiet topic
        // still empties the map rather than freezing the last minute of a storm on it.
        if !self.strikes.is_empty() {
            let cutoff = chrono::Utc::now() - chrono::Duration::seconds(STRIKE_WINDOW_SECS);
            while self.strikes.front().is_some_and(|&(_, _, t)| t < cutoff) {
                self.strikes.pop_front();
            }
        }

        // Commands off the broker, drained the same way and applied through the same paths the
        // tray uses. They land on the next repaint rather than instantly, which for "point at the
        // storm" is close enough and keeps every state change on one thread.
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        for cmd in crate::mqtt::drain() {
            match cmd {
                crate::mqtt::Cmd::Mute(want) => {
                    if self.settings.mute_alerts != want {
                        self.apply_action(BindableAction::ToggleMute, ctx);
                    }
                }
                crate::mqtt::Cmd::Site(id) => {
                    if wxdata::sites::site_by_id(&id).is_some() {
                        self.views[self.active].site = Some(id);
                    } else {
                        log::warn!("mqtt: no such site {id}");
                    }
                }
                crate::mqtt::Cmd::Product(code) => {
                    if let Some(m) = Moment::from_code(&code) {
                        let srv = self.views[self.active].srv;
                        self.apply_palette(PaletteAction::SetMoment(m, srv), ctx);
                    }
                }
                crate::mqtt::Cmd::Strike { lon, lat, time } => {
                    self.strikes.push_back((lon, lat, time));
                    // A busy night over a whole continent is a lot of strikes, and the painter
                    // walks the whole deque. Cap it and let the oldest fall off early.
                    while self.strikes.len() > STRIKE_CAP {
                        self.strikes.pop_front();
                    }
                }
            }
        }

        // Run-in-background: when the user closes the window and close-to-tray is on (and it wasn't
        // a tray "Quit"), cancel the quit and hide instead — the app keeps polling alerts and
        // pushing ntfy. Restore via the tray icon (or the taskbar when no tray host is present).
        if self.settings.close_to_tray
            && !self.really_quit
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            let cmd = if self.tray_present.load(std::sync::atomic::Ordering::Relaxed) {
                egui::ViewportCommand::Visible(false) // hide fully; the tray restores it
            } else {
                egui::ViewportCommand::Minimized(true) // no tray → keep a taskbar entry
            };
            ctx.send_viewport_cmd(cmd);
        }

        // "Modern dark pro" styling (palette/spacing/rounding/accent). Re-applied when the theme
        // or the system light/dark preference changes — it rebuilds and installs a whole
        // `egui::Style`, which is wasted work on every other frame.
        let system_dark = ctx.input(|i| i.raw.system_theme) != Some(egui::Theme::Light);
        // Use the workspace palette for default dialogs too. Preserve explicit
        // accessibility choices and the independent radar/map theme.
        let menu_theme = match (self.settings.colorway, self.settings.theme) {
            (crate::workspace_style::Colorway::Midnight, crate::settings::Theme::Dark) =>
                crate::settings::Theme::Midnight,
            (_, theme) => theme,
        };
        let theme_key = AppliedTheme {
            colorway: self.settings.colorway,
            menu: menu_theme,
            system_dark,
            density: self.settings.density,
            accent: self.settings.accent,
        };
        if self.theme_applied != Some(theme_key) {
            crate::theme::apply(
                ctx,
                theme_key.menu,
                theme_key.system_dark,
                theme_key.density,
                theme_key.accent,
            );
            #[cfg(target_arch = "wasm32")]
            lean_chrome::react::sync_theme(theme_key.colorway);
            self.theme_applied = Some(theme_key);
        }

        // UI scale: apply the setting when the slider moved, else absorb built-in keyboard zoom
        // (Ctrl+= / Ctrl+- / Ctrl+0) back into the setting so it persists.
        if (self.settings.ui_scale - self.ui_scale_applied).abs() > 1e-3 {
            ctx.set_zoom_factor(self.settings.ui_scale);
            self.ui_scale_applied = self.settings.ui_scale;
        } else {
            let z = ctx.zoom_factor();
            self.settings.ui_scale = z;
            self.ui_scale_applied = z;
        }

        self.drive_snapshot_push(ctx);
        #[cfg(target_os = "android")]
        self.drive_widget_snapshot(ctx);
        self.poll_loop_encoding();
        self.save_pending_screenshot(ctx);
        self.load_marker_icons(ctx);
        self.drive_loop_export(ctx);
        self.apply_chase();
        self.sync_share(ctx);
        self.poll_sync(ctx);
        self.sync_forecast_scrub();
        retain_prefetch_sites(&mut book(&self.prefetching), self.views.iter().filter_map(|view| view.site.as_deref()));
        self.poll_messages();
        self.sync_warning_timeline_seek();
        self.poll_overlays();
        if LIGHTWEIGHT_VIEWER { self.update_lean_warnings(ctx); }
        #[cfg(target_arch = "wasm32")]
        {
            ui::marker_window::sync_web_push_places(&self.settings.markers);
            self.open_linked_bulletin(ctx);
        }
        self.advance_mrms_playback(ctx);
        self.sync_mrms_measurements(ctx);
        // Time-machine warnings + storm reports: swap in archived sets while scrubbed.
        self.sync_archive_warnings(ctx);
        self.sync_archive_lsr(ctx);
        if LIGHTWEIGHT_VIEWER {
            self.sync_weather_layers(ctx);
        }
        self.refresh_feeds(ctx);
        // Bindings are polled once, globally: a hotkey works the same in OBS mode, on mobile, and
        // with the drawer open. `capture_key` suppresses the table while the Hotkeys tab is
        // listening for the next keypress.
        // Modal dialogs, popups and the workspace drawer own keyboard input until dismissed.
        // In particular, Escape must not also hide the entire map chrome underneath them.
        if let Some(due) = self.station_inspector_due {
            let (now, interrupted) = ctx.input(|i| (i.time,
                !i.focused || i.pointer.any_pressed() || i.smooth_scroll_delta != egui::Vec2::ZERO
                    || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))));
            if interrupted || !self.settings.radar_workspace {
                self.station_inspector_due = None;
            } else if now >= due {
                self.station_inspector_due = None;
                if self.last_site_tap.is_some_and(|(idx, site)| idx == self.active && self.views[idx].site.as_deref() == Some(site)) {
                    self.open_station_inspector(ctx);
                }
            }
        }
        let blocking_surface = (LIGHTWEIGHT_VIEWER && self.tour.open)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || egui::Popup::is_any_open(ctx)
            || chrome::open_history_menu(ctx).is_some()
            || (self.settings.radar_workspace && Self::station_inspector_open(ctx));
        self.voice_tick(ctx, blocking_surface);
        self.navigate_with_keys(ctx, blocking_surface);
        if !blocking_surface {
            self.handle_product_lens_keys(ctx);
            self.close_radar_comparison_on_escape(ctx);
        }
        if !blocking_surface && (self.box_zoom.is_some() || self.tool == MapTool::BoxZoom)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if let Some(drag) = &mut self.box_zoom { drag.cancelled = true; }
            self.tool = MapTool::Interrogate;
        }
        if !blocking_surface && self.map_margin_open()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.close_map_margin();
        }
        if !blocking_surface && (self.storm_inspector.has_selection() || self.velocity_pin_pick_pending())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.velocity_pin_pick_pending() {
                self.cancel_velocity_pin_pick();
            } else if !self.storm_inspector.cancel_pick() {
                self.storm_inspector.clear_selection();
            }
        }
        if !LIGHTWEIGHT_VIEWER && !blocking_surface && hotkeys::search_requested(ctx) {
            self.apply_action(BindableAction::CommandSearch, ctx);
        }
        if LIGHTWEIGHT_VIEWER && !self.phone_active && !self.embed && !blocking_surface
            && self.monitor.is_none() && self.site_dialog.is_none() && self.layout_draft.is_none()
            && !self.capture_key && !ctx.text_edit_focused()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K))
        {
            lean_chrome::library::request(ctx);
        }
        if !self.capture_key && !blocking_surface {
            // Space mirrors the transport button. A focused editor owns its spaces. Escape
            // closes a popup or panel before acting as the map-wide show/hide switch.
            if !ctx.memory(|m| m.focused().is_some())
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
                && (!LIGHTWEIGHT_VIEWER || !self.lean_national_active())
            {
                if LIGHTWEIGHT_VIEWER { self.autoplay_pending = false; }
                self.views[self.active].timeline.toggle_play();
                self.record_interaction("toggle_playback");
            }
            if !LIGHTWEIGHT_VIEWER && !egui::Popup::is_any_open(ctx) && !self.panel_open && !self.drawer.is_open()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                if self.tool != MapTool::Interrogate {
                    self.tool = MapTool::Interrogate;
                } else {
                    self.apply_action(BindableAction::ToggleObs, ctx);
                }
            }
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) {
                for action in hotkeys::poll(ctx, &hotkeys::active(&self.settings)) {
                    if !LIGHTWEIGHT_VIEWER {
                        self.apply_action(action, ctx);
                    } else if self.analyst_open && matches!(action, BindableAction::StepBack | BindableAction::StepForward) {
                        self.views[self.active].timeline.step(if action == BindableAction::StepBack { -1 } else { 1 });
                    }
                }
            }
        }

        self.drive_obs_tour();

        // eframe's root Ui spans the full viewport (deliberately edge-to-edge), so panels ignore
        // egui's safe area; reserve the system-bar strips ourselves. Floating windows/areas
        // constrain to content_rect natively. Zero-size off-Android (insets only fed there).
        let vr = ctx.viewport_rect();
        let cr = ctx.content_rect();
        if cr.top() > vr.top() {
            egui::Panel::top("safe_top")
                .exact_size(cr.top() - vr.top())
                .frame(egui::Frame::NONE)
                .show(root, |_| {});
        }
        if vr.bottom() > cr.bottom() {
            egui::Panel::bottom("safe_bottom")
                .exact_size(vr.bottom() - cr.bottom())
                .frame(egui::Frame::NONE)
                .show(root, |_| {});
        }
        if cr.left() > vr.left() {
            egui::Panel::left("safe_left")
                .exact_size(cr.left() - vr.left())
                .frame(egui::Frame::NONE)
                .show(root, |_| {});
        }
        if vr.right() > cr.right() {
            egui::Panel::right("safe_right")
                .exact_size(vr.right() - cr.right())
                .frame(egui::Frame::NONE)
                .show(root, |_| {});
        }

        // The tour highlights real chrome, so the rects have to come from this frame's draw.
        self.tour_anchors = Default::default();

        // Docked desktop chrome. Declared before every floating Area so those constrain to what's
        // left of the viewport (`self.chrome_rect`) instead of covering the bars.
        // Embedded panes keep their chrome: without it there is no play button, no site picker and
        // no product menu, and an iframe is exactly where a user can't reach those any other way.
        // `embed` still buys the idle heartbeat and the state postMessage.
        let bare = self.obs_mode;
        // Canvas panels and radar share a single WebGL context. Keep the map's
        // camera and hit testing within its FlexLayout tab.
        #[cfg(target_arch = "wasm32")]
        let mut map_ui;
        #[cfg(target_arch = "wasm32")]
        let root = if let Some(rect) = lean_chrome::react::map_rect(ctx) {
            map_ui = root.new_child(egui::UiBuilder::new().max_rect(rect));
            &mut map_ui
        } else {
            root
        };
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        self.tick_broadcast_program(root.ctx());

        self.chrome_rect = root.available_rect_before_wrap();
        // Before any chrome: everything below asks `motion::reduced()`, and the answer has to be
        // the same for every surface in a frame.
        let setup_ms = ui_started.elapsed().as_secs_f32() * 1000.0;
        let chrome_started = Instant::now();
        ui::motion::frame(ctx, self.settings.reduce_motion, _frame.info().cpu_usage);
        if ui::motion::reduced() {
            self.warning_pulse.stop();
        }

        // Chrome: touch-first on Android (top chips + bottom sheet + docked toolbar), desktop
        // otherwise (the floating map-first chrome below). Both funnel into the same `UiActions`
        // handling. The occlusion rects are rebuilt from scratch every frame; a stale rect would
        // keep swallowing gestures over a sheet that closed.
        self.mobile_occlusion.clear();
        ctx.data_mut(|d| d.remove::<usize>(egui::Id::new("workspace_imagery_timebar_pane")));
        let mut workspace_imagery_bar_handled = false;
        if !self.panel_open && !Self::station_inspector_open(ctx) { self.drawer.resume(); }
        self.refresh_priority_overlays(ctx);
        self.drawer.begin_frame(ctx);
        if self.panel_open && !blocking_surface && !self.capture_key
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.panel_open = false;
            self.sidebar_focus_search = false;
        }
        self.compass.active = false;
        if LIGHTWEIGHT_VIEWER && !bare {
            if !self.tour.open {
                self.lean_chrome(ctx, root);
                self.sync_permalink();
            } else {
                self.chrome_rect = root.available_rect_before_wrap();
            }
        } else if !bare {
            self.alert_margin(root);
            self.chrome_rect = root.available_rect_before_wrap();
            // The phone draws its own top strips and back wiring first, and can ask for the rest
            // to be skipped entirely (the hide-all-chrome eye). Desktop draws the window frame
            // first instead: its drag strip covers the top edge, and everything after it takes
            // back the clicks that land on an actual control.
            let phone_layout = chrome::compact(ctx);
            let chrome = if phone_layout {
                self.mobile_chrome(ctx)
            } else {
                self.window_frame(ctx);
                true
            };
            if chrome {
                self.sync_permalink();
                if phone_layout { self.mobile_navigation(ctx); }
                else { self.search_pill(ctx); }
                self.panel(ctx, root);
                self.workbench_inspector(ctx, root);
                let station_sheet = phone_layout && self.settings.radar_workspace && self.reserve_station_sheet(root);
                // The analyst docks reserve map width. Center the transport and map chips in
                // the remaining viewport rather than underneath either dock.
                self.chrome_rect = root.available_rect_before_wrap();
                // A comparison export labels each pane along its lower edge. Keep the
                // playback transport out of those captures so neither the controls nor
                // the captions obscure one another.
                let comparison_capture = self.views.len() > 1
                    && (self.share_card.is_some() || self.share_card_capture_frames > 0);
                let site_picker_on_phone = phone_layout && self.site_dialog.is_some();
                if !comparison_capture && !site_picker_on_phone && (!station_sheet || self.chrome_rect.height() > 255.0) { self.scrubber(ctx); }
                if self.settings.radar_workspace && !phone_layout {
                    self.goes_time_bar(ctx);
                    workspace_imagery_bar_handled = true;
                }
                if !phone_layout && !self.analyst_open && !self.drawer.is_open() {
                    self.priority_dock(ctx);
                    if self.active_workspace.as_deref() == Some("National overview")
                        && self.views[self.active].fields_on.contains(&crate::render::FieldLayer::Mrms) {
                        self.national_signal_strip(ctx);
                    }
                }
                self.basemap_panel(ctx);
                self.info_chip(ctx);
                if !site_picker_on_phone { self.error_chip(ctx); }
                if !phone_layout { self.update_chip(ctx); }
                self.quality_chip(ctx);
            }
        }

        // The one decoration with no job. Costs nothing after the first second and a half, and
        // never runs at all under OBS — a capture is not a place for a flourish.
        if !bare && !LIGHTWEIGHT_VIEWER {
            ui::motion::intro(
                ctx,
                self.chrome_rect,
                crate::theme::accent(self.settings.theme),
            );
        }
        let primary_chrome_ms = chrome_started.elapsed().as_secs_f32() * 1000.0;
        let window_chrome_started = Instant::now();

        // Over everything, and only while a capture is pending.
        self.share_card_footer(ctx);
        self.loop_export_progress(ctx);

        // The spotlight tour, over the chrome it points at. Paused under the first-run card and
        // the cheat sheet — all three draw on `Order::Foreground` and would fight for it.
        if !LIGHTWEIGHT_VIEWER && self.tour.open && !self.firstrun.open && !self.show_cheatsheet {
            let v = &self.views[self.active];
            let sig = ui::tour::Signals {
                moment: v.moment,
                srv: v.srv,
                playhead: v.timeline.playhead,
                following: v.timeline.following,
            };
            let accent = crate::theme::accent(self.settings.theme);
            let anchors = self.tour_anchors;
            self.tour.show(ctx, &anchors, sig, accent);
        }

        if !LIGHTWEIGHT_VIEWER && self.quick_start_offer && !self.firstrun.open && !self.tour.open && !self.show_cheatsheet {
            let mut open = true;
            let mut start = false;
            let mut dismiss = false;
            egui::Window::new("Radar selected")
                .open(&mut open).collapsible(false).resizable(false)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 126.0])
                .show(ctx, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 48.0).min(320.0));
                    ui.label("Learn to change products, play an animation, and return to live.");
                    ui.horizontal(|ui| {
                        start = ui.add_sized([140.0, 44.0], egui::Button::new("Start quick guide")).clicked();
                        if ui.add_sized([100.0, 44.0], egui::Button::new("Not now")).clicked() { dismiss = true; }
                    });
                });
            if start { self.tour.start(); }
            self.quick_start_offer = open && !start && !dismiss;
        }

        // One quiet check per session, once the app has settled — so a stale build tells you so
        // without anyone opening About.
        if !LIGHTWEIGHT_VIEWER && ctx.input(|i| i.time) > 30.0 {
            self.check_for_update(ctx);
        }
        while let Ok(state) = self.update_rx.try_recv() {
            self.update_state = state;
        }
        if self.about_open {
            let accent = crate::theme::accent(self.settings.theme);
            let mut open = self.about_open;
            ui::about_window::show(ctx, &mut open, &self.update_state, accent, &mut self.drawer);
            self.about_open = open;
        }

        // The `?` cheat sheet floats over everything, including the first-run card.
        if self.show_cheatsheet {
            let entries = self.palette_entries();
            let bindings = hotkeys::active(&self.settings);
            let accent = crate::theme::accent(self.settings.theme);
            self.show_cheatsheet = ui::cheatsheet::show(ctx, &bindings, &entries, accent);
        }

        // First run: pick a radar (or let the location do it) and get out of the way.
        let setup = (!LIGHTWEIGHT_VIEWER)
            .then(|| ui::firstrun::show(ctx, &mut self.firstrun, &mut self.settings)).flatten();
        if let Some(fin) = setup {
            self.settings.setup_done = true;
            self.request_settings_save();
            let v = &mut self.views[self.active];
            if let Some((lon, lat)) = fin.location.filter(|_| fin.site.is_empty()) {
                v.camera = crate::render::mercator::Camera::at_lonlat(lon, lat, 6.0);
                self.select_worldwide_source(crate::tiles::BasemapStyle::worldwide_for_location(lon, lat));
                self.toast(ToastKind::Info, "No nearby supported radar station. Showing worldwide imagery for your location.");
            } else {
                v.site = Some(fin.site.clone());
                ui::site_dialog::center_on_site(&mut v.camera, &fin.site);
            }
            if fin.located && !fin.site.is_empty() {
                self.quick_start_offer = !fin.take_tour;
                // Nobody chose this site, so say which one it is and that it can be changed.
                self.toast(
                    ToastKind::Info,
                    format!(
                        "Nearest radar: {} — change it any time in the panel",
                        fin.site
                    ),
                );
            }
            if fin.take_tour {
                self.tour.start();
            }
        }
        if !LIGHTWEIGHT_VIEWER && !self.firstrun.open && !self.settings.setup_done {
            // Dismissed without finishing. Setup is optional and re-runnable from three places,
            // so take the ✕ at its word rather than reopening this on every launch.
            self.settings.setup_done = true;
            self.request_settings_save();
        }

        self.show_configuration_windows(ctx);
        self.show_location_windows(ctx);
        self.show_forecast_windows(ctx);
        self.show_replay_windows(ctx, workspace_imagery_bar_handled);
        let window_chrome_ms = window_chrome_started.elapsed().as_secs_f32() * 1000.0;
        let secondary_chrome_started = Instant::now();
        self.show_detail_windows(ctx);

        // A compact Android screen paints one pane at a time. Fetch its siblings only when
        // selected; otherwise four-pane Analyst eagerly decodes three invisible radar volumes.
        let phone_solo = self.uses_single_phone_pane(ctx);
        // Turn this frame's UI mutations into uploads/fetches before painting the map.
        let secondary_chrome_ms = secondary_chrome_started.elapsed().as_secs_f32() * 1000.0;
        let chrome_ms = chrome_started.elapsed().as_secs_f32() * 1000.0;
        let sync_started = Instant::now();
        // Apply a linked station change before any follower can queue the old site.
        let active = self.active;
        // The default site is only a placeholder while the phone's first-run
        // picker is open. Don't fill the decoder with its history before selection.
        let choosing_site = self.phone_active && self.tour.open && !self.settings.setup_done;
        for idx in std::iter::once(active).chain((0..self.views.len()).filter(|&i| i != active)) {
            if choosing_site { break; }
            if !phone_solo || idx == self.active {
                self.sync_pane(idx, ctx);
                // The phone draws both products together. Pick the follower's
                // target before it looks up its scan, not after both uploads.
                if idx == active && self.phone_active {
                    self.align_pane_times();
                }
            } else {
                // Inactive phone panes keep their choices and timeline, not decoded sweeps.
                // The shared scan cache can refill them when selected again.
                self.views[idx].volume = None;
                self.views[idx].forget_recent();
                self.views[idx].clear_presentation();
                self.views[idx].last_poll = None;
                self.pane_shown.remove(&idx);
            }
        }
        self.sync_radar_comparison(ctx);
        self.sync_storm_history(ctx);
        self.sync_velocity_pin_pick();
        self.sync_velocity_pin_history(ctx);
        let placefile_view = self.placefile_view(ctx);
        self.sync_overlay(placefile_view);
        let sync_ms = sync_started.elapsed().as_secs_f32() * 1000.0;

        // OBS-mode hint so the chrome-free view is still escapable.
        if self.obs_mode {
            egui::Area::new("obs_hint".into())
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-10.0, 10.0))
                .interactable(false)
                .show(root, |ui| {
                    let txt = if self.obs_tour {
                        "Map only · tour (Esc or F8 shows controls · F9 stops tour)"
                    } else {
                        "Map only · Esc or F8 shows controls"
                    };
                    egui::Frame::new()
                        .fill(egui::Color32::from_black_alpha(150))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.colored_label(egui::Color32::from_white_alpha(200), txt)
                        });
                });
        }

        let map_started = Instant::now();
        let placefile_labels = self.placefile_labels_cached(placefile_view);
        // Visibility history spans the frame; each clipped pane starts a fresh collision pass.
        self.labels.begin();
        let central = egui::CentralPanel::default();
        let central = if self.phone_active { central.frame(egui::Frame::NONE) } else { central };
        let mut layout_bounds = self.chrome_rect;
        central.show(root, |ui| {
            // Wait only for the map. Keep the first frame and its navigation responsive.
            // Do not drain incremental GPU uploads until a renderer can consume them.
            #[cfg(target_os = "android")]
            if let Some(builder) = self.map_builder.as_ref() {
                if !builder.is_finished() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(12));
                    return;
                }
                let resources = self.map_builder.take().unwrap().join().expect("map pipelines");
                _frame.wgpu_render_state().expect("wgpu backend").renderer.write()
                    .callback_resources.insert(resources);
            }
            let mut full = ui.available_rect_before_wrap();
            let n = self.views.len();
            if n > 1 && self.settings.radar_workspace && !self.obs_mode && !LIGHTWEIGHT_VIEWER && !chrome::compact(ctx) {
                // Global controls occupy one common header above the pane product tabs.
                full.min.y = (self.chrome_rect.top() + 96.0).min(full.bottom());
            }
            // A phone shows one pane at a time. Two 400x400 pt panes stacked is two views of
            // nothing; the pane strip above the scrubber is how you get to the others.
            // Only where one pane is all that fits: a tablet shows the split.
            // Focus only changes which map we paint. Keep sibling scans and linked
            // cameras warm so restoring the grid doesn't discard a comparison.
            let analysis = self.analysis_grid();
            let solo = self.uses_single_phone_pane(ctx) || self.analysis_focused();
            let wipe = if self.phone_active { None } else { self.prism_wipe(ctx, full) };
            let rects = if solo || wipe.is_some() {
                vec![full; n]
            } else if analysis && self.phone_active {
                self.phone_pane_rects(ctx, full)
            } else if analysis && n==2 && self.desktop_grid().is_none() && self.settings.layout==crate::workspace_style::Layout::Atlas && self.views[0].fields_on.contains(&crate::render::FieldLayer::Mrms) {
                lean_chrome::presets::atlas_rects(full)
            } else {
                self.desktop_rects(ctx, full)
            };
            self.pane_bounds = rects.clone();
            layout_bounds = full;

            // If cameras are linked, mirror the active pane's camera to the others.
            if self.link_cameras {
                let cam = self.views[self.active.min(n - 1)].camera;
                for v in &mut self.views {
                    v.camera = cam;
                }
            }

            if !self.phone_active {
                self.align_pane_times();
            }

            let mut clear_tiles = self.tiles
                .set_keys(&self.settings.mapbox_key, &self.settings.maptiler_key);
            clear_tiles |= self.tiles.set_custom_template(&self.settings.custom_tile_url);
            self.tiles.set_custom_max_z(self.settings.custom_tile_max_z);
            // Ask for `@2x` tiles where the provider serves them: same tile count, twice the
            // pixels, labels drawn for the density instead of magnified. Off on a metered link —
            // a double-resolution tile is roughly double the bytes.
            clear_tiles |= self.tiles.set_retina(ctx.pixels_per_point() > 1.0
                && !crate::family_hub() && !crate::platform::is_metered());
            if self.settings.link_satellite_times {
                let leader = &mut self.views[self.active.min(n - 1)];
                if leader.basemap.timed() { leader.satellite.bind_source(leader.basemap.slug()); }
                let (follow_radar, time) = (leader.satellite.follow_radar, leader.satellite.time);
                for view in &mut self.views {
                    if view.basemap.timed() { view.satellite.bind_source(view.basemap.slug()); }
                    view.satellite.follow_radar = follow_radar;
                    view.satellite.time = time;
                }
            }
            self.last_viewport = rects
                .get(self.active)
                .map_or((full.width(), full.height()), |r| (r.width(), r.height()));

            self.linked_probe = if (analysis || self.interface_pin_enabled()) && self.analysis_pin.is_some() {
                self.analysis_pin
            } else if n > 1 && (self.link_cameras || self.link_times) {
                ui.input(|input| input.pointer.hover_pos()).and_then(|pos| {
                    if analysis && (self.tour.open || !map_input_at(ctx, pos, &self.mobile_occlusion)
                        || egui::Popup::is_any_open(ctx) || self.tool != MapTool::Interrogate) {
                        return None;
                    }
                    rects.iter().enumerate().find_map(|(i, rect)| {
                        if analysis && (solo && i != self.active || if self.phone_active {
                            lean_chrome::analysis::phone_header_rect(*rect).contains(pos)
                        } else { pos.y < rect.top() + lean_chrome::analysis::HEADER_HEIGHT }) {
                            return None;
                        }
                        if !rect.contains(pos) { return None; }
                        self.views[i].camera.pick_world(
                                (pos.x - rect.left(), pos.y - rect.top()),
                                (rect.width(), rect.height()),
                            ).map(|world| {
                                let (lon, lat) = crate::render::mercator::world_to_lonlat(world.0, world.1);
                                [lon, lat]
                            })
                    })
                })
            } else {
                None
            };

            // Which pane carries the once-per-frame work (tile-cache clears, the shared label
            // pass): the first one actually drawn, which under `solo` is the active one.
            let head = if solo { self.active.min(n - 1) } else { 0 };
            for (i, prect) in rects.iter().enumerate() {
                if solo && i != head {
                    continue;
                }
                let first = i == head;
                // Both wipe panes use identical camera geometry. Only the scissor and
                // hit-test bounds differ, so the two radar textures align at any split.
                let before = ui.clip_rect();
                let visible = wipe.map_or(*prect, |halves| halves[i]);
                if wipe.is_some() { ui.set_clip_rect(before.intersect(visible)); }
                self.render_pane(
                    ui,
                    ctx,
                    i,
                    *prect,
                    clear_tiles && first,
                    false,
                    first,
                    solo || i + 1 == n,
                    &placefile_labels,
                );
                if analysis {
                    self.analysis_header(ui, i, visible);
                } else {
                    self.paint_lean_analysis_caption(ui, i, *prect);
                }
                if wipe.is_some() { ui.set_clip_rect(before); }
            }

            // Pane borders; the active pane gets an accent outline. Nothing to outline under
            // `solo` — there is one pane on screen and the strip says which.
            if let Some([left, _]) = wipe {
                self.prism_handle(ui, full, left.right());
            } else if n > 1 && !solo {
                for (i, prect) in rects.iter().enumerate() {
                    let (w, col) = if i == self.active {
                        (2.0, if analysis { crate::theme::glacier::ACCENT } else { crate::theme::accent(self.settings.theme) })
                    } else {
                        (1.0, egui::Color32::from_gray(60))
                    };
                    ui.painter().rect_stroke(
                        *prect,
                        0.0,
                        egui::Stroke::new(w, col),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        });
        if LIGHTWEIGHT_VIEWER {
            if self.layout_draft.is_some() {
                self.layout_modal(ctx, self.chrome_rect, layout_bounds);
            }
            self.workspace_setup(ctx);
        }
        let map_ms = map_started.elapsed().as_secs_f32() * 1000.0;
        let tail_started = Instant::now();

        // Dirty-diff persistence: one write per actual change, from any mutation site. The
        // comparison walks the whole settings tree (palettes, placefiles, markers), so it runs at
        // most once a second rather than every frame; a change waits under a second to reach disk.
        let due = self
            .settings_checked
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1));
        if due {
            self.settings_checked = Some(Instant::now());
            self.checkpoint_recovery();
            // Fold the live overlay toggles into the settings so the diff below persists them
            // like any other change — no separate save path, no per-frame churn.
            if !LIGHTWEIGHT_VIEWER {
                let on: Vec<String> = OverlayToggle::ALL
                    .into_iter()
                    // Camera linking is a session decision about the panes on screen, not a layer.
                    .filter(|t| !t.session_only() && *self.overlay_flag(*t))
                    .map(|t| t.slug())
                    .collect();
                self.settings.overlays_on = Some(on);
            }
            // Same trick for the window: fold the live size in, and the ordinary diff-and-save
            // below persists it.
            //
            // Measured from the root `Ui`, not `ViewportInfo::inner_rect`: on Wayland the
            // compositor never tells a client where its window is, so `inner_rect` is `None`
            // there and this silently saved nothing at all. The root ui covers the whole
            // viewport, in egui points — logical points divided by the ui-scale zoom — so
            // multiplying the zoom back gives the units `with_inner_size` wants.
            //
            // While maximized the size on screen is the screen's, not the one to restore to, so
            // the previous size is kept and only the flag moves.
            #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
            {
                let (maximized, minimized) = root.ctx().input(|i| {
                    (
                        i.viewport().maximized.unwrap_or(false),
                        i.viewport().minimized.unwrap_or(false),
                    )
                });
                let size = root.max_rect().size() * root.ctx().zoom_factor();
                if !minimized && size.x > 1.0 && size.y > 1.0 {
                    let (width, height) = match self.settings.window {
                        Some(w) if maximized => (w.width, w.height),
                        _ => (size.x, size.y),
                    };
                    self.settings.window = Some(crate::settings::WindowGeom {
                        width,
                        height,
                        maximized,
                    });
                }
            }
        }
        if !was_muted && self.settings.mute_alerts {
            crate::speech::stop();
        } else if warnings_were_spoken && !self.settings.speak_warnings {
            crate::speech::stop_voice();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if due { self.request_settings_save(); }
        #[cfg(target_arch = "wasm32")]
        if due
            && self.browser_settings_retry.is_none_or(|at| Instant::now() >= at)
            && (self.settings != self.saved || self.browser_gis_pending.is_some()
                || self.settings.pending_browser_gis().next().is_some())
        {
            // A palette-map change reloads the color tables (bumps gen -> LUT re-bake).
            if self.settings.palettes != self.saved.palettes || self.settings.web_files != self.saved.web_files {
                self.palettes.reload(&self.settings.palette_paths());
            }
            match self.save_browser_settings(ctx) {
                Ok(true) => {
                    self.saved = self.settings.clone();
                    self.settings_save_error = None;
                    self.browser_settings_retry = None;
                }
                Ok(false) => {}
                Err(e) => {
                    self.browser_settings_retry = Some(Instant::now() + Duration::from_secs(15));
                    if self.settings_save_error.as_deref() != Some(e.as_str()) {
                        self.toast(ToastKind::Error, format!("Settings were not saved — {e}"));
                        self.settings_save_error = Some(e);
                    }
                }
            }
        }

        // Embedded in another page: hand the active pane's state to the parent frame so it can
        // persist it. Our own localStorage is partitioned (or wiped) inside a third-party iframe,
        // so the host is the only place this survives a reload. Same once-a-second tick as above,
        // and only when something actually moved.
        #[cfg(target_arch = "wasm32")]
        if due && self.embed {
            self.post_state_to_parent();
            self.report_program_ready();
        }

        // Android text input: summon/dismiss the soft keyboard as egui focus moves in/out of
        // text fields, and float a Paste button (the system clipboard is unreachable from the
        // soft keyboard otherwise — egui gets the text as a Paste event next frame).
        if cfg!(target_os = "android") {
            let wants = ctx.output(|output| output.ime.is_some());
            if wants != self.ime_shown {
                crate::platform::show_soft_input(wants);
                self.ime_shown = wants;
            }
            if wants {
                egui::Area::new(egui::Id::new("android_paste_bar"))
                    .anchor(egui::Align2::RIGHT_TOP, [-8.0, 64.0])
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            if ui.button("Paste").clicked() {
                                self.pending_paste = crate::platform::clipboard_text();
                                // Remember the field losing focus to this tap, to restore it next
                                // frame so the Paste event has somewhere to land.
                                self.paste_target = ui.ctx().memory(|m| m.focused());
                            }
                        });
                    });
            }
        }

        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        self.mini_loop_viewport(ctx);

        self.crash_report_window(ctx);
        #[cfg(target_arch = "wasm32")]
        lean_chrome::react::finish(ctx);

        // Idle heartbeat so clocks (volume age, countdowns) tick without input. Data arrivals and
        // animations (pulse, banners) request faster repaints on their own. Slower on Android to
        // spare the battery — nothing on screen changes faster than this between frames.
        // An untouched embed is a still picture on someone else's dashboard: one frame a minute
        // keeps the clocks honest without spending the host's CPU. The first interaction wakes it
        // for good; data arrivals still request their own repaints either way.
        let busy = ctx.input(|i| !i.events.is_empty() || i.pointer.any_down() || i.any_touches());
        if busy {
            self.last_input = Instant::now();
        }
        if self.embed && !self.embed_live && ctx.input(|i| i.pointer.any_down() || i.any_touches())
        {
            self.embed_live = true;
        }
        let idle = if self.embed && !self.embed_live {
            60_000
        } else if !crate::platform::activity::is_active() {
            2_000 // backgrounded: just enough to notice coming back
        } else if self.settings.battery_saver {
            // Four frames a second is still a live clock; it is not a live animation. Anything
            // that actually moves (a banner, a play head, an arriving volume) asks for its own
            // repaint and is unaffected.
            1_000
        } else if self.last_input.elapsed() > QUIET_AFTER {
            // This is a floor: input, playback and arriving data request earlier repaints.
            IDLE_QUIET_MS
        } else if cfg!(target_os = "android") {
            250
        } else {
            100
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.perf.idle_ms = idle;
        }
        let moving = self.gesture_live && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO
            || i.smooth_scroll_delta != egui::Vec2::ZERO || (i.zoom_delta() - 1.0).abs() > f32::EPSILON);
        self.adaptive.observe_phases([
            setup_ms, chrome_ms, sync_ms, map_ms,
            tail_started.elapsed().as_secs_f32() * 1000.0,
        ]);
        self.adaptive.observe_chrome_sections([
            primary_chrome_ms,
            window_chrome_ms,
            secondary_chrome_ms,
        ]);
        self.adaptive.observe_cadence(ctx.input(|i| i.unstable_dt) * 1000.0, moving);
        self.adaptive.observe(ui_started.elapsed().as_secs_f32() * 1000.0,
            self.settings.map_quality == crate::settings::MapQuality::Auto);
        #[cfg(target_os = "android")]
        if self.phone_active && !self.tour.open && !self.lean_warnings.location_open {
            crate::platform::set_back_consumed(self.phone_overlay_open(ctx) || self.analysis_focused());
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(idle));
    }
}

/// How much to trust a pure advection at the selected lead time.
///
/// The nowcast moves the echo that exists along the mean storm motion. It cannot grow a cell,
/// collapse one, or turn it, and every minute of lead is another minute for those to happen. Up
/// to 45 minutes — the range this shipped with — it is taken at face value; past that it fades,
/// which is the only honest way to keep offering it.
fn nowcast_confidence(lead_min: u8) -> f32 {
    const FULL: f32 = 45.0;
    const FLOOR: f32 = 0.35;
    if lead_min as f32 <= FULL {
        return 1.0;
    }
    let over = (lead_min as f32 - FULL) / (120.0 - FULL);
    (1.0 - over.clamp(0.0, 1.0) * (1.0 - FLOOR)).clamp(FLOOR, 1.0)
}
