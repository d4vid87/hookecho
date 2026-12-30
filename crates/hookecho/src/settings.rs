//! Persisted user settings (JSON at the platform config dir).
//!
//! Mirrors Supercell WX's settings tabs; only the General tab is wired in U1, the rest
//! land in later milestones. `#[serde(default)]` makes old config files forward-compatible
//! — new fields fill from `Default`, unknown fields are ignored.

use crate::ui::m3::Density;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use wxdata::level2::Moment;

pub(crate) mod radar_layout;
pub(crate) mod touch_layout;
mod toolbar;
pub(crate) mod tool_library;
pub use toolbar::{ToolbarKey, ToolbarPrefs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MapQuality {
    #[default]
    Auto,
    Performance,
    Full,
}

/// Animation preference families share the active pane's existing timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationSource { Radar, Mrms, Satellite, Forecasts }

impl AnimationSource {
    pub const ALL: [Self; 4] = [Self::Radar, Self::Mrms, Self::Satellite, Self::Forecasts];
    pub fn label(self) -> &'static str {
        match self { Self::Radar => "Radar", Self::Mrms => "MRMS", Self::Satellite => "Satellite", Self::Forecasts => "Forecasts" }
    }
}

pub(crate) const DEFAULT_PLAYBACK_HOLD_MS: u32 = 2_000;
pub(crate) const DEFAULT_GATE_DBZ: f32 = 16.0;
pub(crate) const DEFAULT_LIVE_LOOP_FRAMES: usize = 6;
pub(crate) const DEFAULT_RADAR_FPS: f32 = 10.0;
const DEFAULT_PLAYBACK_FPS: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceAnimationSpeeds {
    pub radar: f32,
    pub mrms: f32,
    pub satellite: f32,
    pub forecasts: f32,
}

impl Default for SourceAnimationSpeeds {
    fn default() -> Self {
        Self {
            radar: DEFAULT_RADAR_FPS,
            mrms: DEFAULT_PLAYBACK_FPS,
            satellite: DEFAULT_PLAYBACK_FPS,
            forecasts: DEFAULT_PLAYBACK_FPS,
        }
    }
}

impl SourceAnimationSpeeds {
    pub fn sanitize(speed: f32) -> f32 {
        if speed.is_finite() { speed.clamp(0.5, 20.0) } else { DEFAULT_PLAYBACK_FPS }
    }
    pub fn get(self, source: AnimationSource) -> f32 {
        Self::sanitize(match source { AnimationSource::Radar => self.radar, AnimationSource::Mrms => self.mrms, AnimationSource::Satellite => self.satellite, AnimationSource::Forecasts => self.forecasts })
    }
    pub fn set(&mut self, source: AnimationSource, speed: f32) {
        let slot = match source { AnimationSource::Radar => &mut self.radar, AnimationSource::Mrms => &mut self.mrms, AnimationSource::Satellite => &mut self.satellite, AnimationSource::Forecasts => &mut self.forecasts };
        *slot = Self::sanitize(speed);
    }
    /// Mixed sources have no single preference owner; retain the current shared speed.
    pub fn switch(&mut self, previous: Option<AnimationSource>, next: Option<AnimationSource>, speed: f32) -> f32 {
        if let Some(previous) = previous { self.set(previous, speed); }
        next.map_or_else(|| Self::sanitize(speed), |next| self.get(next))
    }
}

/// Data level for the lightweight viewer's live NEXRAD base products.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RadarDataLevel {
    #[default]
    Auto,
    LevelII,
    LevelIII,
}

impl RadarDataLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::LevelII => "Level II",
            Self::LevelIII => "Level III",
        }
    }
}

/// Which public Level II feed supplies the live radar pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RadarFeed {
    #[default]
    Automatic,
    ArchiveOnly,
    Iem,
}

impl RadarFeed {
    pub fn provider(self) -> wxdata::level2::Level2Provider {
        match self {
            Self::Iem => wxdata::level2::Level2Provider::Iem,
            Self::Automatic | Self::ArchiveOnly => wxdata::level2::Level2Provider::S3,
        }
    }
}

/// Priority dock proximity and storm-track display preferences. Map alerts and notifications remain independent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PriorityRules {
    pub minimum: u8,
    pub radii_mi: [f64; 4],
    pub track_age_min: u16,
    #[serde(default)]
    pub track_age_default_version: u8,
    pub track_error_nm: f32,
    pub track_horizon_min: u16,
    pub track_min_dbz: f32,
    /// Independent SCIT track components, matching the reference display controls.
    pub track_initial_point: bool,
    pub track_line: bool,
    pub track_cone: bool,
    pub track_time_points: bool,
    /// 0 = mph, 1 = km/h, 2 = kt.
    pub track_speed_unit: u8,
}
impl Default for PriorityRules {
    fn default() -> Self {
        Self { minimum: 0, radii_mi: [25.0, 75.0, 100.0, 150.0], track_age_min: 30,
            track_age_default_version: 1,
            track_error_nm: 5.0, track_horizon_min: 45, track_min_dbz: 50.0,
            track_initial_point: true, track_line: true, track_cone: false,
            track_time_points: true, track_speed_unit: 0 }
    }
}
impl PriorityRules {
    pub fn format_track_speed(&self, knots: f32) -> String {
        match self.track_speed_unit {
            1 => format!("{:.0} km/h", knots * 1.852),
            2 => format!("{knots:.0} kt"),
            _ => format!("{:.0} mph", knots * 1.150_78),
        }
    }

    fn migrate_track_age_default(&mut self) -> bool {
        if self.track_age_default_version != 0 {
            return false;
        }
        if self.track_age_min == 5 {
            self.track_age_min = 30;
        }
        self.track_age_default_version = 1;
        true
    }
}

/// egui theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[serde(alias = "Magma", alias = "Redline", alias = "AcidStorm")]
    Dark,
    #[serde(alias = "Glacier")]
    Light,
    System,
    #[serde(alias = "Ultraviolet", alias = "Bubblegum", alias = "Voltage")]
    Synthwave,
    #[serde(alias = "Riptide")]
    Aurora,
    HighContrast,
    Oled,
    #[default]
    Midnight,
    Pine,
    Plum,
    Ember,
}

impl Theme {
    /// All themes in menu order.
    pub const ALL: [Theme; 11] = [
        Theme::Midnight,
        Theme::Dark,
        Theme::Pine,
        Theme::Plum,
        Theme::Ember,
        Theme::Light,
        Theme::System,
        Theme::Synthwave,
        Theme::Aurora,
        Theme::HighContrast,
        Theme::Oled,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Theme::Dark => "Graphite Silver",
            Theme::Light => "Light",
            Theme::System => "System",
            Theme::Synthwave => "Synthwave",
            Theme::Aurora => "Aurora",
            Theme::HighContrast => "High contrast",
            Theme::Oled => "OLED black",
            Theme::Midnight => "Midnight",
            Theme::Pine => "Deep Pine",
            Theme::Plum => "Smoked Plum",
            Theme::Ember => "Warm Ember",
        }
    }
}

/// Alert sound choice. Most built-ins are synthesized; the deep chime is bundled audio.
/// `Custom` plays a user file (wav/mp3/ogg/flac).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub enum AlertSound {
    #[default]
    Chime,
    StormChime,
    Ding,
    Siren,
    Alarm,
    Pulse,
    /// The EAS/NWS Attention Signal: 853 Hz and 960 Hz together, the sound that precedes an
    /// emergency broadcast. Synthesized from the two published frequencies like every other
    /// built-in — no recording is bundled.
    Eas,
    Custom(String),
}

impl AlertSound {
    /// Bundled and synthesized choices for sound-picker combos.
    pub const BUILTINS: [AlertSound; 7] = [
        AlertSound::Chime,
        AlertSound::StormChime,
        AlertSound::Ding,
        AlertSound::Siren,
        AlertSound::Alarm,
        AlertSound::Pulse,
        AlertSound::Eas,
    ];

    /// Older profiles could assign the attention signal to scans and custom rules.
    pub(crate) fn non_warning(&self) -> &Self {
        if matches!(self, Self::Eas) { &Self::Chime } else { self }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AlertSound::Chime => "Chime",
            AlertSound::StormChime => "Deep chime",
            AlertSound::Ding => "Ding",
            AlertSound::Siren => "Siren",
            AlertSound::Alarm => "Alarm",
            AlertSound::Pulse => "Pulse",
            AlertSound::Eas => "EAS attention tone",
            AlertSound::Custom(_) => "Custom…",
        }
    }
}

fn default_custom_tile_max_z() -> u8 {
    19
}

fn default_volume() -> f32 {
    0.2
}

fn default_web_radar_memory_mib() -> usize {
    384
}

#[cfg(test)]
#[test]
fn browser_radar_memory_defaults_and_roundtrips() {
    let legacy = Settings::from_json_lossy("{}");
    assert_eq!(legacy.web_radar_memory_mib, 384);
    let saved = Settings { web_radar_memory_mib: 768, live_loop_frames: 21, live_loop_minutes: Some(30), ..Default::default() };
    let loaded = Settings::from_json_lossy(&serde_json::to_string(&saved).unwrap());
    assert_eq!(loaded.web_radar_memory_mib, 768);
    assert_eq!((loaded.live_loop_minutes, loaded.live_loop_frames), (Some(30), 21));
    let by_count = Settings { live_loop_minutes: None, ..saved };
    let loaded = Settings::from_json_lossy(&serde_json::to_string(&by_count).unwrap());
    assert_eq!((loaded.live_loop_minutes, loaded.live_loop_frames), (None, 21));
}

/// Where the desktop window was last time. Size only, not position: a saved position is wrong the
/// moment a monitor is unplugged or a laptop is docked, and a window that opens off-screen is a
/// worse bug than one that opens in the wrong place.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WindowGeom {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

pub(crate) fn default_compact_shortcuts() -> Vec<String> {
    vec![crate::render::FieldLayer::Mrms.stable_id().into(), "outlooks".into()]
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SiteMarker {
    #[default]
    Sweep,
    Beacon,
    Focus,
    Diamond,
}

/// Appearance of warning, watch and advisory polygons across all radar panes.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlertStyle {
    Keyline,
    Broadcast,
    Inlay,
    Index,
    Thread,
    Clock,
    Corners,
    Spotlight,
    Chalk,
    #[default]
    Veil,
    Halo,
}

impl AlertStyle {
    pub const DEFAULT_OPACITY_PCT: u8 = 100;
    pub const DEFAULT_FADE_ZOOM: f64 = 7.35;
    pub const FADE_ZOOM_RANGE: std::ops::RangeInclusive<f64> = 4.0..=16.0;

    pub const ALL: [Self; 11] = [
        Self::Keyline, Self::Broadcast, Self::Inlay, Self::Index, Self::Thread, Self::Clock,
        Self::Corners, Self::Spotlight, Self::Chalk, Self::Veil, Self::Halo,
    ];
}

/// Shared across saved places. Changing the artwork never edits alert distances.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceStyle {
    Classic,
    Halo,
    Pin,
    #[default]
    Tile,
    Minimal,
}

/// Source of the optional model layer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForecastModel {
    #[default]
    Hrrr,
    Rrfs,
    Gfs,
    Ecmwf,
    GefsMean,
    EpsMean,
}

/// Forecast fields selectable in Layers → Models.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelProduct {
    #[default]
    Reflectivity,
    Precipitation,
    Temperature,
}

/// Per-view preferences only. Data, timestamps and point selections stay transient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherLayerPrefs {
    pub models: bool,
    #[serde(alias = "temperature_model")]
    pub forecast_model: ForecastModel,
    pub model_product: ModelProduct,
    pub model_show_radar: bool,
    pub model_hour: u16,
    pub model_opacity: u8,
    pub rotation: bool,
    pub storm: bool,
    pub obs: bool,
    pub satellite: bool,
    pub tropical: bool,
    pub cameras: bool,
    pub plots: bool,
    pub obs_field: u8,
    pub band: u8,
    pub opacity: u8,
}

impl Default for WeatherLayerPrefs {
    fn default() -> Self {
        Self {
            models: false,
            forecast_model: ForecastModel::Hrrr,
            model_product: ModelProduct::Reflectivity,
            model_show_radar: false,
            model_hour: 6,
            model_opacity: 80,
            rotation: false,
            storm: false,
            obs: false,
            satellite: false,
            tropical: false,
            cameras: false,
            plots: false,
            obs_field: 0,
            band: 13,
            opacity: 40,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum DualPolMask {
    #[default]
    Off,
    Valid,
    MatchRain,
    Minimum(i16),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Default/home radar site (ICAO id).
    pub default_site: String,
    /// Seconds between live-update polls for the newest volume.
    pub poll_interval_secs: u64,
    /// Manual fallback when the low-latency chunk feed is unreliable.
    pub radar_feed: RadarFeed,
    pub radar_data_level: RadarDataLevel,
    pub theme: Theme,
    // Retired desktop layouts load as Sweep (Inset) without resetting the profile.
    #[cfg_attr(feature = "lightweight-viewer", serde(skip_deserializing))]
    pub layout: crate::workspace_style::Layout,
    /// A narrow window uses this choice without replacing the desktop workspace.
    #[serde(default)]
    pub phone_layout: crate::workspace_style::PhoneLayout,
    /// Opt into the phone interface even when the window fits a desktop layout.
    #[serde(default)]
    pub phone_on_desktop: bool,
    /// Arc can mirror its shortcut wheel for the left thumb.
    #[serde(default)]
    pub phone_left_handed: bool,
    /// An empty list uses the selected phone layout's original shortcuts.
    #[serde(default)]
    pub phone_shortcuts: Vec<String>,
    #[serde(default, deserialize_with = "touch_layout::Profiles::read", skip_serializing_if = "touch_layout::Profiles::empty")]
    pub(crate) touch_layout: touch_layout::Profiles,
    pub colorway: crate::workspace_style::Colorway,
    pub toolbar: ToolbarPrefs,
    #[serde(default, deserialize_with = "radar_layout::Profiles::read", skip_serializing_if = "radar_layout::Profiles::is_empty")]
    pub(crate) radar_layout: radar_layout::Profiles,
    /// Desktop Radar Zeta layout; compact phone layouts use their responsive UI.
    pub radar_workspace: bool,
    /// Show TDWR station markers. Does not disable the selected station or its radar feed.
    #[serde(default = "default_true")]
    pub show_tdwr_sites: bool,
    /// Appearance of the selected station in the lightweight viewer.
    pub site_marker: SiteMarker,
    pub alert_style: AlertStyle,
    /// Polygon fill only. Outlines, labels, filters and saved-place notifications stay independent.
    pub alert_opacity_pct: u8,
    /// End of the one-level fade, in continuous map zoom units.
    pub alert_fade_zoom: f64,
    /// Display cutoffs only. None disables filtering without changing the palette.
    pub gate_filter_dbz: Option<f32>,
    pub national_gate_dbz: Option<f32>,
    pub place_style: PlaceStyle,
    /// Time marks on live severe warnings. Zero hides the projection.
    pub warning_track_minutes: u16,
    #[serde(default)]
    pub map_details: crate::basemap_style::MapDetailSettings,
    /// Local radar, National Overview, Analysis.
    pub weather_layers: [WeatherLayerPrefs; 3],
    /// Pause radar playback while the map is being dragged or zoomed.
    pub pause_while_panning: bool,
    /// Saved playback rates applied when the workspace changes source family.
    #[serde(default)]
    pub source_animation_speeds: SourceAnimationSpeeds,
    /// Minimum time to show the last available frame before wrapping.
    pub playback_hold_ms: u32,
    /// UI density (spacing/type token table). Comfortable by default; Compact restores the
    /// pre-0.12 pro-dense desktop metrics.
    pub density: Density,
    /// User accent override as RGB. `None` keeps the theme's own accent.
    pub accent: Option<[u8; 3]>,
    /// Hold every animation at its endpoint. The app also sets this for itself when frames get
    /// slow; this flag is only the user's half of that.
    #[serde(default)]
    pub reduce_motion: bool,
    /// Starred radar sites shown in the toolbox presets dropdown.
    pub presets: Vec<String>,
    /// Most recently selected radars, newest first (at most twelve).
    pub recent_sites: Vec<String>,
    /// Per-moment color-table override: moment short name (`REF`, `VEL`, …) -> `.pal` path.
    /// A missing key uses the built-in default table.
    pub palettes: BTreeMap<String, String>,
    /// File name -> file content, for platforms with nowhere to put a file. A browser hands an
    /// imported `.pal` over as bytes and there is no path that would survive the next reload, so
    /// the content rides along in the settings — which already persist, and already export with
    /// the settings bundle. Empty everywhere else.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub web_files: BTreeMap<String, String>,
    #[cfg(target_arch = "wasm32")]
    #[serde(skip)]
    browser_gis: BTreeMap<String, (String, std::sync::Arc<str>)>,
    /// Velocity/spectrum-width display unit (internal data stays m/s).
    pub velocity_unit: VelocityUnit,
    /// Temperature display unit for the surface station plots (internal data stays Celsius).
    #[serde(default)]
    pub temp_unit: TempUnit,
    /// Whether radar timestamps read in the site's local time or in UTC.
    #[serde(default)]
    pub time_display: TimeDisplay,
    /// Analysis beam height reference; ARL preserves the existing numeric readout.
    pub beam_height_msl: bool,
    pub beam_height_meters: bool,
    /// Optional global override for cross-source valid-time matching. `None` uses product policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment_tolerance_minutes: Option<u16>,
    /// UI text/widget zoom factor (egui `zoom_factor`); also captures Ctrl+= / Ctrl+- / Ctrl+0.
    pub ui_scale: f32,
    /// User-added GRLevelX placefile overlays.
    pub placefiles: Vec<PlacefileConfig>,
    /// User-placed location markers.
    pub markers: Vec<Marker>,
    /// Personal in-app forecast reminders, independent of official warnings.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub forecast_reminders: std::collections::BTreeMap<String, crate::ui::forecast_window::Reminder>,
    /// Recolour reflectivity by the MRMS surface precipitation type: blue where it is falling
    /// as snow, pink where it is freezing rain or sleet.
    #[serde(default)]
    pub precip_tint: bool,
    pub dual_pol_mask: DualPolMask,
    /// Unfold aliased Doppler velocity (region-based dealiasing) when displaying VEL.
    #[serde(default)]
    pub dealias_velocity: bool,
    /// Show every gate in a NEXRAD sweep. Off clips display to the standard 230 km radius.
    #[serde(default = "default_true")]
    pub full_coverage_radar: bool,
    /// Mapbox access token (enables the Mapbox raster basemap styles). Held locally only.
    #[serde(default)]
    pub mapbox_key: String,
    /// MapTiler API key (enables the MapTiler raster basemap styles). Held locally only.
    #[serde(default)]
    pub maptiler_key: String,
    /// `{z}/{x}/{y}` tile URL template for the "Custom (XYZ URL)" basemap. Validated at the
    /// settings boundary — see [`crate::tiles::valid_xyz_template`] — and desktop/Android only.
    #[serde(default)]
    pub custom_tile_url: String,
    /// Max zoom the custom tile source serves. Deeper views stretch the deepest tile that loaded.
    #[serde(default = "default_custom_tile_max_z")]
    pub custom_tile_max_z: u8,
    /// Attribution line to paint for the custom tile source.
    #[serde(default)]
    pub custom_tile_attribution: String,
    /// WeatherFlow Tempest personal access token — adds your Tempest stations to the live station
    /// cards. Held locally only, same as the basemap keys.
    #[serde(default)]
    pub tempest_token: String,
    /// Weather Underground API key — adds nearby PWS stations to the live station cards.
    #[serde(default)]
    pub wu_key: String,
    /// Synoptic Data token — adds the mesonets (state, university, DOT) to the station cards.
    /// Held locally only, and never sent through the web build's proxy.
    #[serde(default)]
    pub synoptic_token: String,
    /// AirNow API key — turns on the AQI station layer. Held locally, same as the other keys.
    #[serde(default)]
    pub airnow_key: String,
    /// Per-field-layer opacity 0..1 (Layer Manager sliders). A missing entry means fully opaque.
    #[serde(default)]
    pub field_opacity: std::collections::HashMap<crate::render::FieldLayer, f32>,
    /// Windy API key — adds the Windy webcam network to the keyless FAA cameras, which is what
    /// gives the layer any coverage outside the United States. Held locally, same as the rest.
    #[serde(default)]
    pub windy_key: String,
    /// Optional personal YouTube Data API key for explicit live-video status checks.
    #[serde(default)]
    pub youtube_key: String,
    /// A ground field mill publishing JSON (`{"time":…, "kv_per_m":…}`, or an array of those).
    /// When set, the station cards chart real kV/m instead of NOAA's ionospheric model.
    #[serde(default)]
    pub field_mill_url: String,
    /// Saved startup view (radar site + camera). `None` = open on `default_site`.
    #[serde(default)]
    pub start_view: Option<StartView>,
    /// Where the app was looking when it last closed, written on exit only while no explicit
    /// `start_view` is set. Kept apart from `start_view` so "save this view" stays a deliberate
    /// choice you can clear, rather than something the first quit freezes forever.
    #[serde(default)]
    pub last_view: Option<StartView>,
    /// Google OAuth client id + secret for settings sync (see `docs/sync.md`). You create the
    /// client; there is no shipped default, so an open-source binary carries nobody's quota.
    #[serde(default)]
    pub sync_client_id: String,
    #[serde(default)]
    pub sync_client_secret: String,
    /// Sync settings through your Google Drive app folder once signed in.
    #[serde(default)]
    pub sync_enabled: bool,
    /// Share your GPS position with other HookEcho instances (LAN broadcast, and the relay below
    /// when one is set). Off by default: your live position is not shared without asking.
    #[serde(default)]
    pub share_position: bool,
    /// The name other instances label your dot with. Empty = "me".
    #[serde(default)]
    pub share_name: String,
    /// Optional HTTP endpoint that relays positions when the devices aren't on one network
    /// (`POST` a peer, `GET` the list). Empty = LAN only. You host it; it sees your position.
    #[serde(default)]
    pub share_relay: String,
    /// A live-stream URL broadcast alongside your shared position, so chase partners can watch
    /// your feed from your dot. Empty = share position only.
    #[serde(default)]
    pub share_video_url: String,
    /// Averaging window for the MRMS cloud-to-ground strike-density layer, in minutes
    /// (1/5/15/30). Short windows show where lightning is right now; long ones show the storm's
    /// track.
    #[serde(default = "default_lightning_minutes")]
    pub lightning_minutes: u16,
    /// Also poll GOES-West (GOES-18) for GLM lightning, not only GOES-East. Costs one extra S3
    /// listing per 20-second cycle and covers the Pacific and the west coast.
    #[serde(default)]
    pub glm_goes_west: bool,
    /// Native ABI sector used by satellite field layers.
    #[serde(default)]
    pub abi_scene: wxdata::abi::Scene,
    /// How far from the active radar to draw Spotter Network dots, in km. 0 = no limit (the whole
    /// CONUS feed). Default 230 km, roughly the radar's own useful range.
    #[serde(default = "default_spotter_range_km")]
    pub spotter_range_km: f64,
    /// Maximum age of Spotter Network reports in minutes. 0 keeps the whole feed.
    /// Missing from older settings files means no age filter, preserving existing behavior.
    #[serde(default)]
    pub spotter_max_age_minutes: u16,
    /// Play an audible chime when a new NWS warning appears.
    #[serde(default = "default_true")]
    pub alert_sound: bool,
    /// Interpolate radar gates (and the color lookup) instead of drawing hard gate squares.
    #[serde(default = "default_true")]
    pub smooth_radar: bool,
    /// ntfy.sh topic for push notifications when a warning covers a saved location (empty = off).
    #[serde(default)]
    pub ntfy_topic: String,
    /// Discord incoming-webhook URL for alert delivery (empty = off). A user secret: it lives in
    /// settings.json only and is never committed.
    #[serde(default)]
    pub discord_webhook: String,
    /// Slack incoming-webhook URL for alert delivery (empty = off). User secret, as above.
    #[serde(default)]
    pub slack_webhook: String,
    /// Matrix homeserver base URL, e.g. `https://matrix.org` (empty = off).
    #[serde(default)]
    pub matrix_homeserver: String,
    /// Matrix room ID to post alerts into, e.g. `!abc:matrix.org`.
    #[serde(default)]
    pub matrix_room: String,
    /// Matrix access token. User secret, as above.
    #[serde(default)]
    pub matrix_token: String,
    /// MQTT broker hostname for publishing alerts and status (empty = off).
    #[serde(default)]
    pub mqtt_host: String,
    /// Broker port. 1883 is the plain default, 8883 the TLS one.
    #[serde(default = "default_mqtt_port")]
    pub mqtt_port: u16,
    /// TLS defaults on for new profiles. Preserve older explicitly saved choices.
    #[serde(default)]
    pub mqtt_tls: bool,
    /// Broker username (empty = anonymous).
    #[serde(default)]
    pub mqtt_user: String,
    /// Broker password. A user secret: settings.json only, never committed.
    #[serde(default)]
    pub mqtt_pass: String,
    /// Topic prefix everything is published under, e.g. `home/weather`.
    #[serde(default = "default_mqtt_prefix")]
    pub mqtt_prefix: String,
    /// Topic the broker republishes lightning strikes on, e.g. `blitzortung/1.1/#`. Empty is off.
    ///
    /// The app never talks to a strike network itself — Blitzortung's terms ask third-party apps
    /// to run their own relay rather than point clients at theirs, and this is the subscriber end
    /// of that arrangement (see `scripts/strikes-relay/`).
    #[serde(default)]
    pub strikes_topic: String,
    /// Publish retained Home Assistant discovery configs so it creates the device by itself.
    ///
    /// Off by default, and deliberately: retained config topics on a broker that is not running
    /// Home Assistant are litter somebody else has to clear up.
    #[serde(default)]
    pub mqtt_discovery: bool,
    /// Publish retained desktop warning state for the saved Home marker.
    #[serde(default)]
    pub mqtt_local_warnings: bool,
    /// Fetch terrain at z12 (~40 m/px) instead of z10. Sixteen times the tiles, so it is off by
    /// default and meant for chase packs you download deliberately.
    #[serde(default)]
    pub pack_hires_dem: bool,
    /// Include vector street tiles in a chase pack even when the active basemap is raster. Streets
    /// are what a chase pack is for; the raster imagery alone leaves you without road names.
    #[serde(default = "default_true")]
    pub pack_include_vector: bool,
    /// Include satellite imagery in a chase pack even when the active basemap is vector. The
    /// mirror of `pack_include_vector`: a road map offline is no help for spotting a wall cloud
    /// against terrain you have never seen.
    #[serde(default)]
    pub pack_include_satellite: bool,
    /// User-drawn zones that alert when an NWS warning polygon intersects them. The Android
    /// background service reads this file too, so the name is load-bearing across the boundary.
    #[serde(default)]
    pub alert_polygons: Vec<AlertPolygon>,
    /// User-written alert rules (see [`AlertRule`]). Empty by default: the five built-in alerts
    /// are what the app fires on until somebody says otherwise.
    #[serde(default)]
    pub alert_rules: Vec<AlertRule>,
    /// External-process plugins that emit placefiles (desktop only). Off by default and empty:
    /// each entry is a command the user chose to run.
    #[serde(default)]
    pub plugins: Vec<PluginConfig>,
    /// Android only: run a foreground service that watches `markers` for NWS alerts and posts a
    /// notification, so warnings arrive with the app closed. Opt-in — it costs a permanent
    /// notification and some battery. The switch itself reaches Kotlin over JNI
    /// (`platform::set_background_alerts`), not through this file; what the service reads here is
    /// `markers` and `alert_polygons`, so those names are load-bearing across the boundary.
    #[serde(default)]
    pub background_alerts: bool,
    /// Android only: warning notifications use dedicated vibration channels instead of audio.
    #[serde(default)]
    pub android_vibration_only: bool,
    /// Keep running in the background (hide to tray) instead of quitting when the window closes.
    #[serde(default)]
    pub close_to_tray: bool,
    /// User-saved view bookmarks (time-machine library, alongside the curated events).
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    /// Anthropic API key for the optional plain-language storm digest (held locally only; empty
    /// = digest uses the built-in templated summary instead of Claude).
    #[serde(default)]
    pub anthropic_key: String,
    /// Chime + push when cloud-to-ground lightning strikes within ~15 km of a saved location.
    #[serde(default)]
    pub lightning_alarm: bool,
    /// Read new warnings aloud after the alert tone.
    ///
    /// On by default. The tone says a warning exists and nothing else: not which counties, not
    /// which towns are in the path, not whether it is coming at you, not what to do. Someone
    /// driving cannot read the banner that carries all of that.
    #[serde(default = "default_true")]
    pub speak_warnings: bool,
    /// Path to a Piper binary, or blank to look on `PATH`. Piper is a local neural voice; when it
    /// and a voice model are both present, spoken warnings use it.
    #[serde(default)]
    pub piper_path: String,
    /// Path to a Piper `.onnx` voice model. Blank turns Piper off — an engine with no model has
    /// nothing to say. Never committed: it is a ~60 MB download or a file the user already has.
    #[serde(default)]
    pub piper_voice: String,
    /// Which curated voice the picker has selected for download. Only the picker reads it;
    /// `piper_voice` above is still what actually speaks.
    #[serde(default)]
    pub piper_download_voice: String,
    /// While chase mode is on, speak the nearest storm's bearing and distance as it changes.
    #[serde(default)]
    pub speak_position: bool,
    /// Alert when radar echo is heading for a saved location.
    #[serde(default)]
    pub rain_alerts: bool,
    /// Sound for the rain-arrival alert.
    #[serde(default)]
    pub rain_sound: AlertSound,
    /// One-time hints already shown, by id. A hint is a sentence somebody needs once: showing it
    /// twice is nagging, and the only way to know is to remember. Ids, not text, so rewording a
    /// hint doesn't bring it back for everyone who already read it.
    #[serde(default)]
    pub hints_seen: Vec<String>,
    /// This browser profile or local installation completed or skipped the first-run guide.
    #[serde(default)]
    pub setup_done: bool,
    /// Next unfinished radar exercise on this device, independent of welcome dismissal.
    #[serde(default)]
    pub radar_lesson: String,
    /// Post alerts to the platform's own notification centre, so they arrive with the window
    /// behind something else. Ignored on Android, where the alert service posts its own.
    #[serde(default)]
    pub desktop_notify: bool,
    /// Battery saver: relax every cadence the app controls — the idle repaint clock, the volume
    /// poll, the widget snapshot, and the background alert alarm on Android. Warnings still
    /// arrive; they arrive on a slower schedule. Off by default, because a weather app that
    /// quietly polls less often than it says it does is the wrong kind of surprise.
    #[serde(default)]
    pub battery_saver: bool,
    /// Record a breadcrumb track of the session's GPS fixes, exportable as GPX. Off by default:
    /// where you drove is yours, and nothing records it unless you say so. The track lives in
    /// memory only until you save it.
    #[serde(default)]
    pub chase_log: bool,
    /// User-configured OSRM base URL. Empty keeps road routing disabled.
    #[serde(default)]
    pub route_endpoint: String,
    /// Attach a picture of the radar to the ntfy push when a warning fires. Desktop only: the
    /// Android background service has no GPU surface to render from, and says so in the UI.
    #[serde(default)]
    pub ntfy_snapshot: bool,
    /// Watch wherever you are, not only the places you saved: while a GPS fix is coming in it
    /// joins the marker list for the proximity alerts (lightning, rotation), under the name
    /// "my location". Nothing is written to the saved markers and nothing is shared.
    #[serde(default)]
    pub alert_follow_gps: bool,
    /// Connect to the local gpsd at launch and stay in chase mode. The Chase tab's connect
    /// button was never remembered, so a laptop with a receiver on the dash had to be clicked
    /// back into following itself every start. Desktop only: Android and the web ask for a
    /// permission instead, and launch is the wrong moment to ask.
    #[serde(default)]
    pub gps_autoconnect: bool,
    /// Quiet hours: between `quiet_start_hour` and `quiet_end_hour` (local, 24h), alert sounds
    /// and pushes are held back. Escalated warnings — Tornado Emergency, PDS, destructive — go
    /// through anyway: the whole point of the tier is that it is worth waking up for.
    #[serde(default)]
    pub quiet_hours: bool,
    #[serde(default = "default_quiet_start")]
    pub quiet_start_hour: u32,
    #[serde(default = "default_quiet_end")]
    pub quiet_end_hour: u32,
    /// Lowest NWS escalation tier (see `wxdata::alerts::escalation`) allowed to push and sound.
    /// 0 lets everything through, which is the default.
    #[serde(default)]
    pub alert_min_escalation: u8,
    #[serde(default)]
    pub priority_rules: PriorityRules,
    /// Optional floating warning summary; map alerts and notifications are independent.
    #[serde(default)]
    pub show_warning_summary: bool,
    /// Optional alert products explicitly enabled by the user; absent in older installs = off.
    #[serde(default)]
    pub optional_alert_events: Vec<String>,
    /// Alerts inside `alert_rollup_window_min` before pushes collapse into one rolling summary.
    /// 0 turns the rollup off. Escalated alerts always push as themselves.
    #[serde(default = "default_alert_rollup_threshold")]
    pub alert_rollup_threshold: usize,
    /// Window the rollup threshold counts over, in minutes.
    #[serde(default = "default_alert_rollup_window_min")]
    pub alert_rollup_window_min: u64,
    /// Chime when a new radar volume lands on the live pane in view.
    #[serde(default)]
    pub scan_chime: bool,
    /// Sound for the new-scan chime. Ding by default — a scan every four minutes should be a tap
    /// on the shoulder, not a warning tone.
    #[serde(default = "default_scan_sound")]
    pub scan_sound: AlertSound,
    /// Sound for a new warning within a saved place's watch radius.
    #[serde(default = "default_warning_sound")]
    pub warn_sound: AlertSound,
    /// Sound for new tornado and severe thunderstorm warnings below the emergency tier.
    #[serde(default = "default_warning_sound")]
    pub storm_warn_sound: AlertSound,
    /// Sound played on tornado-debris-signature detection.
    #[serde(default)]
    pub tds_sound: AlertSound,
    /// Sound played when a rotation couplet is detected (defaults to Siren — distinct from TDS).
    #[serde(default = "default_rotation_sound")]
    pub rotation_sound: AlertSound,
    /// Sound played on the lightning proximity alarm.
    #[serde(default)]
    pub lightning_sound: AlertSound,
    /// Sound played when an escalated (Tornado Emergency / PDS / destructive) warning appears.
    #[serde(default = "default_warning_sound")]
    pub emergency_sound: AlertSound,
    /// Playback volume for all alert sounds (0.0..=1.0).
    #[serde(default = "default_volume")]
    pub alert_volume: f32,
    /// Number of newest volumes the live loop cycles over when playing.
    pub live_loop_frames: usize,
    /// If selected, measure the live window in weather minutes before applying the frame budget.
    pub live_loop_minutes: Option<u16>,
    /// Browser encoded radar payload budget; runtime clamps imported values to 192–768 MiB.
    #[serde(default = "default_web_radar_memory_mib")]
    pub web_radar_memory_mib: usize,
    /// Persisted basemap style slug for startup (empty = the pane default, [`crate::tiles::BasemapStyle::default`]).
    #[serde(default)]
    pub basemap: String,
    /// Overlay toggles that were on when the app last ran, by name (see `OverlayToggle::slug`).
    /// Names rather than the enum on purpose: a name this build doesn't know is skipped, where an
    /// unknown enum variant would fail the parse and reset every other setting with it.
    ///
    /// `None` means no run has recorded its layers yet — a fresh install, or a file written before
    /// this key existed — and the app's built-in defaults stand. An empty list is a different
    /// statement: someone turned everything off, and it has to survive a restart.
    #[serde(default)]
    pub overlays_on: Option<Vec<String>>,
    /// Desktop window size in logical points, and whether it was maximized, as of the last run.
    /// `None` on a first run, where the built-in 1280x800 stands.
    ///
    /// Kept here rather than turning on eframe's `persistence` feature: that pulls in a whole
    /// key-value store and its serialization to remember two floats and a bool that this file is
    /// already being written for.
    #[serde(default)]
    pub window: Option<WindowGeom>,
    /// Saved pane layouts (see `crate::workspace`), applied from the command palette. Distinct
    /// from `presets`, which is the starred-radar-site list.
    #[serde(default)]
    pub workspaces: Vec<crate::workspace::Workspace>,
    /// Whether the starter workspaces have been offered. Seeding on "the list is empty" alone
    /// would resurrect them every time someone deleted the last one, which is the opposite of
    /// what deleting the last one means.
    #[serde(default)]
    pub seeded_workspaces: bool,
    /// NOAA Weather Radio relays to listen to. Empty by default on purpose: NOAA runs no streams of
    /// its own, so every URL here is a third-party relay someone runs for their own county, and
    /// shipping a guessed list would mostly ship dead links. Add the one for your area.
    #[serde(default)]
    pub nwr_streams: Vec<NwrStream>,
    /// Silence every alert sound and spoken warning at once, without touching the per-feature
    /// sound choices — the "I'm in a meeting" switch.
    #[serde(default)]
    pub mute_alerts: bool,
    /// User keyboard bindings. Empty means "never edited" and the app uses
    /// [`crate::hotkeys::defaults`]; the Hotkeys settings tab materializes the whole table on the
    /// first edit, so a later change to the defaults doesn't silently rewrite someone's keys.
    #[serde(default)]
    pub(crate) keybinds: Vec<crate::hotkeys::Binding>,
    /// mPING API key (free, from mping.ou.edu) — enables the crowd precipitation-type reports.
    /// Held locally only, same as the other keys.
    #[serde(default)]
    pub mping_key: String,
    /// Reflectivity threshold (dBZ) defining the derived echo-top height. 18.5 matches the NWS
    /// Enhanced Echo Tops product; raise it to track the core rather than the anvil.
    #[serde(default = "default_etop_dbz")]
    pub etop_dbz: f32,
    /// Caption saved and copied images with site, product, valid time and source. On by default:
    /// a radar picture that leaves the app without those four things cannot be checked by whoever
    /// receives it.
    #[serde(default = "default_true")]
    pub share_card: bool,
    #[serde(default = "default_broadcast_margin")]
    pub broadcast_safe_margin: u16,
    #[serde(default = "default_true")]
    pub broadcast_clock_source: bool,
    #[serde(default)]
    pub broadcast_warning_crawl: bool,
    #[serde(default)]
    pub broadcast_branding: String,
    /// Registry labels in the order the user dragged them, across every category. Labels not in
    /// here keep their registry order behind the ones that are — so a reorder never hides a row,
    /// and a renamed action just falls back to its default place.
    #[serde(default)]
    pub layer_order: Vec<String>,
    /// Most recently raised grids, back to front within their radar band.
    #[serde(default)]
    pub grid_order: Vec<String>,
    /// Starred registry products, persisted by stable field ID rather than display label.
    #[serde(default)]
    pub favorite_fields: Vec<String>,
    /// Ordered action IDs shown in the compact radar toolbar. Unknown IDs are ignored.
    #[serde(default = "default_compact_shortcuts")]
    pub(crate) compact_shortcuts: Vec<String>,
    /// Most recently enabled registry products, newest first and bounded by the action path.
    #[serde(default)]
    pub recent_fields: Vec<String>,
    /// Portable analyst-defined radar products. Settings export and sync carry these definitions.
    #[serde(default)]
    pub radar_products: Vec<wxdata::product_dsl::ProductDefinition>,
    /// Thresholds the signature detectors fire at (see [`DetectorTuning`]).
    #[serde(default)]
    pub detectors: DetectorTuning,
    /// Bearer token `--serve` requires on every request; empty leaves the server open, which is
    /// what loopback-only has always been. A user secret: settings.json only, never committed,
    /// and device-local so it does not travel to machines that are not this server.
    #[serde(default)]
    pub serve_token: String,
    /// Pushes quiet hours held back, kept across a restart so the catch-up summary still arrives
    /// when the window ends. Device-local (see `cloud::DEVICE_LOCAL`): they are owed to whoever
    /// is at this machine.
    #[serde(default)]
    pub quiet_pending: Vec<(String, String)>,
    /// Cap for the on-disk radar-volume cache, in MB. 0 = the platform default (2 GB desktop,
    /// 300 MB Android). Applied by the startup sweep, so a change takes effect next launch.
    #[serde(default)]
    pub volume_cache_mb: u32,
    /// Requested cap for each map cache, bounded to half the combined 250 MB ceiling.
    #[serde(default)]
    pub tile_disk_cache_mb: u32,
    #[serde(default)]
    pub map_quality: MapQuality,
    #[serde(default)]
    pub appearance_presets: BTreeMap<String, crate::radar_appearance::AppearancePreset>,
    #[serde(default = "default_linked_time_limit_seconds")]
    pub linked_time_limit_seconds: Option<u32>,
    #[serde(default)]
    pub link_satellite_times: bool,
}

impl Settings {
    pub fn effective_poll_interval_secs(&self, metered: bool) -> u64 {
        self.poll_interval_secs.saturating_mul(if metered { 2 } else { 1 })
            .saturating_mul(if self.battery_saver { 2 } else { 1 })
    }
    pub fn beam_height_label(&self, above_radar_ft: f64, antenna_msl_m: Option<f64>) -> String {
        let mut meters = above_radar_ft / 3280.84 * 1000.0;
        let reference = if self.beam_height_msl {
            let Some(altitude) = antenna_msl_m.filter(|v| v.is_finite()) else {
                return "unavailable MSL".into();
            };
            meters += altitude;
            "MSL"
        } else { "ARL" };
        if self.beam_height_meters {
            format!("{meters:.0} m {reference}")
        } else {
            format!("{:.0} ft {reference}", meters * 3.28084)
        }
    }
}

/// Where the dual-pol signature detectors and the GLM flash-extent grid draw their lines.
///
/// Every one of these was a constant, which is fine until you point the app at a radar whose
/// calibration or season disagrees: a ZDR floor that is right in May over Oklahoma is noise in
/// December over Buffalo. The defaults are the values the detectors shipped with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectorTuning {
    /// Reflectivity (dBZ) a core must reach before a hail spike behind it is looked for.
    pub tbss_core_dbz: f32,
    /// Differential reflectivity (dB) a gate must reach to count toward a ZDR column.
    pub zdr_min_db: f32,
    /// How far a column must extend above the freezing level (km) to be reported.
    pub zdr_min_depth_km: f64,
    /// GLM flash-extent density grid cell size, in degrees (~5 km at the default).
    pub glm_fed_cell_deg: f64,
    /// How far back the flash-extent density grid counts, in minutes.
    pub glm_fed_window_min: i64,
}

impl Default for DetectorTuning {
    fn default() -> Self {
        Self {
            tbss_core_dbz: 60.0,
            zdr_min_db: 1.0,
            zdr_min_depth_km: 1.0,
            glm_fed_cell_deg: 0.05,
            glm_fed_window_min: 15,
        }
    }
}

impl Settings {
    pub(crate) fn gate_filter(&self, national: bool) -> Option<f32> {
        let value = if national { self.national_gate_dbz } else { self.gate_filter_dbz };
        let (min, max) = Moment::Reflectivity.value_range();
        match value {
            Some(dbz) if !(min..=max).contains(&dbz) => (!national).then_some(DEFAULT_GATE_DBZ),
            _ => value,
        }
    }

    pub(crate) fn alert_fade_zoom(&self) -> f64 {
        if AlertStyle::FADE_ZOOM_RANGE.contains(&self.alert_fade_zoom) {
            self.alert_fade_zoom
        } else {
            AlertStyle::DEFAULT_FADE_ZOOM
        }
    }

    pub(crate) fn warning_horizon(&self) -> u16 {
        match self.warning_track_minutes {
            value @ (0 | 15 | 30 | 45) => value,
            _ => 45,
        }
    }

    /// Marker visibility only; site discovery, selection and radar fetching keep their full catalog.
    pub(crate) fn radar_site_marker_visible(&self, network: wxdata::sites::Network) -> bool {
        self.show_tdwr_sites || network != wxdata::sites::Network::Tdwr
    }

    pub fn record_recent_field(&mut self, id: &str) {
        self.recent_fields.retain(|saved| saved != id);
        self.recent_fields.insert(0, id.to_string());
        self.recent_fields.truncate(8);
    }

    pub fn toggle_favorite_field(&mut self, id: &str) {
        if let Some(index) = self.favorite_fields.iter().position(|saved| saved == id) {
            self.favorite_fields.remove(index);
        } else {
            self.favorite_fields.push(id.to_string());
        }
    }

    /// Timezone to render `site`'s timestamps in — `None` means "show Zulu", either because the
    /// user picked UTC or because the site has no known zone.
    pub fn tz_for(&self, site: Option<&str>) -> Option<wxdata::tz::Tz> {
        match self.time_display {
            TimeDisplay::Utc => None,
            TimeDisplay::SiteLocal => site.and_then(wxdata::tz::site_tz),
        }
    }
}

/// A saved view: site + camera, and (for archive views) the UTC instant to seek to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub site: String,
    /// Camera center in web-mercator world space `[0,1]²`.
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
    /// UTC time to seek to (Unix seconds); `None` = live/head.
    #[serde(default)]
    pub time_secs: Option<i64>,
    /// Replay window around `time_secs`, in minutes. `0` (and any bookmark written before this
    /// existed) means a still: jump there and stop.
    #[serde(default)]
    pub span_min: u16,
}

fn default_quiet_start() -> u32 {
    22
}

pub fn default_alert_rollup_threshold() -> usize {
    5
}
pub fn default_alert_rollup_window_min() -> u64 {
    10
}
fn default_quiet_end() -> u32 {
    7
}

fn default_scan_sound() -> AlertSound {
    AlertSound::Ding
}

fn default_true() -> bool {
    true
}

fn default_linked_time_limit_seconds() -> Option<u32> {
    Some(120)
}

fn default_etop_dbz() -> f32 {
    18.5
}

fn default_rotation_sound() -> AlertSound {
    AlertSound::Siren
}

fn default_warning_sound() -> AlertSound {
    AlertSound::Eas
}

/// A portable settings export: the full settings plus inlined `.pal` contents (by moment short
/// name), so palette overrides survive moving to a machine where the original paths don't exist.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SettingsBundle {
    pub settings: Settings,
    #[serde(default)]
    pub palette_files: BTreeMap<String, String>,
}

/// A remembered startup camera: which site to load and where the map sits (world coords).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartView {
    pub site: String,
    /// Camera center in web-mercator world space `[0,1]²`.
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// One external-process plugin: a command that prints a placefile on stdout.
///
/// `refresh_secs` is the app's cadence, not the placefile's own `RefreshSeconds` — a plugin that
/// samples something live wants to be asked again on a schedule the user controls.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default = "default_plugin_refresh")]
    pub refresh_secs: u32,
    pub enabled: bool,
    #[serde(default)]
    pub manifest: PluginManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginManifest {
    #[serde(default = "default_plugin_version")]
    pub version: String,
    #[serde(default = "default_plugin_api")]
    pub api_version: u16,
    #[serde(default = "default_plugin_capabilities")]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub input_products: Vec<String>,
    #[serde(default = "default_plugin_outputs")]
    pub output_products: Vec<String>,
    #[serde(default)]
    pub config_schema: Option<serde_json::Value>,
}

impl Default for PluginManifest {
    fn default() -> Self {
        Self {
            version: default_plugin_version(),
            api_version: default_plugin_api(),
            capabilities: default_plugin_capabilities(),
            input_products: Vec::new(),
            output_products: default_plugin_outputs(),
            config_schema: None,
        }
    }
}

fn default_plugin_version() -> String {
    "0.1.0".into()
}
fn default_plugin_api() -> u16 {
    1
}
fn default_plugin_capabilities() -> Vec<String> {
    vec!["placefile-output".into()]
}
fn default_plugin_outputs() -> Vec<String> {
    vec!["vector-features".into()]
}

fn default_broadcast_margin() -> u16 {
    32
}

fn default_plugin_refresh() -> u32 {
    60
}

/// One NOAA Weather Radio relay the user has added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NwrStream {
    /// What to call it in the picker, e.g. "KEC55 Norman".
    pub name: String,
    /// A streaming audio URL (Icecast-style MP3).
    pub url: String,
}

/// A configured placefile overlay (URL + on/off + opacity), persisted across sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacefileConfig {
    pub url: String,
    pub enabled: bool,
    /// Draw opacity 0..=1, set in the Layer Manager.
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub gis_label_field: Option<String>,
    #[serde(default)]
    pub gis_color_field: Option<String>,
    #[serde(default)]
    pub gis_valid_start_field: Option<String>,
    #[serde(default)]
    pub gis_valid_end_field: Option<String>,
}

fn default_opacity() -> f32 {
    1.0
}

/// A user-drawn watch zone: a closed ring of `[lon, lat]` that raises an alert whenever an NWS
/// warning polygon touches it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertPolygon {
    pub name: String,
    /// Outer ring only, `[lon, lat]`.
    // ponytail: no holes, and editing is delete-and-redraw. A vertex editor is a lot of UI for a
    // shape that takes four clicks to redraw.
    pub ring: Vec<[f64; 2]>,
}

/// What a rule watches for. The scan signatures are the ones the app already computes per
/// volume; the rest ride on feeds it already polls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RuleTrigger {
    /// Tornado debris signature.
    Tds,
    /// Three-body scatter spike (hail).
    Tbss,
    /// A ZDR column above the freezing level.
    ZdrColumn,
    /// A velocity couplet; the threshold is minimum Vrot in knots.
    Rotation,
    /// NOAA ProbSevere; the threshold is the minimum Severe percentage.
    ProbSevere,
    /// GLM flash-extent density; the threshold is minimum flashes per cell per window.
    GlmFed,
    /// A lightning jump: how fast flash-extent density is *rising*, in flashes per cell per
    /// minute. The threshold is that rate.
    GlmJump,
    /// An NWS warning whose event name contains this text, case-insensitively. Empty matches
    /// every warning.
    Warning { event_contains: String },
}

impl RuleTrigger {
    /// Every trigger, with the defaults a fresh rule starts on — menu order.
    pub const ALL: [RuleTrigger; 8] = [
        RuleTrigger::Tds,
        RuleTrigger::Tbss,
        RuleTrigger::ZdrColumn,
        RuleTrigger::Rotation,
        RuleTrigger::ProbSevere,
        RuleTrigger::GlmFed,
        RuleTrigger::GlmJump,
        RuleTrigger::Warning {
            event_contains: String::new(),
        },
    ];

    pub fn label(&self) -> &'static str {
        match self {
            RuleTrigger::Tds => "Debris signature (TDS)",
            RuleTrigger::Tbss => "Hail spike (TBSS)",
            RuleTrigger::ZdrColumn => "ZDR column",
            RuleTrigger::Rotation => "Rotation",
            RuleTrigger::ProbSevere => "ProbSevere",
            RuleTrigger::GlmFed => "Lightning density",
            RuleTrigger::GlmJump => "Lightning jump",
            RuleTrigger::Warning { .. } => "NWS warning",
        }
    }

    /// What the threshold means for this trigger, and its default — `None` where the trigger is
    /// its own answer (a debris signature does not come in degrees).
    pub fn threshold_hint(&self) -> Option<(&'static str, f64)> {
        match self {
            RuleTrigger::Rotation => Some(("kt Vrot", 40.0)),
            RuleTrigger::ProbSevere => Some(("% severe", 50.0)),
            RuleTrigger::GlmFed => Some(("flashes", 20.0)),
            RuleTrigger::GlmJump => Some(("flashes/min rise", 4.0)),
            _ => None,
        }
    }

    /// Whether this trigger is answered by a per-volume scan of the active pane's radar, as
    /// opposed to a national feed. Scan triggers are what the headless verifier can replay.
    pub fn is_scan(&self) -> bool {
        matches!(
            self,
            RuleTrigger::Tds | RuleTrigger::Tbss | RuleTrigger::ZdrColumn | RuleTrigger::Rotation
        )
    }
}

/// Where a rule is allowed to fire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub enum RulePlace {
    /// Anywhere the active radar can see. Loud by design — worth pairing with a cooldown.
    #[default]
    Anywhere,
    /// Within a marker's own `alert_radius_mi`. Keyed by [`Marker::id`], so renaming the marker
    /// does not silently detach the rule.
    Marker { id: String },
    /// Touching a drawn watch zone, by [`AlertPolygon::name`].
    Zone { name: String },
}

/// One user rule: "if this signature shows up there, tell me".
///
/// The five built-in alerts are fixed — they fire on what somebody else decided was worth
/// waking up for. This is the same machinery pointed at the user's own question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertRule {
    /// Stable id; the cooldown map keys on it, so renaming a rule does not re-arm it.
    pub id: String,
    /// What the user calls it. Empty falls back to the trigger's label.
    #[serde(default)]
    pub name: String,
    pub trigger: RuleTrigger,
    /// Trigger-dependent minimum (see [`RuleTrigger::threshold_hint`]); ignored where the
    /// trigger takes none.
    #[serde(default)]
    pub threshold: Option<f64>,
    #[serde(default)]
    pub place: RulePlace,
    /// Push past quiet hours. Off by default: the user decides what is worth waking up for, and
    /// the default answer is "not this".
    #[serde(default)]
    pub urgent: bool,
    /// Minutes before the same rule may fire for the same place again.
    #[serde(default = "default_rule_cooldown")]
    pub cooldown_min: u16,
    /// Rules are created switched off, and armed deliberately.
    #[serde(default)]
    pub enabled: bool,
    /// Play this sound when the rule fires, instead of nothing. `None` keeps the old behaviour:
    /// the rule banners and pushes but makes no noise of its own.
    #[serde(default)]
    pub sound: Option<AlertSound>,
    /// Attach a picture of the map to the rule's push (desktop only, same path the warning
    /// snapshot uses).
    #[serde(default)]
    pub snapshot: bool,
    /// Extra conditions on top of the trigger. Empty is the old single-condition rule, and an old
    /// rule deserializes into exactly that.
    #[serde(default)]
    pub conditions: Vec<RuleCondition>,
    /// How the extra conditions combine among themselves. The rule's own trigger is always
    /// required — it is what starts the evaluation.
    #[serde(default)]
    pub combine: RuleCombinator,
}

/// One extra thing that must (or may) also be true for a rule to fire.
///
/// Deliberately a trigger and a threshold, not an expression: one level, no nesting. A rule
/// nobody can read at 3am is a rule nobody trusts.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RuleCondition {
    pub trigger: RuleTrigger,
    #[serde(default)]
    pub threshold: Option<f64>,
}

/// How a rule's extra conditions combine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RuleCombinator {
    /// Every extra condition must also hold.
    #[default]
    And,
    /// At least one of them must.
    Or,
}

impl RuleCombinator {
    pub const ALL: [RuleCombinator; 2] = [RuleCombinator::And, RuleCombinator::Or];

    pub fn label(self) -> &'static str {
        match self {
            RuleCombinator::And => "and also",
            RuleCombinator::Or => "and either",
        }
    }
}

/// Ten minutes, matching the built-in proximity alerts' own cooldown.
pub fn default_rule_cooldown() -> u16 {
    10
}

impl AlertRule {
    /// A fresh, disabled rule.
    pub fn new(trigger: RuleTrigger) -> Self {
        let threshold = trigger.threshold_hint().map(|(_, d)| d);
        Self {
            id: new_marker_id(),
            name: String::new(),
            trigger,
            threshold,
            place: RulePlace::Anywhere,
            urgent: false,
            cooldown_min: default_rule_cooldown(),
            enabled: false,
            sound: None,
            snapshot: false,
            conditions: Vec::new(),
            combine: RuleCombinator::default(),
        }
    }

    /// What to call it in a notification.
    pub fn title(&self) -> String {
        if self.name.trim().is_empty() {
            self.trigger.label().to_string()
        } else {
            self.name.clone()
        }
    }
}

pub fn default_lightning_minutes() -> u16 {
    5
}

fn default_mqtt_port() -> u16 {
    1883
}

fn default_mqtt_prefix() -> String {
    "hookecho".to_string()
}

pub fn default_spotter_range_km() -> f64 {
    230.0
}

/// A named location marker at a geographic point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    /// Stable identity, independent of the name. Names are the display field and are not unique
    /// — "Marker 3" comes back after a delete — so anything that remembers a marker between
    /// frames (alert cooldowns, most of all) keys on this instead. Empty in files written before
    /// ids existed; [`Settings::load`] fills those in once.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Optional icon: a filename inside [`Settings::marker_icons_dir`] (not a full path, so the
    /// settings stay portable). `None` draws the default accent dot.
    #[serde(default)]
    pub icon: Option<String>,
    /// Alert when a warning comes within this many miles of the marker, not only when the polygon
    /// covers it. A warning three counties wide still matters when its edge is down the road.
    #[serde(default = "default_alert_radius_mi")]
    pub alert_radius_mi: f64,
    /// Optional live-video URL for this place (a yard camera, a chase stream). Direct HLS/MJPEG
    /// plays in-app; anything else opens in the browser.
    #[serde(default)]
    pub video_url: String,
    /// The place alerts speak of by default. Each marker has its own watch radius.
    /// At most one marker has this set (the marker editor enforces it).
    #[serde(default)]
    pub home: bool,
}

/// Resolve an editor's saved identity against the current marker order.
pub fn marker_index(markers: &[Marker], id: &str) -> Option<usize> {
    markers.iter().position(|marker| marker.id == id)
}

/// Restore a deletion by stable identity without overwriting newer edits or creating two homes.
pub fn restore_deleted_marker(markers: &mut Vec<Marker>, index: usize, mut marker: Marker) -> bool {
    if marker_index(markers, &marker.id).is_some() { return false; }
    if marker.home && markers.iter().any(|marker| marker.home) { marker.home = false; }
    markers.insert(index.min(markers.len()), marker);
    true
}

/// A fresh marker id: 8 hex characters from the system's randomness, which is plenty for a list
/// a person types by hand.
pub fn new_marker_id() -> String {
    let mut b = [0u8; 4];
    // A duplicate id would only collapse two markers' alert cooldowns; falling back to a
    // time-based id beats refusing to make the marker.
    if getrandom::fill(&mut b).is_err() {
        let t = chrono::Utc::now().timestamp_subsec_nanos();
        b = t.to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Default watch radius for a marker, in miles.
pub fn default_alert_radius_mi() -> f64 {
    20.0
}

/// Whether radar timestamps read in the selected site's local time or in UTC ("Zulu").
///
/// Site-local is the default: the clock a chaser cares about is the one the storm is under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimeDisplay {
    #[default]
    SiteLocal,
    Utc,
}

impl TimeDisplay {
    pub const ALL: [TimeDisplay; 2] = [TimeDisplay::SiteLocal, TimeDisplay::Utc];

    pub fn label(self) -> &'static str {
        match self {
            TimeDisplay::SiteLocal => "Site local",
            TimeDisplay::Utc => "UTC (Zulu)",
        }
    }
}

/// Display unit for temperature. Observations arrive in Celsius; US surface plots read in
/// Fahrenheit, which is why that is the default here and not the one on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TempUnit {
    #[default]
    Fahrenheit,
    Celsius,
}

impl TempUnit {
    pub const ALL: [TempUnit; 2] = [TempUnit::Fahrenheit, TempUnit::Celsius];

    pub fn label(self) -> &'static str {
        match self {
            TempUnit::Fahrenheit => "°F",
            TempUnit::Celsius => "°C",
        }
    }

    /// Temperature differences have a scale but no freezing-point offset.
    pub fn delta_from_c(self, delta: f32) -> f32 {
        match self { Self::Fahrenheit => delta * 1.8, Self::Celsius => delta }
    }

    /// Convert an observation's Celsius into this unit.
    pub fn from_c(self, c: f32) -> f32 {
        match self {
            TempUnit::Fahrenheit => c * 9.0 / 5.0 + 32.0,
            TempUnit::Celsius => c,
        }
    }
}

/// Display unit for velocity products. GRLevelX defaults to knots; internal math is m/s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VelocityUnit {
    #[default]
    Knots,
    MetersPerSecond,
    Mph,
}

impl VelocityUnit {
    pub const ALL: [VelocityUnit; 3] = [
        VelocityUnit::Knots,
        VelocityUnit::MetersPerSecond,
        VelocityUnit::Mph,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VelocityUnit::Knots => "kt",
            VelocityUnit::MetersPerSecond => "m/s",
            VelocityUnit::Mph => "mph",
        }
    }

    /// Factor to convert internal m/s into this unit.
    pub fn factor_from_ms(self) -> f32 {
        match self {
            VelocityUnit::Knots => 1.943_844,
            VelocityUnit::MetersPerSecond => 1.0,
            VelocityUnit::Mph => 2.236_936,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_site: "KTLX".to_string(),
            web_files: BTreeMap::new(),
            #[cfg(target_arch = "wasm32")]
            browser_gis: BTreeMap::new(),
            detectors: DetectorTuning::default(),
            alert_rules: Vec::new(),
            serve_token: String::new(),
            custom_tile_url: String::new(),
            custom_tile_max_z: default_custom_tile_max_z(),
            custom_tile_attribution: String::new(),
            quiet_pending: Vec::new(),
            volume_cache_mb: 0,
            tile_disk_cache_mb: 0,
            map_quality: MapQuality::Auto,
            appearance_presets: BTreeMap::new(),
            linked_time_limit_seconds: default_linked_time_limit_seconds(),
            link_satellite_times: false,
            share_card: true,
            broadcast_safe_margin: default_broadcast_margin(),
            broadcast_clock_source: true,
            broadcast_warning_crawl: false,
            broadcast_branding: String::new(),
            layer_order: Vec::new(),
            grid_order: Vec::new(),
            favorite_fields: Vec::new(),
            compact_shortcuts: default_compact_shortcuts(),
            recent_fields: Vec::new(),
            radar_products: Vec::new(),
            mping_key: String::new(),
            etop_dbz: default_etop_dbz(),
            poll_interval_secs: 30,
            radar_feed: RadarFeed::default(),
            radar_data_level: RadarDataLevel::default(),
            theme: Theme::default(),
            layout: Default::default(),
            phone_layout: Default::default(),
            phone_on_desktop: false,
            phone_left_handed: false,
            phone_shortcuts: Vec::new(),
            colorway: Default::default(),
            touch_layout: Default::default(),
            radar_layout: Default::default(),
            toolbar: ToolbarPrefs::default(),
            radar_workspace: true,
            show_tdwr_sites: true,
            site_marker: SiteMarker::default(),
            alert_style: AlertStyle::default(),
            alert_opacity_pct: AlertStyle::DEFAULT_OPACITY_PCT,
            alert_fade_zoom: AlertStyle::DEFAULT_FADE_ZOOM,
            gate_filter_dbz: Some(DEFAULT_GATE_DBZ),
            national_gate_dbz: None,
            place_style: PlaceStyle::default(),
            warning_track_minutes: 45,
            map_details: crate::basemap_style::MapDetailSettings::default(),
            weather_layers: Default::default(),
            pause_while_panning: false,
            source_animation_speeds: SourceAnimationSpeeds::default(),
            playback_hold_ms: DEFAULT_PLAYBACK_HOLD_MS,
            density: Density::default(),
            accent: None,
            reduce_motion: false,
            presets: Vec::new(),
            recent_sites: Vec::new(),
            palettes: BTreeMap::new(),
            velocity_unit: VelocityUnit::default(),
            temp_unit: TempUnit::default(),
            time_display: TimeDisplay::default(),
            beam_height_msl: false,
            beam_height_meters: false,
            alignment_tolerance_minutes: None,
            // 1.0 everywhere: this multiplies the native scale factor, and Android's display
            // density already sizes widgets for touch — an extra 1.3 shrank the S24's logical
            // canvas to ~277 pt wide (nothing fit).
            ui_scale: 1.0,
            placefiles: Vec::new(),
            markers: Vec::new(),
            forecast_reminders: Default::default(),
            precip_tint: false,
            dual_pol_mask: DualPolMask::Off,
            dealias_velocity: false,
            full_coverage_radar: true,
            mapbox_key: String::new(),
            maptiler_key: String::new(),
            tempest_token: String::new(),
            wu_key: String::new(),
            synoptic_token: String::new(),
            field_opacity: Default::default(),
            airnow_key: String::new(),
            windy_key: String::new(),
            youtube_key: String::new(),
            field_mill_url: String::new(),
            start_view: None,
            sync_client_id: String::new(),
            sync_client_secret: String::new(),
            sync_enabled: false,
            share_position: false,
            share_name: String::new(),
            share_relay: String::new(),
            share_video_url: String::new(),
            lightning_minutes: default_lightning_minutes(),
            glm_goes_west: false,
            abi_scene: wxdata::abi::Scene::default(),
            spotter_range_km: default_spotter_range_km(),
            spotter_max_age_minutes: 0,
            alert_sound: true,
            smooth_radar: true,
            ntfy_topic: String::new(),
            discord_webhook: String::new(),
            slack_webhook: String::new(),
            matrix_homeserver: String::new(),
            matrix_room: String::new(),
            matrix_token: String::new(),
            mqtt_host: String::new(),
            mqtt_port: 8883,
            mqtt_tls: true,
            mqtt_user: String::new(),
            mqtt_pass: String::new(),
            mqtt_prefix: default_mqtt_prefix(),
            strikes_topic: String::new(),
            mqtt_discovery: false,
            mqtt_local_warnings: false,
            background_alerts: false,
            android_vibration_only: false,
            pack_hires_dem: false,
            pack_include_vector: true,
            pack_include_satellite: false,
            alert_polygons: Vec::new(),
            plugins: Vec::new(),
            close_to_tray: false,
            bookmarks: Vec::new(),
            anthropic_key: String::new(),
            lightning_alarm: false,
            speak_warnings: true,
            piper_path: String::new(),
            piper_voice: String::new(),
            piper_download_voice: String::new(),
            speak_position: false,
            rain_alerts: false,
            rain_sound: AlertSound::default(),
            hints_seen: Vec::new(),
            setup_done: false,
            radar_lesson: String::new(),
            desktop_notify: false,
            chase_log: false,
            route_endpoint: String::new(),
            battery_saver: false,
            ntfy_snapshot: false,
            alert_follow_gps: false,
            gps_autoconnect: false,
            quiet_hours: false,
            quiet_start_hour: default_quiet_start(),
            quiet_end_hour: default_quiet_end(),
            alert_min_escalation: 0,
            priority_rules: PriorityRules::default(),
            show_warning_summary: false,
            optional_alert_events: Vec::new(),
            alert_rollup_threshold: default_alert_rollup_threshold(),
            alert_rollup_window_min: default_alert_rollup_window_min(),
            scan_chime: false,
            scan_sound: default_scan_sound(),
            warn_sound: default_warning_sound(),
            storm_warn_sound: default_warning_sound(),
            tds_sound: AlertSound::default(),
            rotation_sound: default_rotation_sound(),
            lightning_sound: AlertSound::default(),
            emergency_sound: default_warning_sound(),
            alert_volume: default_volume(),
            live_loop_frames: DEFAULT_LIVE_LOOP_FRAMES,
            live_loop_minutes: None,
            web_radar_memory_mib: default_web_radar_memory_mib(),
            basemap: String::new(),
            overlays_on: None,
            window: None,
            workspaces: Vec::new(),
            seeded_workspaces: false,
            last_view: None,
            nwr_streams: Vec::new(),
            mute_alerts: false,
            keybinds: Vec::new(),
        }
    }
}

impl Settings {
    /// Probe presentation follows the same independent temperature and velocity preferences
    /// as radar labels; scientific values and export units remain native.
    pub fn field_display_value(&self, descriptor: &wxdata::field::FieldDescriptor, value: f32) -> wxdata::field::DisplayValue {
        if let Some(ramp) = crate::render::FieldLayer::from_stable_id(descriptor.id.0)
            .and_then(crate::render::field_ramps::ramp_for)
        {
            if matches!(ramp.scale, crate::render::field_ramps::FieldScale::Ramp { .. }) {
                let (value, units) = ramp.label_value(ramp.display(value), self);
                return wxdata::field::DisplayValue { value, units };
            }
        }
        if descriptor.units == "m s-1" || descriptor.units == "m/s" {
            wxdata::field::DisplayValue { value: value * self.velocity_unit.factor_from_ms(), units: self.velocity_unit.label() }
        } else if descriptor.units == "Pa" {
            wxdata::field::DisplayValue { value: value / 100.0, units: "hPa" }
        } else {
            descriptor.display_value(value, if self.temp_unit == TempUnit::Fahrenheit { wxdata::field::UnitSystem::Us } else { wxdata::field::UnitSystem::Metric })
        }
    }

    /// Where settings.json lives. Web has no filesystem — it persists to `localStorage` instead.
    #[cfg(not(target_arch = "wasm32"))]
    fn path() -> Option<PathBuf> {
        crate::paths::config_dir().map(|d| d.join("settings.json"))
    }

    /// The auto-scanned color-tables folder (`<data_dir>/colortables`). Created on first use.
    pub fn colortables_dir() -> Option<PathBuf> {
        let dir = crate::paths::data_dir()?.join("colortables");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }

    /// Folder holding uploaded marker icons (`<data_dir>/marker-icons`). Created on first use.
    pub fn marker_icons_dir() -> Option<PathBuf> {
        let dir = crate::paths::data_dir()?.join("marker-icons");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }

    /// Read older CC preferences under their original key until the user changes them.
    pub(crate) fn palette_for(&self, moment: Moment) -> Option<&String> {
        self.palettes.get(moment.short_name()).or_else(|| match moment {
            Moment::CorrelationCoefficient => self.palettes.get("RHO"),
            _ => None,
        })
    }

    pub(crate) fn set_palette_for(&mut self, moment: Moment, value: Option<String>) {
        if moment == Moment::CorrelationCoefficient {
            self.palettes.remove("RHO");
        }
        if let Some(value) = value {
            self.palettes.insert(moment.short_name().into(), value);
        } else {
            self.palettes.remove(moment.short_name());
        }
    }

    /// Resolve the per-moment `.pal` override paths (`None` = built-in default), indexed by
    /// [`Moment::index`].
    pub fn palette_paths(&self) -> [Option<PathBuf>; Moment::ALL.len()] {
        Moment::ALL.map(|m| {
            // A name that is in `web_files` names content, not a file. Resolved here rather than
            // in the loader so the loader keeps taking one kind of thing.
            self.palette_for(m).map(|v| match self.web_files.get(v) {
                Some(text) => PathBuf::from(format!("{}{text}", crate::colormap::INLINE_PREFIX)),
                None => PathBuf::from(v),
            })
        })
    }

    /// Is local `hour` inside the quiet-hours window? Handles the ordinary case of a window that
    /// crosses midnight (22 → 7). Start == end means "no window", not "all day" — a 24-hour mute
    /// is what `mute_alerts` is for, and reading it the other way would silence someone by
    /// accident.
    pub fn in_quiet_hours(&self, hour: u32) -> bool {
        if !self.quiet_hours {
            return false;
        }
        let (s, e, h) = (
            self.quiet_start_hour % 24,
            self.quiet_end_hour % 24,
            hour % 24,
        );
        match s.cmp(&e) {
            std::cmp::Ordering::Equal => false,
            std::cmp::Ordering::Less => (s..e).contains(&h),
            std::cmp::Ordering::Greater => h >= s || h < e,
        }
    }

    /// The saved settings JSON, or `None` if there is none to read.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_saved() -> Option<String> {
        std::fs::read_to_string(Self::path()?).ok()
    }

    /// Web: the same JSON, out of `localStorage` (no filesystem to read).
    #[cfg(target_arch = "wasm32")]
    fn read_saved() -> Option<String> {
        local_storage()?.get_item(WEB_KEY).ok()?
    }

    pub(crate) fn playback_end_hold(&self) -> std::time::Duration {
        std::time::Duration::from_millis(u64::from(self.playback_hold_ms.min(5_000)))
    }

    // Use the same typed JSON reader for merged, repaired and persisted settings.
    // Instantiating a second visitor for every nested preference costs significant
    // space on the web. Only sync and the malformed-profile path need this bridge.
    pub(crate) fn from_json_object(value: &serde_json::Value) -> serde_json::Result<Self> {
        serde_json::from_str(&serde_json::to_string(value)?)
    }

    /// Load saved settings, falling back to defaults on any error (nothing saved, parse failure).
    /// Parse a settings file, keeping every field that reads and defaulting only the ones that
    /// do not.
    ///
    /// This used to be a plain `serde_json::from_str().unwrap_or_default()`. Every field carries
    /// `#[serde(default)]`, so a *missing* key was always fine — but one bad *value* anywhere in
    /// the file failed the whole struct, and the whole file was thrown away: every marker, every
    /// alert rule, every API key, replaced by defaults, and then written back over the file by the
    /// next `save()`. A settings file whose `theme` said `"light"` instead of `"Light"` is enough
    /// to do it, which is how this was found.
    ///
    /// The repair is per-key: rebuild the object one key at a time and drop any key that stops it
    /// parsing. That is one full deserialize per key, but only on a file that already failed, and
    /// only at startup.
    ///
    /// ponytail: quadratic in the number of keys on the error path. It runs once, on a file that
    /// is already broken.
    fn from_json_lossy(text: &str) -> Self {
        match serde_json::from_str::<Self>(text) {
            Ok(v) => return v,
            Err(e) => log::warn!("settings parse failed ({e}); salvaging what reads"),
        }
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text)
        else {
            log::warn!("settings file is not a JSON object; using defaults");
            return Self::default();
        };
        let mut good = serde_json::json!({});
        for (k, v) in map {
            good[&k] = v;
            if Self::from_json_object(&good).is_err() {
                good.as_object_mut().expect("repair starts with an object").remove(&k);
                log::warn!("settings: ignoring unreadable value for `{k}`");
            }
        }
        Self::from_json_object(&good).unwrap_or_default()
    }

    /// Apply launcher defaults only to a fresh profile. Saved choices always win.
    fn from_saved_profile(saved: Option<&str>, radar_workspace: bool) -> Self {
        match saved {
            Some(text) => {
                let mut saved = Self::from_json_lossy(text);
                #[cfg(target_arch = "wasm32")]
                if !saved.toolbar.broadcast_seen {
                    let pins = &mut saved.toolbar.pins;
                    if let Some(i) = pins.iter().position(|&k| k == ToolbarKey::Field) {
                        if !pins.contains(&ToolbarKey::Broadcast) {
                            pins.insert(i + 1, ToolbarKey::Broadcast);
                        }
                    }
                    saved.toolbar.broadcast_seen = true;
                }
                // The lightweight viewer persisted these old defaults even though it
                // had no sound picker. Preserve profiles with customized warning sounds.
                if cfg!(feature = "lightweight-viewer")
                    && saved.warn_sound == AlertSound::Chime
                    && saved.storm_warn_sound == AlertSound::StormChime
                    && saved.emergency_sound == AlertSound::Eas
                {
                    saved.warn_sound = default_warning_sound();
                    saved.storm_warn_sound = default_warning_sound();
                }
                saved
            }
            None => {
                let mut defaults = Self::default();
                if radar_workspace {
                    defaults.radar_workspace = true;
                    defaults.mqtt_prefix = "hookecho-radar-workspace".into();
                }
                defaults
            }
        }
    }

    pub fn load() -> Self {
        let saved = Self::read_saved();
        let mut loaded = Self::from_saved_profile(saved.as_deref(), crate::paths::is_radar_workspace());
        if loaded.canonicalize_renamed_radar_sites() {
            loaded.save();
        }
        // Older installs saved the five-minute default, which hid tracks between source scans.
        // Migrate that value once; a user who later chooses five minutes keeps their choice.
        if loaded.priority_rules.migrate_track_age_default() {
            loaded.save();
        }
        // One-shot repair: early Android builds persisted ui_scale 1.3 as the default, which
        // multiplied on top of display density and left a ~277-pt-wide canvas. A saved exact 1.3
        // on Android is that bug, not a choice — the slider steps land there for almost no one.
        if cfg!(target_os = "android") && (loaded.ui_scale - 1.3).abs() < 0.001 {
            loaded.ui_scale = 1.0;
        }
        // Markers saved before ids existed get one now, and keep it: written straight back so the
        // Android alert service reads the same identities this process does.
        let filled = loaded.markers.iter().any(|m| m.id.is_empty());
        for m in loaded.markers.iter_mut().filter(|m| m.id.is_empty()) {
            m.id = new_marker_id();
        }
        if filled {
            loaded.save();
        }
        loaded
    }

    pub(crate) fn stored_web_file(&self, name: &str) -> Option<&str> {
        let entry = self.web_files.get(name)?;
        #[cfg(target_arch = "wasm32")]
        if name.starts_with("gis:") && entry.starts_with(GIS_STORAGE_PREFIX) {
            let (reference, content) = self.browser_gis.get(name)?;
            return (reference == entry).then_some(content.as_ref());
        }
        Some(entry)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pending_browser_gis(&self) -> impl Iterator<Item = (&String, &String)> {
        self.web_files.iter().filter(|(name, entry)| {
            name.starts_with("gis:") && !entry.starts_with(GIS_STORAGE_PREFIX)
        })
    }

    /// On success, replace only the sources that are still current.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn install_browser_gis(&mut self, writes: crate::webcache::GisWrites) {
        for (name, (reference, content)) in writes {
            let Some(entry) = self.web_files.get_mut(&name) else { continue; };
            if *entry == content {
                self.insert_browser_gis(name, reference, content);
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn insert_browser_gis(&mut self, name: String, reference: String, content: String) {
        self.web_files.insert(name.clone(), reference.clone());
        self.browser_gis.insert(name, (reference, content.into()));
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn migrate_inline_browser_gis(&mut self) -> Result<bool, String> {
        let pending: BTreeMap<_, _> = self.pending_browser_gis()
            .map(|(name, text)| (name.clone(), text.clone())).collect();
        if pending.is_empty() {
            return Ok(false);
        }
        let writes = crate::webcache::write_gis_sources(pending).await
            .map_err(|error| format!("Could not save browser GIS sources: {error}"))?;
        self.install_browser_gis(writes);
        Ok(true)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn load_browser() -> Self {
        let mut settings = Self::load();
        let refs = settings.web_files.iter().filter(|(name, entry)| {
            name.starts_with("gis:") && entry.starts_with(GIS_STORAGE_PREFIX)
        });
        match crate::webcache::read_gis_sources(refs).await {
            Ok(sources) => settings.browser_gis = sources,
            Err(error) => log::warn!("Could not read browser GIS sources: {error}"),
        }
        match settings.migrate_inline_browser_gis().await {
            Ok(true) => settings.save(),
            Ok(false) => {}
            Err(error) => log::warn!("Could not migrate browser GIS sources: {error}"),
        }
        settings
    }

    /// Record actual station changes rather than every opening of the selector.
    pub(crate) fn remember_radar_site(&mut self, id: &str) -> bool {
        let Some(site) = wxdata::sites::site_by_id(id) else { return false; };
        if self.recent_sites.first().is_some_and(|id| id == site.id) { return false; }
        self.recent_sites.retain(|id| id != site.id);
        self.recent_sites.insert(0, site.id.to_string());
        self.recent_sites.truncate(12);
        true
    }

    fn canonicalize_renamed_radar_sites(&mut self) -> bool {
        let mut changed = false;
        let mut canonicalize = |site: &mut String| {
            if site.eq_ignore_ascii_case("TPBI") {
                *site = "TDJT".into();
                changed = true;
            }
        };
        canonicalize(&mut self.default_site);
        for site in &mut self.presets { canonicalize(site); }
        for site in &mut self.recent_sites { canonicalize(site); }
        for bookmark in &mut self.bookmarks { canonicalize(&mut bookmark.site); }
        for view in [&mut self.start_view, &mut self.last_view].into_iter().flatten() {
            canonicalize(&mut view.site);
        }
        for workspace in &mut self.workspaces {
            for pane in &mut workspace.panes {
                if let Some(site) = &mut pane.site { canonicalize(site); }
            }
        }
        changed
    }

    /// Export a portable bundle: this Settings plus the *contents* of every referenced `.pal`
    /// file (inlined by moment short name), so it restores identically on another machine where
    /// the palette paths don't exist. Returns pretty JSON.
    pub fn export_bundle(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.bundle()?).map_err(|e| e.to_string())
    }

    fn bundle(&self) -> Result<SettingsBundle, String> {
        use std::io::Read;
        const MAX_PALETTE_BYTES: usize = 2 * 1024 * 1024;
        let mut palette_files = BTreeMap::new();
        let mut total = 0;
        for (moment, path) in &self.palettes {
            if path.starts_with(crate::colormap::BUILTIN_PREFIX) { continue; }
            let text = if let Some(text) = self.web_files.get(path) {
                if text.len() > MAX_PALETTE_BYTES { return Err(format!("palette {moment} exceeds 2 MiB")); }
                text.clone()
            } else {
                let file = match std::fs::File::open(path) {
                    Ok(file) => file,
                    Err(e) => {
                        log::warn!("bundle: skipping palette {moment} ({path}): {e}");
                        continue;
                    }
                };
                let mut text = String::new();
                file.take(MAX_PALETTE_BYTES as u64 + 1).read_to_string(&mut text).map_err(|e| e.to_string())?;
                if text.len() > MAX_PALETTE_BYTES { return Err(format!("palette {moment} exceeds 2 MiB")); }
                text
            };
            total += text.len();
            if total > crate::cloud::MAX_SYNC_BYTES { return Err("palette bundle exceeds 8 MiB".into()); }
            palette_files.insert(moment.clone(), text);
        }
        #[allow(unused_mut)]
        let mut settings = self.clone();
        #[cfg(target_arch = "wasm32")]
        for (name, entry) in &self.web_files {
            if name.starts_with("gis:") && entry.starts_with(GIS_STORAGE_PREFIX) {
                let content = self.stored_web_file(name)
                    .ok_or_else(|| format!("GIS source unavailable: {name}"))?;
                settings.web_files.insert(name.clone(), content.into());
            }
        }
        Ok(SettingsBundle { settings, palette_files })
    }

    /// Cloud uses the same palette contents as exported bundles, encoded in the existing
    /// inline-file format understood by both native and browser palette loaders.
    pub(crate) fn portable_sync(&self) -> Result<Settings, String> {
        let bundle = self.bundle()?;
        let mut settings = bundle.settings;
        settings.inline_bundle_palettes(bundle.palette_files);
        Ok(settings)
    }

    fn inline_bundle_palettes(&mut self, palette_files: BTreeMap<String, String>) {
        for (moment, text) in palette_files {
            let name = format!("bundle-{moment}.pal");
            self.web_files.insert(name.clone(), text);
            self.palettes.insert(moment, name);
        }
    }

    /// Import a bundle produced by [`export_bundle`]: writes each inlined `.pal` into the local
    /// colortables dir and rewrites the palette paths to point there, so the imported palettes
    /// resolve locally. Returns the ready-to-use Settings (caller assigns + saves).
    pub fn import_bundle(json: &str) -> Result<Settings, String> {
        Self::import_bundle_in(json, Self::colortables_dir().as_deref())
    }

    pub(crate) fn parse_import_bundle(json: &str) -> Result<SettingsBundle, String> {
        let mut bundle: SettingsBundle = serde_json::from_str(json).map_err(|e| e.to_string())?;
        // A portable settings file is not permission to execute its author's commands.
        for plugin in &mut bundle.settings.plugins { plugin.enabled = false; }
        for moment in bundle.palette_files.keys() {
            if moment.is_empty()
                || !moment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(format!("invalid palette name: {moment:?}"));
            }
        }
        Ok(bundle)
    }

    pub(crate) fn install_import_bundle(bundle: SettingsBundle) -> Result<Settings, String> {
        Self::install_import_bundle_in(bundle, Self::colortables_dir().as_deref())
    }

    fn import_bundle_in(json: &str, directory: Option<&std::path::Path>) -> Result<Settings, String> {
        Self::install_import_bundle_in(Self::parse_import_bundle(json)?, directory)
    }

    fn install_import_bundle_in(bundle: SettingsBundle, directory: Option<&std::path::Path>) -> Result<Settings, String> {
        let mut settings = bundle.settings;
        if !bundle.palette_files.is_empty() {
            let Some(dir) = directory else {
                // Browsers persist these bytes with the settings, using the ordinary palette loader.
                settings.inline_bundle_palettes(bundle.palette_files);
                return Ok(settings);
            };
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let stage = dir.join(format!(".import-{}", std::process::id()));
            if stage.exists() {
                std::fs::remove_dir_all(&stage).map_err(|e| e.to_string())?;
            }
            std::fs::create_dir(&stage).map_err(|e| e.to_string())?;
            for (moment, text) in &bundle.palette_files {
                std::fs::write(stage.join(format!("{moment}.pal")), text)
                    .map_err(|e| e.to_string())?;
            }
            for moment in bundle.palette_files.keys() {
                let path = dir.join(format!("{moment}.pal"));
                atomic_write(
                    &path,
                    &std::fs::read(stage.join(format!("{moment}.pal")))
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                settings
                    .palettes
                    .insert(moment.clone(), path.to_string_lossy().into_owned());
            }
            let _ = std::fs::remove_dir_all(stage);
        }
        Ok(settings)
    }

    /// Persist `json`: a settings.json on native, a `localStorage` entry on the web.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_saved(json: &str) -> Result<(), String> {
        let Some(path) = Self::path() else {
            return Err("settings path unavailable".into());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        atomic_write(&path, json.as_bytes()).map_err(|e| e.to_string())
    }

    /// Web: one `localStorage` key holding the same JSON. Quota/private-mode failures are logged.
    ///
    #[cfg(target_arch = "wasm32")]
    fn write_saved(json: &str) -> Result<(), String> {
        let Some(store) = local_storage() else {
            return Err("browser storage unavailable".into());
        };
        store.set_item(WEB_KEY, json).map_err(|e| format!("{e:?}"))
    }

    pub fn save_checked(&self) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        if self.pending_browser_gis().next().is_some() {
            return Err("Waiting for GIS sources to be saved in browser storage".into());
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        Self::write_saved(&json)
    }

    /// Write out, logging on error. Interactive edits use [`Self::save_checked`] so failure is
    /// visible; startup/exit callers have no UI available to report through.
    pub fn save(&self) {
        if let Err(e) = self.save_checked() {
            log::warn!("settings save failed: {e}");
        }
    }
}

/// `localStorage` key holding the serialized [`Settings`] on the web.
#[cfg(target_arch = "wasm32")]
const WEB_KEY: &str = "hookecho-settings";

#[cfg(target_arch = "wasm32")]
pub(crate) const GIS_STORAGE_PREFIX: &str = "indexeddb:sha256:";

/// The page's `localStorage`, or `None` where the browser denies it (private mode, no window).
#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// Write via a sibling temp file + rename. A crash mid-write must never tear a config file:
/// a torn settings.json loses every setting on the next launch, and on Android the Kotlin
/// alert service reads this file while we write it.
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // Each writer owns a distinct sibling, even across processes and file extensions.
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|e| std::io::Error::other(e.to_string()))?;
    let tmp = path.with_file_name(format!(".hookecho-{:032x}.tmp", u128::from_le_bytes(nonce)));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        // Overlapping MoveFileExW calls on one destination can fail with access denied.
        // Keep the expensive write and flush outside this critical section.
        #[cfg(windows)]
        let _rename = {
            static RENAME: std::sync::Mutex<()> = std::sync::Mutex::new(());
            RENAME.lock().unwrap_or_else(|e| e.into_inner())
        };
        replace_file(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn replace_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

#[cfg(target_os = "windows")]
pub(crate) fn replace_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // `std::fs::rename` does not replace an existing file on Windows. Settings are rewritten
    // throughout a session, so the first save worked and every later one quietly failed.
    let ok = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn places_default_to_tile_and_preserve_explicit_styles() {
        use super::{PlaceStyle, Settings};
        assert_eq!(Settings::default().place_style, PlaceStyle::Tile);
        let mut settings = Settings::from_json_lossy(
            r#"{"markers":[{"name":"Home","home":true,"lat":35.0,"lon":-97.0,"alert_radius_mi":8.0}]}"#,
        );
        assert_eq!(settings.place_style, PlaceStyle::Tile);
        for style in [PlaceStyle::Halo, PlaceStyle::Pin, PlaceStyle::Tile, PlaceStyle::Minimal, PlaceStyle::Classic] {
            settings.place_style = style;
            let saved = Settings::from_json_lossy(&serde_json::to_string(&settings).unwrap());
            assert_eq!(saved.place_style, style);
            assert_eq!(saved.markers, settings.markers);
        }
    }

    #[test]
    fn gate_filters_preserve_old_defaults_and_explicit_off() {
        let mut settings = Settings::from_json_lossy("{}");
        assert_eq!(settings.gate_filter(false), Some(16.0));
        assert_eq!(settings.gate_filter(true), None);
        settings.gate_filter_dbz = None;
        settings.national_gate_dbz = Some(5.0);
        let saved = Settings::from_json_lossy(&serde_json::to_string(&settings).unwrap());
        assert_eq!(saved.gate_filter(false), None);
        assert_eq!(saved.gate_filter(true), Some(5.0));
        settings.gate_filter_dbz = Some(999.0);
        settings.national_gate_dbz = Some(f32::NAN);
        assert_eq!(settings.gate_filter(false), Some(16.0));
        assert_eq!(settings.gate_filter(true), None);
    }

    #[test]
    fn alert_appearance_is_backward_compatible_and_persistent() {
        let fresh = Settings::default();
        assert_eq!((fresh.alert_style, fresh.alert_opacity_pct), (AlertStyle::Veil, 100));
        let old = Settings::from_json_lossy(r#"{"site_marker":"diamond"}"#);
        assert_eq!((old.alert_style, old.alert_opacity_pct), (AlertStyle::Veil, 100));
        assert_eq!(fresh.alert_fade_zoom(), 7.35);
        assert_eq!(old.alert_fade_zoom(), 7.35);
        assert_eq!(Settings::from_json_lossy(r#"{"alert_fade_zoom":99}"#).alert_fade_zoom(), 7.35);
        let previous = Settings::from_json_lossy(r#"{"alert_style":"veil","alert_opacity_pct":25}"#);
        assert_eq!((previous.alert_style, previous.alert_opacity_pct), (AlertStyle::Veil, 25));
        let custom = Settings::from_json_lossy(r#"{"alert_style":"broadcast","alert_opacity_pct":100}"#);
        assert_eq!((custom.alert_style, custom.alert_opacity_pct), (AlertStyle::Broadcast, 100));
        let mut saved = old.clone();
        for style in AlertStyle::ALL {
            saved.alert_style = style;
            saved.alert_opacity_pct = 0;
            saved.alert_fade_zoom = 9.65;
            let restored = Settings::from_json_lossy(&serde_json::to_string(&saved).unwrap());
            assert_eq!(restored.alert_style, style);
            assert_eq!(restored.alert_opacity_pct, 0);
            assert_eq!(restored.alert_fade_zoom(), 9.65);
            assert_eq!(restored.site_marker, old.site_marker);
        }
        let recovered = Settings::from_json_lossy(r#"{"alert_style":"unknown","alert_opacity_pct":57}"#);
        assert_eq!(recovered.alert_style, AlertStyle::Veil);
        assert_eq!(recovered.alert_opacity_pct, 57);
    }

    #[test]
    fn sweep_and_45_minute_time_marks_preserve_explicit_choices() {
        use super::{Settings, SiteMarker};
        for settings in [Settings::default(), Settings::from_json_lossy("{}")] {
            assert_eq!(settings.site_marker, SiteMarker::Sweep);
            assert_eq!(settings.warning_horizon(), 45);
            assert_eq!(settings.priority_rules.track_horizon_min, 45);
        }
        let saved = Settings::from_json_lossy(r#"{"site_marker":"beacon","warning_track_minutes":0,"priority_rules":{"track_horizon_min":30}}"#);
        assert_eq!(saved.site_marker, SiteMarker::Beacon);
        assert_eq!(saved.warning_horizon(), 0);
        assert_eq!(saved.priority_rules.track_horizon_min, 30);
        assert_eq!(Settings::from_json_lossy(r#"{"warning_track_minutes":500}"#).warning_horizon(), 45);
    }

    #[test]
    fn playback_continues_during_map_input_by_default_and_preserves_saved_choice() {
        assert!(!super::Settings::default().pause_while_panning);
        let absent: super::Settings = serde_json::from_str("{}").unwrap();
        let enabled: super::Settings = serde_json::from_str(r#"{"pause_while_panning":true}"#).unwrap();
        assert!(!absent.pause_while_panning);
        assert!(enabled.pause_while_panning);
    }
    #[test]
    fn effective_poll_interval_reports_stacked_resource_tradeoffs() {
        let mut settings = super::Settings { poll_interval_secs: 30, ..Default::default() };
        assert_eq!(settings.effective_poll_interval_secs(false), 30);
        assert_eq!(settings.effective_poll_interval_secs(true), 60);
        settings.battery_saver = true;
        assert_eq!(settings.effective_poll_interval_secs(false), 60);
        assert_eq!(settings.effective_poll_interval_secs(true), 120);
        settings.poll_interval_secs = u64::MAX;
        assert_eq!(settings.effective_poll_interval_secs(true), u64::MAX);
    }
    use super::{Bookmark, Settings, StartView};

    #[test]
    fn renamed_tdwr_keeps_saved_views_and_presets() {
        let mut settings = Settings {
            default_site: "TPBI".into(),
            presets: vec!["KMLB".into(), "TPBI".into()],
            start_view: Some(StartView { site: "TPBI".into(), x: 0.1, y: 0.2, zoom: 8.0 }),
            last_view: Some(StartView { site: "tpbi".into(), x: 0.3, y: 0.4, zoom: 9.0 }),
            ..Default::default()
        };
        settings.bookmarks.push(Bookmark { name: "Palm Beach".into(), site: "TPBI".into(), x: 0.5, y: 0.6, zoom: 8.0, time_secs: None, span_min: 0 });
        settings.workspaces.push(crate::workspace::starters().remove(0));
        settings.workspaces[0].panes[0].site = Some("TPBI".into());
        assert!(settings.canonicalize_renamed_radar_sites());
        assert_eq!(settings.default_site, "TDJT");
        assert_eq!(settings.presets, ["KMLB", "TDJT"]);
        assert_eq!(settings.start_view.as_ref().unwrap().site, "TDJT");
        assert_eq!(settings.last_view.as_ref().unwrap().site, "TDJT");
        assert_eq!(settings.bookmarks[0].site, "TDJT");
        assert_eq!(settings.workspaces[0].panes[0].site.as_deref(), Some("TDJT"));
        assert!(!settings.canonicalize_renamed_radar_sites());
    }
    #[test]
    fn older_layer_settings_keep_their_choices_and_leave_tropical_off() {
        let settings = Settings::from_json_lossy(r#"{
            "weather_layers": [
                {"storm": true, "opacity": 60},
                {"satellite": true, "band": 9},
                {"obs": true, "plots": true}
            ]
        }"#);
        let [local, national, analysis] = settings.weather_layers;
        assert!(local.storm && local.opacity == 60);
        assert!(national.satellite && national.band == 9);
        assert!(analysis.obs && analysis.plots);
        assert!(settings.weather_layers.iter().all(|prefs| !prefs.tropical));
    }

    #[test]
    fn weather_layers_are_opt_in_and_saved_per_view() {
        let mut settings = Settings::from_json_lossy("{}");
        for prefs in &settings.weather_layers {
            assert!(!prefs.models && !prefs.model_show_radar);
            assert_eq!(prefs.forecast_model, super::ForecastModel::Hrrr);
            assert_eq!(prefs.model_product, super::ModelProduct::Reflectivity);
            assert_eq!((prefs.model_hour, prefs.model_opacity), (6, 80));
            assert!(!prefs.storm && !prefs.obs && !prefs.satellite && !prefs.tropical && !prefs.cameras && !prefs.plots);
            assert_eq!((prefs.band, prefs.opacity), (13, 40));
        }
        settings.weather_layers[0].models = true;
        settings.weather_layers[0].forecast_model = super::ForecastModel::EpsMean;
        settings.weather_layers[0].model_product = super::ModelProduct::Precipitation;
        settings.weather_layers[0].model_show_radar = true;
        settings.weather_layers[0].model_hour = 270;
        settings.weather_layers[0].model_opacity = 34;
        settings.weather_layers[0].storm = true;
        settings.weather_layers[0].cameras = true;
        settings.weather_layers[1].satellite = true;
        settings.weather_layers[1].tropical = true;
        settings.weather_layers[1].band = 9;
        settings.weather_layers[2].obs = true;
        settings.weather_layers[2].plots = true;
        let loaded = Settings::from_json_lossy(&serde_json::to_string(&settings).unwrap());
        assert_eq!(loaded.weather_layers, settings.weather_layers);
    }

    #[test]
    fn storm_track_controls_round_trip_and_older_settings_keep_defaults() {
        let older: super::PriorityRules = serde_json::from_str(r#"{"track_horizon_min":45}"#).unwrap();
        assert!(older.track_line && older.track_initial_point && older.track_time_points);
        assert!(!older.track_cone);
        let mut controls = older;
        controls.track_initial_point = false;
        controls.track_line = false;
        controls.track_cone = true;
        controls.track_time_points = false;
        controls.track_speed_unit = 1;
        let restored: super::PriorityRules = serde_json::from_str(&serde_json::to_string(&controls).unwrap()).unwrap();
        assert_eq!(restored, controls);
        assert_eq!(restored.format_track_speed(30.0), "56 km/h");
        controls.track_speed_unit = 2;
        assert_eq!(controls.format_track_speed(30.0), "30 kt");
    }

    use super::*;

    #[test]
    fn gis_style_fields_preserve_old_placefile_settings() {
        let old = r#"{"url":"gis:counties.zip","enabled":true,"opacity":0.7}"#;
        let mut config: PlacefileConfig = serde_json::from_str(old).unwrap();
        assert_eq!(config.gis_label_field, None);
        assert_eq!(config.gis_color_field, None);
        assert_eq!(config.gis_valid_start_field, None);
        assert_eq!(config.gis_valid_end_field, None);
        config.gis_label_field = Some("COUNTY".into());
        config.gis_color_field = Some("RISK".into());
        config.gis_valid_start_field = Some("FROM".into());
        config.gis_valid_end_field = Some("UNTIL".into());
        let restored: PlacefileConfig =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(restored, config);
    }

    #[test]
    fn field_history_is_stable_bounded_and_toggleable() {
        let mut settings = Settings::default();
        for n in 0..10 {
            settings.record_recent_field(&format!("field.{n}"));
        }
        settings.record_recent_field("field.5");
        assert_eq!(settings.recent_fields.len(), 8);
        assert_eq!(settings.recent_fields[0], "field.5");
        assert_eq!(
            settings
                .recent_fields
                .iter()
                .filter(|id| *id == "field.5")
                .count(),
            1
        );

        settings.toggle_favorite_field("mrms.mesh");
        assert_eq!(settings.favorite_fields, ["mrms.mesh"]);
        settings.toggle_favorite_field("mrms.mesh");
        assert!(settings.favorite_fields.is_empty());
    }

    #[test]
    fn atomic_write_replaces_an_existing_file() {
        let dir = std::env::temp_dir().join(format!(
            "hookecho-atomic-write-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        atomic_write(&path, b"first").unwrap();
        atomic_write(&path, b"second").unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        std::thread::scope(|scope| {
            for value in 0..8u8 {
                let path = &path;
                scope.spawn(move || atomic_write(path, &vec![value; 8192]).unwrap());
            }
        });
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(saved, vec![saved[0]; 8192]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn optional_alert_events_default_off_and_preserve_individual_choices() {
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        for settings in [Settings::default(), old] {
            assert!(settings.optional_alert_events.is_empty());
            for event in wxdata::alerts::OPTIONAL_EVENTS {
                assert!(!wxdata::alerts::event_enabled(event, &settings.optional_alert_events));
            }
        }
        let mut settings = Settings::default();
        settings.optional_alert_events.push("Gale Warning".into());
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.optional_alert_events, ["Gale Warning"]);
        assert!(wxdata::alerts::event_enabled("Gale Warning", &restored.optional_alert_events));
        assert!(!wxdata::alerts::event_enabled("Small Craft Advisory", &restored.optional_alert_events));
    }

    #[test]
    fn floating_warning_summary_defaults_off_and_preserves_choice() {
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        assert!(!Settings::default().show_warning_summary);
        assert!(!old.show_warning_summary);
        assert!(!Settings::from_json_lossy("{}").show_warning_summary);
        for enabled in [true, false] {
            let settings = Settings { show_warning_summary: enabled, ..Settings::default() };
            let restored = Settings::from_json_lossy(&serde_json::to_string(&settings).unwrap());
            assert_eq!(restored.show_warning_summary, enabled);
        }
    }

    #[test]
    fn rules_are_absent_from_old_settings_and_start_disabled() {
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        assert!(old.alert_rules.is_empty());

        let r = AlertRule::new(RuleTrigger::Rotation);
        assert!(!r.enabled, "a new rule must not start armed");
        assert_eq!(r.cooldown_min, 10);
        assert_eq!(r.threshold, Some(40.0));
        assert_eq!(r.title(), "Rotation");

        let mut s = Settings::default();
        s.alert_rules.push(r.clone());
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.alert_rules, vec![r]);
        // A trigger with no numeric meaning gets no threshold to be confused by.
        assert_eq!(AlertRule::new(RuleTrigger::Tds).threshold, None);
    }

    #[test]
    fn markers_get_distinct_ids_and_old_files_still_load() {
        // A settings file from before ids existed.
        let old: Settings = serde_json::from_str(
            r#"{"markers":[{"name":"Home","lat":35.3,"lon":-97.3},
                           {"name":"Home","lat":36.1,"lon":-96.9}]}"#,
        )
        .unwrap();
        assert_eq!(old.markers.len(), 2);
        assert!(old.markers.iter().all(|m| m.id.is_empty()));
        // Two places can share a name; ids are what tell them apart.
        let ids: Vec<String> = (0..64).map(|_| new_marker_id()).collect();
        assert!(ids.iter().all(|id| id.len() == 8));
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }

    #[test]
    fn field_probe_wind_units_are_independent_of_temperature_units() {
        let mut settings = Settings { temp_unit: TempUnit::Celsius, velocity_unit: VelocityUnit::Knots, ..Default::default() };
        let descriptor = crate::render::FieldLayer::RtmaGust10m.descriptor().unwrap();
        let value = settings.field_display_value(descriptor, 10.0);
        assert_eq!(value.units, "kt");
        assert!((value.value - 19.43844).abs() < 0.001);
        settings.temp_unit = TempUnit::Fahrenheit;
        settings.velocity_unit = VelocityUnit::MetersPerSecond;
        let value = settings.field_display_value(descriptor, 10.0);
        assert_eq!(value.units, "m/s");
        assert_eq!(value.value, 10.0);
    }

    #[test]
    fn physical_field_probes_share_legend_conversions() {
        let mut settings = Settings::default();
        let mesh = crate::render::FieldLayer::Mesh.descriptor().unwrap();
        let hail = settings.field_display_value(mesh, 25.4);
        assert_eq!(hail.units, "in");
        assert!((hail.value - 1.0).abs() < 0.001);
        settings.temp_unit = TempUnit::Celsius;
        let visibility = crate::render::FieldLayer::RtmaVisibility.descriptor().unwrap();
        let value = settings.field_display_value(visibility, 1000.0);
        assert_eq!(value.units, "km");
        assert!((value.value - 1.0).abs() < 0.001);
    }

    #[test]
    fn marker_editor_identity_survives_reordering_and_deletion() {
        let mut markers: Vec<Marker> = serde_json::from_str(
            r#"[{"id":"a","name":"Home","lat":35.0,"lon":-97.0},
                {"id":"b","name":"Home","lat":36.0,"lon":-96.0}]"#,
        ).unwrap();
        assert_eq!(marker_index(&markers, "b"), Some(1));
        markers.swap(0, 1);
        assert_eq!(marker_index(&markers, "b"), Some(0));
        markers.remove(0);
        assert_eq!(marker_index(&markers, "b"), None);
        assert_eq!(marker_index(&markers, "a"), Some(0));
    }

    #[test]
    fn quiet_pending_round_trips_and_defaults_empty() {
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        assert!(old.quiet_pending.is_empty());
        let mut s = Settings::default();
        s.quiet_pending
            .push(("Severe Thunderstorm Warning".into(), "Cleveland Co.".into()));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.quiet_pending, s.quiet_pending);
    }

    #[test]
    fn detector_tuning_survives_a_settings_file_that_predates_it() {
        // Settings written before the knobs existed must load with the shipped thresholds.
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        assert_eq!(old.detectors, DetectorTuning::default());
        assert_eq!(old.detectors.tbss_core_dbz, 60.0);

        let mut s = Settings::default();
        s.detectors.zdr_min_db = 2.5;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.detectors.zdr_min_db, 2.5);
    }

    #[test]
    fn field_opacity_roundtrips_and_defaults() {
        let mut s = Settings::default();
        assert!(s.field_opacity.is_empty(), "no entry = fully opaque");
        s.field_opacity.insert(crate::render::FieldLayer::Mrms, 0.4);
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.field_opacity
                .get(&crate::render::FieldLayer::Mrms)
                .copied(),
            Some(0.4)
        );
        // Old config files without the key still load.
        let bare: Settings = serde_json::from_str("{}").unwrap();
        assert!(bare.field_opacity.is_empty());
    }

    #[test]
    fn a_settings_file_from_the_coach_mark_era_still_loads() {
        // `coach_done` went away with the coach marks; every installed settings.json still has it.
        let s: Settings =
            serde_json::from_str(r#"{"coach_done": true, "setup_done": true}"#).unwrap();
        assert!(s.setup_done);
        assert_eq!(s.broadcast_safe_margin, 32);
        assert!(s.broadcast_clock_source);
        assert!(!s.broadcast_warning_crawl);
    }

    #[test]
    fn a_web_file_name_resolves_to_its_content() {
        let mut s = Settings::default();
        s.palettes.insert("REF".to_string(), "mine.pal".to_string());
        // Not in web_files yet: it is an ordinary path, whatever the platform makes of it.
        assert_eq!(
            s.palette_paths()[0].as_deref(),
            Some(std::path::Path::new("mine.pal"))
        );
        s.web_files
            .insert("mine.pal".to_string(), "Color: 5 255 0 0".to_string());
        let p = s.palette_paths()[0].clone().unwrap();
        assert_eq!(
            p.to_string_lossy(),
            format!("{}Color: 5 255 0 0", crate::colormap::INLINE_PREFIX)
        );
    }

    #[test]
    fn roundtrips() {
        let s = Settings {
            hints_seen: Vec::new(),
            web_files: BTreeMap::new(),
            #[cfg(target_arch = "wasm32")]
            browser_gis: BTreeMap::new(),
            reduce_motion: true,
            precip_tint: false,
            dual_pol_mask: DualPolMask::Off,
            custom_tile_url: String::new(),
            custom_tile_max_z: default_custom_tile_max_z(),
            custom_tile_attribution: String::new(),
            detectors: DetectorTuning::default(),
            alert_rules: Vec::new(),
            serve_token: String::new(),
            quiet_pending: Vec::new(),
            volume_cache_mb: 0,
            tile_disk_cache_mb: 0,
            map_quality: MapQuality::Auto,
            appearance_presets: BTreeMap::new(),
            linked_time_limit_seconds: None,
            link_satellite_times: false,
            workspaces: Vec::new(),
            seeded_workspaces: false,
            smooth_radar: false,
            share_card: true,
            broadcast_safe_margin: default_broadcast_margin(),
            broadcast_clock_source: true,
            broadcast_warning_crawl: false,
            broadcast_branding: String::new(),
            layer_order: Vec::new(),
            grid_order: Vec::new(),
            favorite_fields: vec!["mrms.mesh".into()],
            compact_shortcuts: default_compact_shortcuts(),
            recent_fields: vec!["mrms.composite-reflectivity".into()],
            radar_products: Vec::new(),
            mping_key: String::new(),
            etop_dbz: 30.0,
            default_site: "KFWS".to_string(),
            density: Density::Compact,
            accent: Some([255, 0, 128]),
            poll_interval_secs: 45,
            radar_feed: RadarFeed::Iem,
            radar_data_level: RadarDataLevel::LevelIII,
            beam_height_msl: true,
            beam_height_meters: true,
            theme: Theme::Synthwave,
            layout: Default::default(),
            phone_layout: crate::workspace_style::PhoneLayout::Arc,
            phone_on_desktop: true,
            phone_left_handed: true,
            phone_shortcuts: vec!["Layers".into(), "Places".into(), "Models".into()],
            colorway: Default::default(),
            touch_layout: Default::default(),
            radar_layout: Default::default(),
            toolbar: ToolbarPrefs {
                hidden: true,
                disabled: vec![ToolbarKey::Mrms, ToolbarKey::Spc],
                ..ToolbarPrefs::default()
            },
            radar_workspace: true,
            show_tdwr_sites: true,
            site_marker: SiteMarker::Focus,
            alert_style: AlertStyle::Thread,
            alert_opacity_pct: 42,
            alert_fade_zoom: 8.55,
            gate_filter_dbz: Some(-5.0),
            national_gate_dbz: Some(12.0),
            place_style: PlaceStyle::Classic,
            warning_track_minutes: 15,
            map_details: crate::basemap_style::MapDetailSettings::default(),
            weather_layers: Default::default(),
            pause_while_panning: false,
            source_animation_speeds: SourceAnimationSpeeds::default(),
            playback_hold_ms: DEFAULT_PLAYBACK_HOLD_MS,
            presets: vec!["KTLX".to_string(), "KOUN".to_string()],
            recent_sites: vec!["KTLX".to_string()],
            palettes: BTreeMap::from([("REF".to_string(), "/tmp/foo.pal".to_string())]),
            velocity_unit: VelocityUnit::Mph,
            temp_unit: TempUnit::Celsius,
            time_display: TimeDisplay::Utc,
            alignment_tolerance_minutes: Some(20),
            ui_scale: 1.2,
            sync_client_id: String::new(),
            sync_client_secret: String::new(),
            sync_enabled: false,
            share_position: true,
            share_name: "chaser".to_string(),
            share_relay: String::new(),
            share_video_url: String::new(),
            placefiles: vec![PlacefileConfig {
                url: "http://x/p.txt".to_string(),
                enabled: true,
                opacity: 1.0,
                gis_label_field: None,
                gis_color_field: None,
                gis_valid_start_field: None,
                gis_valid_end_field: None,
            }],
            markers: vec![Marker {
                id: new_marker_id(),
                name: "Home".to_string(),
                lat: 35.3,
                lon: -97.5,
                icon: Some("home.png".to_string()),
                alert_radius_mi: 20.0,
                video_url: String::new(),
                home: true,
            }],
            dealias_velocity: true,
            full_coverage_radar: true,
            mapbox_key: "pk.test".to_string(),
            tempest_token: String::new(),
            wu_key: String::new(),
            synoptic_token: String::new(),
            field_opacity: Default::default(),
            airnow_key: String::new(),
            windy_key: String::new(),
            youtube_key: String::new(),
            field_mill_url: String::new(),
            maptiler_key: "mt.test".to_string(),
            start_view: Some(StartView {
                site: "KFWS".to_string(),
                x: 0.3,
                y: 0.4,
                zoom: 8.0,
            }),
            lightning_minutes: default_lightning_minutes(),
            glm_goes_west: false,
            abi_scene: wxdata::abi::Scene::default(),
            spotter_range_km: default_spotter_range_km(),
            spotter_max_age_minutes: 0,
            alert_sound: false,
            ntfy_topic: "hookecho-test".to_string(),
            discord_webhook: String::new(),
            slack_webhook: String::new(),
            matrix_homeserver: String::new(),
            matrix_room: String::new(),
            matrix_token: String::new(),
            mqtt_host: String::new(),
            mqtt_port: default_mqtt_port(),
            mqtt_tls: false,
            mqtt_user: String::new(),
            mqtt_pass: String::new(),
            mqtt_prefix: default_mqtt_prefix(),
            strikes_topic: String::new(),
            mqtt_discovery: false,
            mqtt_local_warnings: false,
            background_alerts: false,
            android_vibration_only: false,
            pack_hires_dem: false,
            pack_include_vector: true,
            pack_include_satellite: false,
            alert_polygons: Vec::new(),
            plugins: Vec::new(),
            close_to_tray: true,
            bookmarks: vec![Bookmark {
                name: "Storm".to_string(),
                site: "KTLX".to_string(),
                x: 0.3,
                y: 0.4,
                zoom: 9.0,
                time_secs: Some(1_600_000_000),
                span_min: 60,
            }],
            anthropic_key: "sk-test".to_string(),
            lightning_alarm: true,
            speak_warnings: true,
            piper_path: String::new(),
            piper_voice: String::new(),
            piper_download_voice: String::new(),
            speak_position: false,
            rain_alerts: true,
            forecast_reminders: Default::default(),
            rain_sound: AlertSound::Ding,
            setup_done: true,
            radar_lesson: String::new(),
            desktop_notify: false,
            chase_log: false,
            route_endpoint: String::new(),
            battery_saver: false,
            ntfy_snapshot: false,
            alert_follow_gps: false,
            gps_autoconnect: false,
            quiet_hours: false,
            quiet_start_hour: 22,
            quiet_end_hour: 7,
            alert_min_escalation: 0,
            priority_rules: PriorityRules::default(),
            show_warning_summary: false,
            optional_alert_events: Vec::new(),
            alert_rollup_threshold: default_alert_rollup_threshold(),
            alert_rollup_window_min: default_alert_rollup_window_min(),
            scan_chime: false,
            scan_sound: AlertSound::Ding,
            warn_sound: AlertSound::Siren,
            storm_warn_sound: AlertSound::StormChime,
            tds_sound: AlertSound::Custom("/tmp/tds.wav".to_string()),
            rotation_sound: AlertSound::Siren,
            lightning_sound: AlertSound::Alarm,
            emergency_sound: AlertSound::Alarm,
            alert_volume: 0.7,
            live_loop_frames: 12,
            live_loop_minutes: None,
            web_radar_memory_mib: 768,
            basemap: "carto-dark".to_string(),
            overlays_on: Some(vec!["Alerts".to_string(), "Wind".to_string()]),
            window: None,
            last_view: Some(StartView {
                site: "KOUN".to_string(),
                x: 0.2,
                y: 0.4,
                zoom: 7.5,
            }),
            nwr_streams: vec![NwrStream {
                name: "KEC55 Norman".into(),
                url: "https://example.invalid/nwr.mp3".into(),
            }],
            mute_alerts: true,
            keybinds: vec![crate::hotkeys::Binding {
                shortcut: egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::K),
                action: crate::hotkeys::BindableAction::Palette(
                    crate::app::PaletteAction::SetMoment(wxdata::level2::Moment::Velocity, true),
                ),
            }],
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
        let mut old = serde_json::to_value(&s).unwrap();
        old.as_object_mut().unwrap().remove("storm_warn_sound");
        let restored: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(restored.storm_warn_sound, AlertSound::Eas);
        let mut old = serde_json::to_value(&s).unwrap();
        old.as_object_mut().unwrap().remove("full_coverage_radar");
        let restored: Settings = serde_json::from_value(old).unwrap();
        assert!(restored.full_coverage_radar);
    }

    #[test]
    fn linked_radar_alignment_is_limited_by_default_but_can_be_disabled() {
        assert_eq!(Settings::default().linked_time_limit_seconds, Some(120));
        let old: Settings = serde_json::from_str(r#"{"default_site":"KTLX"}"#).unwrap();
        assert_eq!(old.linked_time_limit_seconds, Some(120));
        let disabled: Settings = serde_json::from_str(
            r#"{"linked_time_limit_seconds":null}"#,
        ).unwrap();
        assert_eq!(disabled.linked_time_limit_seconds, None);
    }

    #[test]
    fn quiet_hours_window_wraps_midnight() {
        let mut s = Settings {
            quiet_hours: true,
            quiet_start_hour: 22,
            quiet_end_hour: 7,
            ..Settings::default()
        };
        assert!(s.in_quiet_hours(23) && s.in_quiet_hours(0) && s.in_quiet_hours(6));
        assert!(!s.in_quiet_hours(7), "the end hour is already awake");
        assert!(!s.in_quiet_hours(21) && !s.in_quiet_hours(12));
        // A window inside one day.
        s.quiet_start_hour = 9;
        s.quiet_end_hour = 17;
        assert!(s.in_quiet_hours(9) && s.in_quiet_hours(16) && !s.in_quiet_hours(17));
        // Equal bounds is no window, not all day.
        s.quiet_end_hour = 9;
        assert!(!s.in_quiet_hours(9) && !s.in_quiet_hours(3));
        // And off is off.
        s.quiet_hours = false;
        s.quiet_start_hour = 0;
        s.quiet_end_hour = 23;
        assert!(!s.in_quiet_hours(5));
    }

    #[test]
    fn bundle_inlines_and_restores_palettes() {
        // A bundle with an inlined .pal should restore to a local path whose file has that text.
        let json = r#"{
            "settings": {"default_site":"KFWS","theme":"Magma","markers":[{"name":"H","lat":1.0,"lon":2.0}]},
            "palette_files": {"REF":"; test palette\nStep: 5\n"}
        }"#;
        let dir = std::env::temp_dir().join(format!("hookecho-bundle-test-{}", std::process::id()));
        let s = Settings::import_bundle_in(json, Some(&dir)).expect("import");
        assert_eq!(s.default_site, "KFWS");
        assert_eq!(s.theme, Theme::Dark); // "Magma" is aliased onto Dark
        let ref_path = s.palettes.get("REF").expect("REF palette path set");
        let text = std::fs::read_to_string(ref_path).expect("palette file written");
        assert!(text.contains("test palette"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn desktop_palette_bundle_round_trips_without_a_filesystem() {
        let json = r#"{"settings":{"palettes":{"REF":"/other/machine/ref.pal"}},
            "palette_files":{"REF":"Step: 5\nColor: 0 0 0 0\nColor: 80 255 255 255\n"}}"#;
        let imported = Settings::import_bundle_in(json, None).unwrap();
        let name = &imported.palettes["REF"];
        assert!(imported.web_files[name].contains("Color: 80"));
        assert!(imported.palette_paths()[0].as_ref().unwrap().to_string_lossy()
            .starts_with(crate::colormap::INLINE_PREFIX));
        let saved = serde_json::to_string(&imported).unwrap();
        let reloaded: Settings = serde_json::from_str(&saved).unwrap();
        let exported = reloaded.export_bundle().unwrap();
        let bundle: SettingsBundle = serde_json::from_str(&exported).unwrap();
        assert_eq!(bundle.palette_files["REF"], imported.web_files[name]);
        assert_eq!(Settings::import_bundle_in(&exported, None).unwrap().palette_paths(), imported.palette_paths());
        let invalid = json.replace("\"REF\":\"Step", "\"../REF\":\"Step");
        assert!(Settings::import_bundle_in(&invalid, None).is_err());
    }

    #[test]
    fn bundle_rejects_palette_paths() {
        let json = r#"{
            "settings": {"default_site":"KFWS"},
            "palette_files": {"../../outside":"Step: 5"}
        }"#;
        assert!(Settings::import_bundle(json).is_err());
    }

    #[test]
    fn imported_plugins_require_local_activation() {
        let mut original = Settings::default();
        original.plugins.push(PluginConfig {
            name: "Shared overlay".into(), command: "untrusted-command".into(),
            args: vec!["--example".into()], refresh_secs: 30,
            enabled: true, manifest: PluginManifest::default(),
        });
        let bundle = original.export_bundle().unwrap();
        let imported = Settings::import_bundle(&bundle).unwrap();
        assert!(!imported.plugins[0].enabled);
        assert_eq!(imported.plugins[0].command, "untrusted-command");
        assert_eq!(imported.plugins[0].args, ["--example"]);
        // Loading this machine's own settings still preserves its explicit permission.
        let local: Settings = serde_json::from_str(&serde_json::to_string(&original).unwrap()).unwrap();
        assert!(local.plugins[0].enabled);
    }

    #[test]
    fn an_unknown_overlay_name_does_not_take_the_file_down_with_it() {
        // A file written by a newer build, carrying a layer this one has never heard of. The rest
        // of the settings must survive: `Settings::load` falls back to defaults on a parse error,
        // so a strict enum here would silently reset the user's whole configuration.
        let json = r#"{"default_site":"KDMX","overlays_on":["Alerts","Teleportation"]}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.default_site, "KDMX");
        assert_eq!(s.overlays_on.unwrap(), vec!["Alerts", "Teleportation"]);
    }

    #[test]
    fn no_layers_and_no_record_of_layers_are_different_things() {
        // The whole reason `overlays_on` is an Option. An empty list is a user who turned
        // everything off and expects it to stay off; a missing key is a fresh install, where the
        // app's own defaults have to win. Collapsing the two booted every new user with a blank
        // map, or resurrected a layer they had just switched off.
        let none: Settings = serde_json::from_str(r#"{"default_site":"KDMX"}"#).unwrap();
        assert_eq!(none.overlays_on, None);
        let empty: Settings =
            serde_json::from_str(r#"{"default_site":"KDMX","overlays_on":[]}"#).unwrap();
        assert_eq!(empty.overlays_on, Some(Vec::new()));
    }

    #[test]
    fn a_window_size_is_remembered_and_an_old_file_still_loads() {
        // Written by a build that predates the key: no window, so the built-in 1280x800 stands.
        let old: Settings = serde_json::from_str(r#"{"default_site":"KDMX"}"#).unwrap();
        assert_eq!(old.window, None);
        // `maximized` has its own default, so a file written before that field existed is fine too.
        let s: Settings =
            serde_json::from_str(r#"{"window":{"width":1600.0,"height":900.0}}"#).unwrap();
        let w = s.window.unwrap();
        assert_eq!((w.width, w.height, w.maximized), (1600.0, 900.0, false));
        // And it round-trips, which is what the save path relies on.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.window, s.window);
    }

    #[test]
    fn temp_unit_converts_from_celsius() {
        assert_eq!(TempUnit::Celsius.from_c(21.0), 21.0);
        assert!((TempUnit::Fahrenheit.from_c(0.0) - 32.0).abs() < 1e-4);
        assert!((TempUnit::Fahrenheit.from_c(-40.0) + 40.0).abs() < 1e-4);
    }

    #[test]
    fn beam_height_reference_units_and_settings_roundtrip() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.beam_height_label(3280.84, Some(500.0)), "3281 ft ARL");
        s.beam_height_meters = true;
        assert_eq!(s.beam_height_label(3280.84, Some(500.0)), "1000 m ARL");
        s.beam_height_msl = true;
        assert_eq!(s.beam_height_label(3280.84, Some(500.0)), "1500 m MSL");
        assert_eq!(s.beam_height_label(3280.84, None), "unavailable MSL");
        let restored: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(restored.beam_height_msl && restored.beam_height_meters);
    }

    #[test]
    fn tolerates_unknown_and_missing_fields() {
        // An old/newer config: extra field, and a missing one that should default.
        let json = r#"{"default_site":"KDMX","future_field":true}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.default_site, "KDMX");
        assert_eq!(s.poll_interval_secs, 30, "missing field defaults");
        assert_eq!(s.radar_feed, RadarFeed::Automatic, "older settings keep live-first behavior");
        assert_eq!(s.radar_data_level, RadarDataLevel::Auto);
        assert!(!s.android_vibration_only);
    }

    /// The Android alert service (`android/app/src/main/kotlin/.../AlertService.kt`) parses
    /// settings.json by hand, in another language, with no compiler to tell it when a field is
    /// renamed here. This test is that compiler: rename one of these and it fails, loudly,
    /// pointing at the Kotlin that has to change with it.
    #[test]
    fn kotlin_alert_service_field_names_survive() {
        let json = serde_json::to_string(&Settings {
            markers: vec![Marker {
                id: new_marker_id(),
                name: "Home".to_string(),
                lat: 35.0,
                lon: -97.0,
                icon: None,
                alert_radius_mi: crate::settings::default_alert_radius_mi(),
                video_url: String::new(),
                home: false,
            }],
            alert_polygons: vec![AlertPolygon {
                name: "Farm".to_string(),
                ring: vec![[-97.0, 35.0], [-96.9, 35.0], [-96.9, 35.1]],
            }],
            background_alerts: true,
            android_vibration_only: true,
            ..Settings::default()
        })
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["background_alerts"], serde_json::json!(true));
        assert_eq!(v["android_vibration_only"], serde_json::json!(true));
        let m = &v["markers"][0];
        for key in ["name", "lat", "lon", "alert_radius_mi", "home"] {
            assert!(
                m.get(key).is_some(),
                "AlertService.kt reads markers[].{key}"
            );
        }
        let z = &v["alert_polygons"][0];
        for key in ["name", "ring"] {
            assert!(
                z.get(key).is_some(),
                "AlertService.kt reads alert_polygons[].{key}"
            );
        }
        assert_eq!(
            z["ring"][0][0],
            serde_json::json!(-97.0),
            "Nws.kt reads ring vertices as [lon, lat]"
        );
    }

    /// The bug this was written for: one bad enum value used to discard the entire settings file.
    #[test]
    fn one_unreadable_value_does_not_discard_the_whole_file() {
        // `theme` serialises as "Light"; lowercase is not a valid variant. Everything else here
        // is perfectly good and must survive.
        let text = r#"{
            "theme": "light",
            "mapbox_key": "kept",
            "ui_scale": 1.25,
            "smooth_radar": true
        }"#;
        let s = Settings::from_json_lossy(text);
        assert_eq!(s.mapbox_key, "kept", "a good key was thrown away");
        assert!((s.ui_scale - 1.25).abs() < 1e-6);
        assert!(s.smooth_radar);
        // Only the unreadable field falls back.
        assert_eq!(s.theme, Theme::default());
    }

    #[test]
    fn a_good_file_is_unchanged_and_a_broken_one_still_loads() {
        let original = Settings {
            mapbox_key: "abc".to_string(),
            ui_scale: 1.1,
            ..Default::default()
        };
        let text = serde_json::to_string(&original).unwrap();
        let round = Settings::from_json_lossy(&text);
        assert_eq!(round.mapbox_key, "abc");
        assert!((round.ui_scale - 1.1).abs() < 1e-6);

        // Not an object at all, and not even JSON: defaults, no panic.
        assert_eq!(Settings::from_json_lossy("[1,2,3]").mapbox_key, "");
        assert_eq!(Settings::from_json_lossy("not json").mapbox_key, "");
    }

    /// Unknown keys were already tolerated and must stay that way — a settings file written by a
    /// newer build has to open in an older one.
    #[test]
    fn unknown_keys_are_still_ignored() {
        let s = Settings::from_json_lossy(r#"{"mapbox_key":"x","a_field_from_the_future":42}"#);
        assert_eq!(s.mapbox_key, "x");
    }

    #[test]
    fn old_track_age_default_migrates_once() {
        let mut old = Settings::from_json_lossy(r#"{"priority_rules":{"track_age_min":5}}"#);
        assert_eq!(old.priority_rules.track_age_default_version, 0);
        assert!(old.priority_rules.migrate_track_age_default());
        assert_eq!(old.priority_rules.track_age_min, 30);
        old.priority_rules.track_age_min = 5;
        assert!(!old.priority_rules.migrate_track_age_default());
        assert_eq!(old.priority_rules.track_age_min, 5);
    }
}

#[cfg(test)]
mod deletion_undo_tests {
    use super::*;
    #[test]
    fn restored_marker_keeps_identity_and_other_markers_edits() {
        let mut settings = Settings::from_json_lossy(r#"{"markers":[{"id":"a","name":"First","lat":35.0,"lon":-97.0},{"id":"b","name":"Second","lat":36.0,"lon":-98.0}]}"#);
        let deleted = settings.markers.remove(0);
        settings.markers[0].name = "Edited after deletion".into();
        assert!(restore_deleted_marker(&mut settings.markers, 0, deleted.clone()));
        assert_eq!(settings.markers[0], deleted);
        assert_eq!(settings.markers[1].name, "Edited after deletion");
        assert!(!restore_deleted_marker(&mut settings.markers, 0, deleted));
        assert_eq!(settings.markers.len(), 2);
    }
}

#[cfg(test)]
mod spotter_timeframe_tests {
    use super::*;

    #[test]
    fn spotter_age_filter_defaults_and_round_trips() {
        let legacy = Settings::from_json_lossy("{}");
        assert_eq!(legacy.spotter_max_age_minutes, 0);
        let configured = Settings::from_json_lossy(r#"{"spotter_max_age_minutes":15}"#);
        assert_eq!(configured.spotter_max_age_minutes, 15);
        let saved = serde_json::to_string(&configured).unwrap();
        let restored = Settings::from_json_lossy(&saved);
        assert_eq!(restored.spotter_max_age_minutes, 15);
    }
}

#[cfg(test)]
mod standalone_profile_tests {
    use super::{AlertSound, Settings};

    #[test]
    fn mqtt_local_warnings_require_opt_in_even_when_mqtt_is_configured() {
        let legacy = Settings::from_json_lossy(r#"{"mqtt_host":"mqtt.lan"}"#);
        assert!(!legacy.mqtt_local_warnings);
        let configured = Settings { mqtt_local_warnings: true, ..legacy };
        let text = serde_json::to_string(&configured).unwrap();
        assert!(Settings::from_json_lossy(&text).mqtt_local_warnings);
    }

    #[test]
    fn only_warning_settings_default_to_the_attention_signal() {
        for s in [Settings::default(), Settings::from_saved_profile(Some("{}"), false)] {
            assert_eq!(s.warn_sound, AlertSound::Eas);
            assert_eq!(s.storm_warn_sound, AlertSound::Eas);
            assert_eq!(s.emergency_sound, AlertSound::Eas);
            for other in [s.scan_sound, s.tds_sound, s.lightning_sound, s.rotation_sound, s.rain_sound] {
                assert_ne!(other, AlertSound::Eas);
            }
        }
        assert_eq!(AlertSound::Eas.non_warning(), &AlertSound::Chime);
        let old = r#"{"warn_sound":"Chime","storm_warn_sound":"StormChime","emergency_sound":"Eas","mute_alerts":true}"#;
        let loaded = Settings::from_saved_profile(Some(old), false);
        assert!(loaded.mute_alerts);
        if cfg!(feature = "lightweight-viewer") {
            assert_eq!(loaded.warn_sound, AlertSound::Eas);
            assert_eq!(loaded.storm_warn_sound, AlertSound::Eas);
        } else {
            assert_eq!(loaded.warn_sound, AlertSound::Chime);
        }
        let edited = old.replace(r#""Chime""#, r#""Alarm""#);
        let loaded = Settings::from_saved_profile(Some(&edited), false);
        assert_eq!(loaded.warn_sound, AlertSound::Alarm);
        assert_eq!(loaded.storm_warn_sound, AlertSound::StormChime);
    }

    #[test]
    fn fresh_profiles_use_radar_zeta_by_default() {
        let standalone = Settings::from_saved_profile(None, true);
        assert!(standalone.radar_workspace);
        assert_eq!(standalone.mqtt_prefix, "hookecho-radar-workspace");
        assert!(standalone.basemap.is_empty());
        let ordinary = Settings::from_saved_profile(None, false);
        assert!(ordinary.radar_workspace);
        assert_eq!(serde_json::to_value(ordinary).unwrap(), serde_json::to_value(Settings::default()).unwrap());
    }

    #[test]
    fn phone_layout_survives_reload_independently_of_desktop_and_theme() {
        use crate::workspace_style::{Colorway, Layout, PhoneLayout};
        let mut saved = Settings::from_json_lossy(r#"{"layout":"Prism","colorway":"Dusk"}"#);
        assert_eq!(saved.phone_layout, PhoneLayout::Midnight);
        assert!(!saved.phone_on_desktop);
        saved.phone_on_desktop = true;
        assert!(!saved.phone_left_handed);
        assert!(saved.phone_shortcuts.is_empty());
        saved.phone_left_handed = true;
        saved.phone_shortcuts = vec!["Layers".into(), "Places".into(), "Models".into()];
        for layout in PhoneLayout::ALL {
            saved.phone_layout = layout;
            let json = serde_json::to_string(&saved).unwrap();
            let restored = Settings::from_saved_profile(Some(&json), false);
            assert_eq!(restored.phone_layout, layout);
            assert!(restored.phone_on_desktop);
            assert!(restored.phone_left_handed);
            assert_eq!(restored.phone_shortcuts, saved.phone_shortcuts);
            let expected = if cfg!(feature = "lightweight-viewer") {
                Layout::Sweep
            } else {
                Layout::Prism
            };
            assert_eq!(restored.layout, expected);
            assert_eq!(restored.colorway, Colorway::Dusk);
        }
    }

    #[test]
    fn saved_layout_choice_overrides_the_new_default() {
        assert!(Settings::from_json_lossy("{}").radar_workspace);
        assert!(!Settings::from_saved_profile(Some(r#"{"radar_workspace":false}"#), false).radar_workspace);
    }

    #[test]
    fn saved_standalone_preferences_override_launcher_defaults() {
        for workspace in [false, true] {
            let saved = Settings {
                radar_workspace: workspace,
                basemap: "dark".into(),
                live_loop_frames: 21,
                mqtt_prefix: "my-existing-prefix".into(),
                ..Settings::default()
            };
            let text = serde_json::to_string(&saved).unwrap();
            let restored = Settings::from_saved_profile(Some(&text), true);
            assert_eq!(serde_json::to_value(restored).unwrap(), serde_json::to_value(saved).unwrap());
        }
    }
}

#[cfg(test)]
mod source_animation_tests {
    use super::*;
    #[test]
    fn source_speeds_switch_round_trip_and_keep_mixed_speed() {
        use AnimationSource as S;
        let mut speeds = SourceAnimationSpeeds::default();
        speeds.set(S::Satellite, 2.0);
        assert_eq!(speeds.switch(Some(S::Radar), Some(S::Satellite), 9.0), 2.0);
        assert_eq!(speeds.switch(Some(S::Satellite), Some(S::Radar), 3.0), 9.0);
        assert_eq!(speeds.get(S::Satellite), 3.0);
        assert_eq!(speeds.switch(Some(S::Radar), None, 7.0), 7.0);
        assert_eq!(speeds.switch(None, Some(S::Satellite), 12.0), 3.0);
        let saved = serde_json::to_string(&speeds).unwrap();
        let restored: SourceAnimationSpeeds = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, speeds);
    }
    #[test]
    fn fresh_and_partial_settings_default_to_six_radar_frames_at_ten_fps() {
        use AnimationSource as S;
        for settings in [Settings::default(), Settings::from_json_lossy("{}"),
            Settings::from_json_lossy(r#"{"source_animation_speeds":{"satellite":7}}"#)] {
            assert_eq!((settings.live_loop_minutes, settings.live_loop_frames), (None, 6));
            assert_eq!(settings.source_animation_speeds.get(S::Radar), 10.0);
            assert_eq!(settings.playback_end_hold(), std::time::Duration::from_secs(2));
        }
        for source in [S::Mrms, S::Satellite, S::Forecasts] {
            assert_eq!(SourceAnimationSpeeds::default().get(source), 8.0);
        }
    }
    #[test]
    fn saved_radar_preferences_survive_the_new_defaults() {
        let saved = Settings::from_json_lossy(r#"{"live_loop_minutes":15,"live_loop_frames":14,
            "source_animation_speeds":{"radar":8},"playback_hold_ms":0}"#);
        assert_eq!((saved.live_loop_minutes, saved.live_loop_frames), (Some(15), 14));
        assert_eq!(saved.source_animation_speeds.get(AnimationSource::Radar), 8.0);
        assert!(saved.playback_end_hold().is_zero());
    }
    #[test]
    fn saved_source_speeds_survive_partial_settings() {
        use AnimationSource as S;
        let legacy = Settings::from_json_lossy(r#"{"source_animation_speeds":{"radar":1,"satellite":7}}"#).source_animation_speeds;
        assert_eq!(legacy.get(S::Radar), 1.0);
        assert_eq!(legacy.get(S::Mrms), 8.0);
        assert_eq!(legacy.get(S::Satellite), 7.0);
        assert_eq!(legacy.get(S::Forecasts), 8.0);
    }
    #[test]
    fn source_speeds_sanitize_nonfinite_and_extremes() {
        let mut speeds = SourceAnimationSpeeds::default();
        for (input, expected) in [(f32::NAN, 8.0), (f32::INFINITY, 8.0), (f32::NEG_INFINITY, 8.0), (-2.0, 0.5), (35.0, 20.0), (2.5, 2.5)] {
            speeds.set(AnimationSource::Mrms, input);
            assert_eq!(speeds.get(AnimationSource::Mrms), expected);
        }
        let loaded: SourceAnimationSpeeds = serde_json::from_str(r#"{"radar":-20,"satellite":100}"#).unwrap();
        assert_eq!(loaded.get(AnimationSource::Radar), 0.5);
        assert_eq!(loaded.get(AnimationSource::Satellite), 20.0);
        assert_eq!(loaded.get(AnimationSource::Forecasts), 8.0);
    }
}

#[cfg(test)]
mod tdwr_marker_tests {
    use super::Settings;
    use wxdata::sites::{self, Network};

    #[test]
    fn tdwr_marker_default_preserves_old_settings_and_saves_false() {
        assert!(Settings::default().show_tdwr_sites);
        let legacy = Settings::from_json_lossy(r#"{"default_site":"KFWS"}"#);
        assert!(legacy.show_tdwr_sites);
        let hidden = Settings {
            show_tdwr_sites: false,
            ..legacy
        };
        let saved = serde_json::to_string(&hidden).unwrap();
        let restored = Settings::from_json_lossy(&saved);
        assert!(!restored.show_tdwr_sites);
        assert_eq!(restored.default_site, "KFWS");
    }

    #[test]
    fn tdwr_marker_filter_uses_network_membership_without_changing_catalog() {
        let settings = Settings {
            show_tdwr_sites: false,
            ..Settings::default()
        };
        let mut hidden = 0;
        for site in sites::all() {
            let network = sites::network(site.id);
            let visible = settings.radar_site_marker_visible(network);
            assert_eq!(visible, network != Network::Tdwr);
            if !visible {
                hidden += 1;
                assert!(
                    sites::site_by_id(site.id).is_some(),
                    "hidden markers remain selectable from the site catalog"
                );
            }
        }
        assert_eq!(hidden, wxdata::tdwr::SITES.len());
        assert!(hidden > 0);
        for network in [Network::Nexrad, Network::Dwd, Network::Opera] {
            assert!(settings.radar_site_marker_visible(network));
        }
        assert!(Settings::default().radar_site_marker_visible(Network::Tdwr));
        // An unregistered T-prefixed identifier is not classified as a TDWR by the registry.
        assert!(settings.radar_site_marker_visible(sites::network("T___")));
    }
}

impl Settings {
    pub(crate) fn ordered_fields(&self) -> impl DoubleEndedIterator<Item = crate::render::FieldLayer> + '_ {
        use crate::render::FieldLayer;
        let saved = &self.grid_order;
        let standard = FieldLayer::draw_order().filter(move |f| !saved.iter().any(|s| s == f.slug()));
        let raised = saved.iter().enumerate().filter_map(move |(i, slug)| {
            if saved[..i].contains(slug) { return None; }
            FieldLayer::from_slug(slug)
        });
        standard.chain(raised)
    }
}

#[test]
fn raised_grids_preserve_unknown_and_duplicate_free_rendering() {
    use crate::render::FieldLayer;
    let mut prefs = Settings::default();
    let first = FieldLayer::draw_order().next().unwrap();
    prefs.grid_order = vec![first.slug().into(), "future".into(), first.slug().into()];
    assert_eq!(prefs.ordered_fields().count(), FieldLayer::draw_order().count());
    assert_eq!(prefs.ordered_fields().next_back(), Some(first));
}
