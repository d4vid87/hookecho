use super::*;

/// Background overlay fetch results.
pub(super) enum OverlayMsg {
    ChaserVideo { url: String, requested: Instant, result: Result<wxdata::youtube::Status, String> },
    Alerts(Vec<GeoFeature>, AlertCoverage),
    /// Last run's alert overlay, read from disk off the launch path. Applied only if no live
    /// fetch has landed yet; it seeds the known-warning ids either way, so a restart mid-event
    /// doesn't re-banner and re-speak warnings already on the map.
    AlertSeed(Vec<GeoFeature>),
    /// WPC coded surface analysis (fronts + pressure centers).
    Fronts(wxdata::fronts::SurfaceAnalysis),
    JetStream(Box<jet_stream::JetStream>),
    Outlook(u8, wxdata::spc::OutlookKind, wxdata::spc::OutlookLayer),
    FireWeather(u8, wxdata::fire_weather::Kind, Vec<GeoFeature>),
    Cpc(wxdata::cpc::Period, wxdata::cpc::Variable, Vec<GeoFeature>),
    Mds(Vec<GeoFeature>),
    Watches(Vec<GeoFeature>),
    /// WPC Winter Storm Severity Index polygons for a day.
    Wssi(u8, Vec<GeoFeature>),
    WinterProb(u8, wxdata::winter_prob::Kind, Vec<GeoFeature>),
    /// WPC Excessive Rainfall Outlook polygons for a day.
    Ero(u8, Option<String>, Vec<GeoFeature>),
    EroIssues(Vec<wxdata::ero::ArchiveIssue>),
    /// mPING crowd precipitation-type reports.
    Mping(Vec<wxdata::mping::Report>),
    /// Pilot reports within the fetched bbox.
    Pireps(Vec<wxdata::aviation::Pirep>),
    /// Hurricane-hunter flight-track observations.
    Recon(Vec<wxdata::recon::HdobOb>),
    /// Storm cells for a specific site (dropped if the active site changed meanwhile).
    Cells(String, Vec<Cell>),
    /// A fetched placefile keyed by its URL.
    Placefile(String, wxdata::placefile::Placefile),
    /// The latest grid for a national field layer (mosaic, rotation, MESH, AzShear, lightning).
    Field(crate::render::FieldLayer, wxdata::mrms::MrmsField),
    /// A registry-backed grid. Unmigrated fields continue through `Field` above.
    RegisteredField(
        crate::render::FieldLayer,
        wxdata::field::FieldFrame,
        Option<wxdata::mrms::MrmsField>,
    ),
    MrmsHistory(crate::render::FieldLayer, Option<DateTime<Utc>>, DateTime<Utc>),
    MrmsMeasurement(crate::render::FieldLayer, wxdata::field::FieldFrame),
    /// A registry-backed grid owned by one pane (satellite or single-site radar).
    PaneField(usize, crate::render::FieldLayer, wxdata::field::FieldFrame, Option<wxdata::mrms::MrmsField>),
    PaneRgb(usize, crate::render::FieldLayer, wxdata::abi::RgbImage),
    /// A model-difference grid plus the two valid times it compared, for the layer's own row.
    ModelDiff(wxdata::field::FieldFrame, (String, String)),
    GefsDistribution(wxdata::global::GefsPointPlume),
    GefsPostage(wxdata::global::GefsPostageStamps),
    /// `(0 °C, −20 °C)` level heights above sea level, in metres, at the active radar.
    FreezingLevels(String, FreezingLevels),
    /// Local storm reports: live trailing window (`None`) or an archive bucket (feature CC).
    StormReports(Option<i64>, Vec<wxdata::spc::StormReport>),
    /// Live Spotter Network positions (CONUS-wide; filtered to the active site at draw time).
    Spotters(Vec<wxdata::spotters::Spotter>),
    RadarSiteStatus(wxdata::radar_status::Report),
    /// ProbSevere per-storm probability polygons.
    ProbSevere(Vec<GeoFeature>),
    /// HRRR wind components for the particle layer.
    ///
    /// Deliberately not an [`OverlayMsg::Field`]: `spawn_overlay` runs `decimated` on every
    /// `Field` message, and `decimated` **max-pools**. That is right for reflectivity and wrong
    /// for a signed vector component — it would bias u and v independently toward positive, i.e.
    /// a phantom northeasterly drift. Boxed because a pair of CONUS grids is ~11 MB and this enum
    /// is moved by value through the channel.
    Wind(Box<crate::wind_draw::WindField>),
    /// Nearest-station observations for a site (or an error string).
    Obs(String, Result<wxdata::obs::StationObs, String>),
    SensorHrrr(String, Vec<wxdata::hrrr::PointTemperature>),
    SensorRtma(String, Vec<wxdata::rtma::PointTemperature>),
    SensorGfs(String, Vec<wxdata::global::PointTemperature>),
    PointHrrr(String, Vec<wxdata::hrrr::PointTemperature>),
    PointRtma(String, Vec<wxdata::rtma::PointTemperature>),
    PointGfs(String, Vec<wxdata::global::PointTemperature>),
    /// VAD wind profile for a site.
    Vwp(String, Vec<wxdata::level3::VwpLevel>),
    /// Archived warning revisions for a bounded window and its request slot.
    ArchiveWarnings(i64, usize, wxdata::archive_warnings::WarningWindow),
    /// Surface observations (METAR station plots) for the requested bbox (feature U).
    Metar(
        Vec<wxdata::metar::SurfaceOb>,
        std::collections::HashMap<String, String>,
    ),
    /// FAA camera sites for the requested bbox.
    Webcams(Vec<wxdata::webcams::CamSite>),
    /// Wildfire perimeters + incident points for the requested bbox.
    FirePerimeters(Vec<GeoFeature>),
    FireIncidents(Vec<wxdata::wfigs::FireIncident>),
    /// AirNow AQI observations for the requested bbox.
    Aqi(Vec<wxdata::airnow::AqiOb>),
    /// Live surface stations for the telemetry cards.
    Stations(Vec<wxdata::stations::StationOb>),
    /// The current PPEF electric-field table (ionospheric, mV/m).
    Ppef(wxdata::efield::Ppef),
    /// Highway cameras for the requested bbox.
    DotCams(Vec<wxdata::dotcams::DotCam>),
    /// Newest reading from a configured ground field mill (kV/m).
    Mill(f32),
    /// NWS damage-survey points and surveyed tracks for the requested bbox + storm day.
    Dat(DamageSurveyKey, Vec<wxdata::dat::DamagePoint>, Vec<wxdata::dat::DamageTrack>),
    /// A plugin or placefile that failed to load, with why (shown in the manager window).
    PlacefileError(String, String),
    /// A finished multi-radar reflectivity composite: the grid, its contributing sites, and the
    /// oldest contributing scan time.
    Mosaic(wxdata::mosaic::Mosaic),
    /// River flood gauges (NWPS) for the requested bbox.
    Gauges(Vec<wxdata::river::Gauge>),
    /// HRRR model contour polylines for a kind, plus the forecast valid time.
    Contours(
        ContourKind,
        Vec<wxdata::contour::ContourLine>,
        DateTime<Utc>,
    ),
    /// NHC tropical cyclones: cones + per-storm tracks (feature V).
    Tropical(wxdata::tropical::TropicalData),
    /// County power outages from ODIN.
    Outages(Vec<overlay::GeoFeature>),
    /// Aviation SIGMET/AIRMET hazard polygons (feature GG).
    Aviation(Vec<GeoFeature>),
    /// Newly-fetched TFR shapes keyed by NOTAM id, and how many are still unfetched.
    Tfr(Vec<(String, GeoFeature)>, usize),
}

/// One overlay data source to fetch.
#[derive(Debug, Clone)]
pub(super) enum OverlaySource {
    /// NWS alerts; the `(lat, lon)` list scopes zone-only alert resolution to the active radar and
    /// every saved marker. The bounds are the active pane's viewport, which is what decides
    /// whether European warnings are worth fetching alongside them. The last flag
    /// requests Canadian coverage for a saved radius even when the map is elsewhere.
    Alerts(Vec<(f64, f64)>, (f64, f64, f64, f64), Vec<String>, bool),
    Mds,
    /// Tornado and severe thunderstorm watch polygons in effect.
    Watches,
    /// Winter Storm Severity Index for a day (1-3).
    Wssi(u8),
    WinterProb(u8, wxdata::winter_prob::Kind),
    /// Current or archived Excessive Rainfall Outlook for a day (1–5).
    Ero(u8, Option<String>),
    EroIssues,
    /// mPING crowd reports from the last hour, with the user's API key.
    Mping(String),
    /// Pilot reports within a lat/lon bbox `(lat0, lon0, lat1, lon1)`.
    Pireps(f64, f64, f64, f64),
    /// Hurricane-hunter HDOBs from the last few hours.
    Recon,
    Outlook(u8, wxdata::spc::OutlookKind),
    FireWeather(u8, wxdata::fire_weather::Kind),
    Cpc(wxdata::cpc::Period, wxdata::cpc::Variable),
    Cells(String),
    Placefile(String),
    /// A national field layer plus the MRMS S3 product path to fetch it from.
    Field(crate::render::FieldLayer, String),
    MrmsHistory(crate::render::FieldLayer, String, Option<DateTime<Utc>>),
    MrmsMeasurement(crate::render::FieldLayer, String, String),
    /// Native GOES ABI imagery for a registered band.
    GoesAbi(
        usize,
        crate::render::FieldLayer,
        u8,
        wxdata::abi::Scene,
        Option<DateTime<Utc>>,
    ),
    GoesRgb(usize, wxdata::abi::Scene, Option<DateTime<Utc>>),
    /// Local storm reports: live (`None`) or a 30-min archive bucket (Unix secs / 1800).
    StormReports(Option<i64>),
    Spotters,
    RadarSiteStatus,
    ProbSevere,
    /// WPC coded surface analysis (fronts + pressure centers).
    Fronts,
    JetStream,
    /// HRRR composite-reflectivity forecast for a forecast hour (0..=18).
    Hrrr(u8, Option<DateTime<Utc>>),
    /// Prefetch without replacing the currently displayed manual selection.
    HrrrLoop(u8, Option<DateTime<Utc>>),
    /// Environment field (CAPE/SRH) at f00 from `model`; `ml` = mixed-layer CAPE, `srh_km` = SRH
    /// depth. RAP makes it an observed analysis rather than an HRRR forecast at hour zero.
    Env(crate::render::FieldLayer, wxdata::hrrr::Model, bool, u8),
    /// HRRR-backed field layer (rotation tracks, smoke) at a forecast hour.
    HrrrLayer(crate::render::FieldLayer, u8),
    /// REFS neighborhood probability at a forecast hour.
    RefsProbability(u8, u8),
    /// A global-model field (GFS or ECMWF) at a forecast hour.
    Global(
        crate::render::FieldLayer,
        wxdata::global::GlobalModel,
        wxdata::global::GlobalField,
        u16,
    ),
    GefsDistribution(wxdata::global::GlobalField, u16, f64, f64),
    GefsPostage(wxdata::global::GlobalField, u16),
    Rtma(
        crate::render::FieldLayer,
        wxdata::rtma::Source,
        wxdata::rtma::SurfaceField,
    ),
    /// One model's field minus another's, at a forecast hour. Which two models is implied by the
    /// field (see `fielddiff::DiffField::pair`).
    ModelDiff(crate::fielddiff::DiffField, u16),
    /// Gridded L3 product for one pane's selected radar site.
    L3Grid(usize, crate::render::FieldLayer, String),
    /// Melting-level and −20 °C heights at `(lon, lat)`, for the derived hail grids.
    FreezingLevels(String, f64, f64),
    /// NOHRSC observed snowfall analysis over an accumulation window (hours).
    Snow(u16),
    /// Banded snow: the MRMS mosaic cut to elongated echo and masked to snow.
    SnowBands,
    /// Nearest-station observations for `site` at `(lat, lon)`.
    Obs {
        site: String,
        lat: f64,
        lon: f64,
    },
    SensorHrrr { station: String, lon: f64, lat: f64 },
    SensorRtma { station: String, lon: f64, lat: f64 },
    SensorGfs { station: String, lon: f64, lat: f64 },
    PointHrrr { point: String, lon: f64, lat: f64 },
    PointRtma { point: String, lon: f64, lat: f64 },
    PointGfs { point: String, lon: f64, lat: f64 },
    /// VAD wind profile for `site`.
    Vwp(String),
    /// Archived warning revisions for the window starting at this UTC timestamp.
    ArchiveWarnings(i64, usize),
    /// Aviation SIGMET/AIRMET polygons (feature GG).
    Aviation,
    /// FAA Temporary Flight Restrictions; carries the NOTAM ids already held, so a refresh only
    /// fetches shapes that are new.
    Tfr(Vec<String>),
    /// Surface observations within a lat/lon bbox `(lat0, lon0, lat1, lon1)` (feature U).
    Metar(f64, f64, f64, f64),
    /// Run an external-process plugin: `(key, command, args, context)`. The key is the synthetic
    /// `plugin:<name>` id it shares with the placefile pipeline it feeds.
    #[cfg(not(target_arch = "wasm32"))]
    Plugin(
        String,
        String,
        Vec<String>,
        crate::settings::PluginManifest,
        crate::plugins::Context,
    ),
    /// Camera sites within a lon/lat bbox `(min_lon, min_lat, max_lon, max_lat)`, plus the user's
    /// Windy API key — empty for FAA-only, which is the keyless default.
    Webcams(f64, f64, f64, f64, String),
    /// Wildfire perimeters + incidents within a lon/lat bbox `(west, south, east, north)`.
    Fires(FireLayer, [f64; 4]),
    /// AirNow AQI within a lon/lat bbox, plus the user's key (never fetched without one).
    Aqi(f64, f64, f64, f64, String),
    /// Live stations in a lat/lon bbox, plus the view centre the keyed networks are asked around
    /// and the keys themselves (empty = that network stays off).
    Stations {
        bbox: (f64, f64, f64, f64),
        center: (f64, f64),
        tempest: String,
        wu: String,
        synoptic: String,
    },
    /// NOAA's PPEF electric-field table.
    Ppef,
    /// Highway cameras within a lon/lat bbox.
    DotCams(f64, f64, f64, f64),
    /// A user-configured field-mill endpoint.
    Mill(String),
    /// Damage surveys: a lon/lat bbox plus the UTC day whose storms to ask for.
    Dat(DamageSurveyKey),
    /// Multi-radar mosaic over a named set of sites (chosen from the view before spawning, so the
    /// fetch task needs no camera state).
    Mosaic(Vec<String>),
    /// River flood gauges within a lat/lon bbox `(lat0, lon0, lat1, lon1)`.
    Gauges(f64, f64, f64, f64),
    /// Model contours for a field kind (surface f00, contoured off-thread), from HRRR or the RAP
    /// analysis.
    Contours(ContourKind, wxdata::hrrr::Model, crate::settings::TempUnit),
    AnalysisContours(ContourKind, wxdata::rtma::Source, crate::settings::TempUnit),
    /// County power outages by county, from ODIN (DOE/ORNL).
    Outages,
    /// NHC tropical cyclones (feature V).
    /// NHC tropical suite: `(wind-field threshold in kt, include storm surge)`.
    Tropical(Option<u8>, bool),
    /// HRRR wind components for the particle layer, at a level and forecast hour.
    Wind(wxdata::hrrr::WindLevel, u8),
}

/// One independently-refreshing result lane.
///
/// A second request in the same lane makes the first one's eventual reply stale. Field layers
/// need separate lanes because they fetch concurrently; placefiles need one per URL; everything
/// else has one stable feed name. This is request identity only — the health UI builds on the
/// same book later rather than inventing a parallel tracker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum RequestLane {
    Field(crate::render::FieldLayer),
    MrmsMeasurement(crate::render::FieldLayer),
    PaneField(usize, crate::render::FieldLayer),
    Placefile(String),
    FreezingLevels(String),
    ArchiveWarnings(usize),
    Feed(&'static str),
}

impl RequestLane {
    pub(super) fn label(&self) -> String {
        match self {
            Self::Field(layer) => format!("field {}", layer.slug()),
            Self::MrmsMeasurement(layer) => format!("measurement {}", layer.slug()),
            Self::PaneField(pane, layer) => format!("pane {} field {}", pane + 1, layer.slug()),
            Self::Placefile(source) => format!("Placefile {source}"),
            Self::FreezingLevels(site) => format!("Freezing levels {site}"),
            Self::ArchiveWarnings(_) => "Archived warnings".into(),
            Self::Feed(label) => (*label).into(),
        }
    }

    pub(super) fn cadence(&self) -> std::time::Duration {
        let secs = match self {
            Self::Field(layer) | Self::PaneField(_, layer) => field_refresh_secs(*layer),
            Self::MrmsMeasurement(_) => 15,
            Self::Placefile(_) => 120,
            Self::FreezingLevels(_) => 900,
            Self::ArchiveWarnings(_) => 300,
            Self::Feed(label) => match *label {
                "Spotter Network" | "Live stations" | "Field mill" | "Derived radar fields" => 60,
                "Surface observations" => 75,
                "mPING reports" | "Power outages" | "River gauges" | "Electric field"
                | "VAD profile" => 300,
                "Webcams" => 480,
                "Hurricane reconnaissance" | "Aviation advisories" | "Nearest station observations"
                | "HRRR station temperature" => 600,
                "RTMA station temperature" => 3600,
                "Tropical cyclones" | "Wildfire perimeters" | "Wildfire incidents" | "Air quality"
                | "Temporary flight restrictions" | "Wind particles" | "Freezing levels"
                | "Contours" | "Highway cameras" => 900,
                "Surface analysis" | "Jet stream" | "Archived storm reports" => 1800,
                "Damage surveys" => 3600,
                _ => 120,
            },
        };
        std::time::Duration::from_secs(secs)
    }

    pub(super) fn freshness_window(&self) -> std::time::Duration {
        // NEXRAD Level III products are published per volume scan. Continue polling every two
        // minutes, but allow two typical precipitation-mode scans before flagging stale data.
        if matches!(self, Self::PaneField(_, layer) if layer.is_l3_grid()) {
            std::time::Duration::from_secs(12 * 60)
        } else if matches!(self, Self::Feed("Jet stream")) {
            jet_stream::MAX_AGE
        } else {
            self.cadence()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HealthState {
    Fetching,
    Fresh,
    Stale,
    Failed,
    Waiting,
}

/// Read-only request state copied into an enabled Layers row.
#[derive(Clone)]
pub(crate) struct SourceHealth {
    pub source: String,
    pub fetching: bool,
    pub last_attempt: Option<std::time::Duration>,
    pub last_success: Option<std::time::Duration>,
    /// Age of the source's valid time. This is distinct from a successful cache/network read.
    pub data_age: Option<std::time::Duration>,
    pub last_failure: Option<std::time::Duration>,
    pub error: Option<String>,
    /// How old the source observation may be before the UI calls it stale. This can exceed the
    /// request cadence when a provider publishes only once per radar volume scan.
    pub freshness_window: std::time::Duration,
    pub cadence: std::time::Duration,
    pub successes: u64,
    pub failures: u64,
}

impl SourceHealth {
    // The diagnostics error string survives a successful retry.
    pub(super) fn last_update_failed(&self) -> bool {
        self.last_failure.is_some_and(|failed| self.last_success.is_none_or(|success| failed <= success))
    }

    pub(crate) fn state(&self) -> HealthState {
        if self.fetching {
            HealthState::Fetching
        } else if self.last_update_failed() {
            HealthState::Failed
        } else if self
            .data_age
            .or(self.last_success)
            .is_some_and(|age| age <= self.freshness_window)
        {
            HealthState::Fresh
        } else if self.data_age.is_some() || self.last_success.is_some() {
            HealthState::Stale
        } else {
            HealthState::Waiting
        }
    }

    pub(crate) fn next_retry(&self) -> Option<std::time::Duration> {
        self.last_attempt.map(|age| self.cadence.saturating_sub(age))
    }
}
