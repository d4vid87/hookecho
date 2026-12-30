//! Async raster-tile fetching and visible-tile computation for the slippy map.
//!
//! The basemap source is a [`BasemapStyle`] (dark/light/satellite raster, or none). Switching
//! styles clears the pending/uploaded sets so the new source is refetched; the GPU tile cache
//! is cleared in the render layer via the callback's `clear_tiles` flag.

use crate::render::{mercator::Camera, PendingTile, TileId, VisibleTile};
use lru::LruCache;
use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};


// Browser-prefixed so imagery hosts (e.g. Esri) that 403 bare library UAs still serve tiles,
// while still identifying the app.
pub(crate) const USER_AGENT: &str =
    "Mozilla/5.0 (compatible; hookecho/0.0; +github.com/d4vid87/hookecho)";

/// Which provider (if any) a style needs an API key for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// No key needed (built-in vector Dark/Light, USGS Satellite, None).
    Builtin,
    Mapbox,
    MapTiler,
}

/// Picker grouping for a [`BasemapStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Vector,
    Streets,
    Satellite,
    Topo,
    /// Rendered weather fields (national radar composites), not a map of the ground.
    Weather,
    Forecast,
    Other,
}

impl Category {
    /// Groups in picker order.
    pub const ALL: [Category; 7] = [
        Category::Vector,
        Category::Streets,
        Category::Satellite,
        Category::Topo,
        Category::Weather,
        Category::Forecast,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Vector => "Vector",
            Category::Streets => "Streets",
            Category::Satellite => "Satellite",
            Category::Topo => "Terrain",
            Category::Weather => "Weather",
            Category::Forecast => "Forecast",
            Category::Other => "Other",
        }
    }
}

/// A selectable basemap under the radar. Dark/Light are the vector MVT basemap
/// (see [`crate::vector_tiles`]); Satellite is raster USGS imagery. The Mapbox*/MapTiler* styles
/// are provider raster tiles, available only when the matching Settings API key is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BasemapStyle {
    Dark,
    Light,
    Satellite,
    None,
    /// A plain white canvas for radar, annotations and weather overlays; no map tiles.
    BlankWhite,
    /// Keyless blue OpenMapTiles palette, independent of provider style assets.
    BlueMap,
    /// NOAA GOES-East GeoColor via NASA GIBS (near-real-time satellite).
    GoesEast,
    /// NOAA GOES-West GeoColor via NASA GIBS.
    GoesWest,
    /// GOES-East Band 13 clean longwave infrared (works at night).
    GoesEastIR,
    /// GOES-West Band 13 clean longwave infrared.
    GoesWestIR,
    /// GOES-East Air Mass RGB (jet/dry-air structure).
    GoesEastAirMass,
    GoesWestAirMass,
    /// GOES-East Dust RGB (blowing dust / haboobs).
    GoesEastDust,
    GoesWestDust,
    /// GOES-East Fire Temperature RGB (hot spots / wildfire).
    GoesEastFire,
    GoesWestFire,
    /// Himawari-9 Band 13 clean longwave infrared (the western Pacific and Australia).
    HimawariIR,
    /// Himawari-9 Air Mass RGB.
    HimawariAirMass,
    /// Himawari-9 Band 3 red visible, 1 km.
    HimawariVisible,
    /// GPM IMERG half-hourly precipitation rate: global, including the oceans and everywhere
    /// without a radar.
    ImergRate,
    /// DWD's German radar composite: the RV product, which is the analysis followed by a
    /// two-hour nowcast, in 5-minute steps.
    DwdRadarRV,
    /// DWD's German radar composite, analysis only (the WN product).
    DwdRadarWN,
    /// ECCC's North American 1-km radar composite, rain field.
    EcccRadarRain,
    /// ECCC's North American 1-km radar composite, snow field.
    EcccRadarSnow,
    /// RainViewer's public worldwide precipitation composite, including Australia.
    RainViewerGlobal,
    /// NOAA's operational NDFD 12-hour precipitation probability for CONUS.
    NdfdRainChance,
    /// NOAA's operational NDFD daytime high temperature for CONUS.
    NdfdMaxTemp,
    /// NOAA's operational NDFD overnight low temperature for CONUS.
    NdfdMinTemp,
    NdfdAlaskaRainChance,
    NdfdAlaskaMaxTemp,
    NdfdAlaskaMinTemp,
    NdfdHawaiiRainChance,
    NdfdHawaiiMaxTemp,
    NdfdHawaiiMinTemp,
    NdfdWindGust,
    NdfdAlaskaWindGust,
    NdfdHawaiiWindGust,
    NdfdWindSpeed,
    NdfdAlaskaWindSpeed,
    NdfdHawaiiWindSpeed,
    MapboxStreets,
    MapboxSatellite,
    MapboxSatelliteStreets,
    MapboxOutdoors,
    MapboxDark,
    MapboxLight,
    MapboxNavDay,
    MapboxNavNight,
    MapTilerStreets,
    MapTilerSatellite,
    MapTilerOutdoor,
    MapTilerTopo,
    MapTilerBasic,
    MapTilerDatavizDark,
    // Keyless raster providers (no API key). Street/road emphasis noted where relevant.
    OsmStandard,
    OpenTopoMap,
    CartoPositron,
    CartoDarkMatter,
    CartoVoyager,
    EsriImagery,
    EsriStreets,
    EsriTopo,
    UsgsTopo,
    OsmHot,
    CyclOsm,
    /// Vector basemap, OSM Liberty look.
    VectorLiberty,
    /// Vector basemap, pale low-ink look.
    VectorBright,
    /// Vector basemap, near-monochrome look.
    VectorPositron,
    /// Vector basemap, night-drive look.
    VectorMidnight,
    /// Independent black/gray vector map with bright labels for weather presentations.
    Presentation,
    EsriDarkGray,
    EsriLightGray,
    EsriNatGeo,
    EsriOcean,
    /// Esri World Imagery with our own vector roads/boundaries/labels drawn over it. Keyless, and
    /// the closest thing to the "hybrid" layer every commercial provider charges for.
    HybridSatellite,
    /// Follows the app theme: resolves to [`Self::Dark`] or [`Self::Light`]. Never rendered
    /// directly — see [`Self::resolve`].
    Auto,
    /// User-supplied `{z}/{x}/{y}` URL template from settings. Desktop and Android only; the web
    /// build's proxy is exact-host allowlisted, so an arbitrary host cannot be fetched there.
    CustomXyz,
    /// EUMETNET continental observed maximum reflectivity.
    OperaRadar,
    /// JMA observed radar-derived rainfall (analysis only).
    JmaRadar,
    /// CWA quantitative composite reflectivity.
    TaiwanRadar,
    /// KMA observed hybrid reflectivity, when enabled by the server administrator.
    KoreaRadar,
    /// Road hierarchy and muted reference detail for radar.
    HighwaySpine,
    /// Charcoal ground with county lines and major highway shields.
    #[default]
    Obsidian,
    Nocturne,
    Copper,
    Tidal,
    Frost,
    Dusk,
    Graphite,
    Electric,
    Mist,
    Newsprint,
    Ridge,
    Orbit,
}

/// Only these regional grids are colored locally by world_tiles::render_rows.
/// Frame keys store the style in the low byte and the timestamp above it.
pub(crate) fn is_palette_tile(frame_key: u64) -> bool {
    use BasemapStyle::{JmaRadar, KoreaRadar, OperaRadar, TaiwanRadar};
    static KEYS: std::sync::LazyLock<[u8; 4]> = std::sync::LazyLock::new(|| {
        [OperaRadar, JmaRadar, TaiwanRadar, KoreaRadar].map(BasemapStyle::key)
    });
    KEYS.contains(&(frame_key as u8))
}

impl BasemapStyle {
    pub fn is_canada_radar(self) -> bool {
        matches!(self, Self::EcccRadarRain | Self::EcccRadarSnow)
    }

    /// Cycle order for the `z` hotkey; provider styles trail the built-ins.
    pub const ALL: [BasemapStyle; 94] = [
        BasemapStyle::Dark,
        BasemapStyle::Light,
        BasemapStyle::Satellite,
        BasemapStyle::None,
        BasemapStyle::OsmStandard,
        BasemapStyle::OpenTopoMap,
        BasemapStyle::CartoPositron,
        BasemapStyle::CartoDarkMatter,
        BasemapStyle::CartoVoyager,
        BasemapStyle::EsriImagery,
        BasemapStyle::EsriStreets,
        BasemapStyle::EsriTopo,
        BasemapStyle::UsgsTopo,
        BasemapStyle::OsmHot,
        BasemapStyle::CyclOsm,
        BasemapStyle::VectorLiberty,
        BasemapStyle::VectorBright,
        BasemapStyle::VectorPositron,
        BasemapStyle::VectorMidnight,
        BasemapStyle::HybridSatellite,
        BasemapStyle::EsriDarkGray,
        BasemapStyle::EsriLightGray,
        BasemapStyle::EsriNatGeo,
        BasemapStyle::EsriOcean,
        BasemapStyle::Auto,
        BasemapStyle::CustomXyz,
        BasemapStyle::GoesEast,
        BasemapStyle::GoesWest,
        BasemapStyle::GoesEastIR,
        BasemapStyle::GoesWestIR,
        BasemapStyle::GoesEastAirMass,
        BasemapStyle::GoesWestAirMass,
        BasemapStyle::GoesEastDust,
        BasemapStyle::GoesWestDust,
        BasemapStyle::GoesEastFire,
        BasemapStyle::GoesWestFire,
        BasemapStyle::HimawariIR,
        BasemapStyle::HimawariAirMass,
        BasemapStyle::HimawariVisible,
        BasemapStyle::ImergRate,
        BasemapStyle::DwdRadarRV,
        BasemapStyle::DwdRadarWN,
        BasemapStyle::EcccRadarRain,
        BasemapStyle::EcccRadarSnow,
        BasemapStyle::MapboxStreets,
        BasemapStyle::MapboxSatellite,
        BasemapStyle::MapboxSatelliteStreets,
        BasemapStyle::MapboxOutdoors,
        BasemapStyle::MapboxDark,
        BasemapStyle::MapboxLight,
        BasemapStyle::MapboxNavDay,
        BasemapStyle::MapboxNavNight,
        BasemapStyle::MapTilerStreets,
        BasemapStyle::MapTilerSatellite,
        BasemapStyle::MapTilerOutdoor,
        BasemapStyle::MapTilerTopo,
        BasemapStyle::MapTilerBasic,
        BasemapStyle::MapTilerDatavizDark,
        BasemapStyle::Presentation,
        // Append to retain the existing per-style cache keys.
        BasemapStyle::BlankWhite,
        BasemapStyle::BlueMap,
        BasemapStyle::RainViewerGlobal,
        BasemapStyle::NdfdRainChance,
        BasemapStyle::NdfdMaxTemp,
        BasemapStyle::NdfdMinTemp,
        BasemapStyle::NdfdAlaskaRainChance,
        BasemapStyle::NdfdAlaskaMaxTemp,
        BasemapStyle::NdfdAlaskaMinTemp,
        BasemapStyle::NdfdHawaiiRainChance,
        BasemapStyle::NdfdHawaiiMaxTemp,
        BasemapStyle::NdfdHawaiiMinTemp,
        BasemapStyle::NdfdWindGust,
        BasemapStyle::NdfdAlaskaWindGust,
        BasemapStyle::NdfdHawaiiWindGust,
        BasemapStyle::NdfdWindSpeed,
        BasemapStyle::NdfdAlaskaWindSpeed,
        BasemapStyle::NdfdHawaiiWindSpeed,
        BasemapStyle::OperaRadar,
        BasemapStyle::JmaRadar,
        BasemapStyle::TaiwanRadar,
        BasemapStyle::KoreaRadar,
        BasemapStyle::HighwaySpine,
        BasemapStyle::Obsidian,
        BasemapStyle::Nocturne,
        BasemapStyle::Copper,
        BasemapStyle::Tidal,
        BasemapStyle::Frost,
        BasemapStyle::Dusk,
        BasemapStyle::Graphite,
        BasemapStyle::Electric,
        BasemapStyle::Mist,
        BasemapStyle::Newsprint,
        BasemapStyle::Ridge,
        BasemapStyle::Orbit,
    ];

    /// The handful worth a one-tap chip on a phone: two vector styles, three ways of seeing the
    /// ground, roads, terrain, live satellite, and nothing at all. Everything else in [`Self::ALL`]
    /// is a variation on one of these and lives behind the picker's "All basemaps".
    pub const COMMON: [BasemapStyle; 9] = [
        // The shipped default leads: a phone's quick chips are the only basemap UI most people
        // will use, and a default they cannot get back to from there is not much of a default.
        BasemapStyle::Obsidian,
        BasemapStyle::Dark,
        BasemapStyle::UsgsTopo,
        BasemapStyle::Light,
        BasemapStyle::EsriImagery,
        BasemapStyle::OsmStandard,
        BasemapStyle::OpenTopoMap,
        BasemapStyle::GoesEast,
        BasemapStyle::None,
    ];

    /// A chip-sized name. [`Self::label`] is the full one — "GOES-East (GeoColor)" wraps a phone
    /// chip onto two lines and pushes the row off the sheet.
    pub fn short_label(self) -> &'static str {
        match self {
            BasemapStyle::Satellite => "USGS",
            BasemapStyle::EsriImagery => "Satellite",
            BasemapStyle::HybridSatellite => "Hybrid",
            BasemapStyle::EsriDarkGray => "Dark Gray",
            BasemapStyle::EsriLightGray => "Light Gray",
            BasemapStyle::EsriNatGeo => "NatGeo",
            BasemapStyle::EsriOcean => "Ocean",
            BasemapStyle::CustomXyz => "Custom",
            BasemapStyle::OsmStandard => "Streets",
            BasemapStyle::OpenTopoMap => "Topo",
            BasemapStyle::GoesEast => "GOES-East",
            BasemapStyle::GoesWest => "GOES-West",
            _ => self.label(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BasemapStyle::Dark => "Dark Streets",
            BasemapStyle::HighwaySpine => "Highway Spine",
            BasemapStyle::Obsidian => "Obsidian",
            BasemapStyle::Nocturne => "Nocturne",
            BasemapStyle::Copper => "Copper",
            BasemapStyle::Tidal => "Tidal",
            BasemapStyle::Frost => "Frost",
            BasemapStyle::Dusk => "Dusk",
            BasemapStyle::Graphite => "Graphite",
            BasemapStyle::Electric => "Electric",
            BasemapStyle::Mist => "Mist",
            BasemapStyle::Newsprint => "Newsprint",
            BasemapStyle::Ridge => "Ridge",
            BasemapStyle::Orbit => "Orbit",
            BasemapStyle::Light => "Light",
            BasemapStyle::Satellite => "USGS Imagery",
            BasemapStyle::None => "None",
            BasemapStyle::BlankWhite => "Blank White",
            BasemapStyle::BlueMap => "Blue Map",
            BasemapStyle::GoesEast => "GOES-East (GeoColor)",
            BasemapStyle::GoesWest => "GOES-West (GeoColor)",
            BasemapStyle::GoesEastIR => "GOES-East (infrared)",
            BasemapStyle::GoesWestIR => "GOES-West (infrared)",
            BasemapStyle::GoesEastAirMass => "GOES-East (air mass)",
            BasemapStyle::GoesWestAirMass => "GOES-West (air mass)",
            BasemapStyle::GoesEastDust => "GOES-East (dust)",
            BasemapStyle::GoesWestDust => "GOES-West (dust)",
            BasemapStyle::GoesEastFire => "GOES-East (fire temp)",
            BasemapStyle::GoesWestFire => "GOES-West (fire temp)",
            BasemapStyle::HimawariIR => "Himawari (infrared)",
            BasemapStyle::HimawariAirMass => "Himawari (air mass)",
            BasemapStyle::HimawariVisible => "Himawari (visible)",
            BasemapStyle::ImergRate => "IMERG precipitation rate",
            BasemapStyle::DwdRadarRV => "DWD radar (RV nowcast)",
            BasemapStyle::DwdRadarWN => "DWD radar (analysis)",
            BasemapStyle::EcccRadarRain => "ECCC radar (rain)",
            BasemapStyle::EcccRadarSnow => "ECCC radar (snow)",
            BasemapStyle::RainViewerGlobal => "Global rain radar (RainViewer)",
            BasemapStyle::OperaRadar => "Europe radar (OPERA)",
            BasemapStyle::JmaRadar => "Japan radar rainfall (JMA)",
            BasemapStyle::TaiwanRadar => "Taiwan reflectivity (CWA)",
            BasemapStyle::KoreaRadar => "South Korea reflectivity (KMA)",
            BasemapStyle::NdfdRainChance => "NDFD rain chance (12 h)",
            BasemapStyle::NdfdMaxTemp => "NDFD high temperature",
            BasemapStyle::NdfdMinTemp => "NDFD low temperature",
            BasemapStyle::NdfdWindGust => "NDFD wind gust",
            BasemapStyle::NdfdWindSpeed => "NDFD wind speed",
            BasemapStyle::NdfdHawaiiRainChance => "NDFD Hawaii rain chance (12 h)",
            BasemapStyle::NdfdHawaiiMaxTemp => "NDFD Hawaii high temperature",
            BasemapStyle::NdfdHawaiiMinTemp => "NDFD Hawaii low temperature",
            BasemapStyle::NdfdHawaiiWindGust => "NDFD Hawaii wind gust",
            BasemapStyle::NdfdHawaiiWindSpeed => "NDFD Hawaii wind speed",
            BasemapStyle::NdfdAlaskaRainChance => "NDFD Alaska rain chance (12 h)",
            BasemapStyle::NdfdAlaskaMaxTemp => "NDFD Alaska high temperature",
            BasemapStyle::NdfdAlaskaMinTemp => "NDFD Alaska low temperature",
            BasemapStyle::NdfdAlaskaWindGust => "NDFD Alaska wind gust",
            BasemapStyle::NdfdAlaskaWindSpeed => "NDFD Alaska wind speed",
            BasemapStyle::MapboxStreets => "Mapbox Streets",
            BasemapStyle::MapboxSatellite => "Mapbox Satellite",
            BasemapStyle::MapboxSatelliteStreets => "Mapbox Satellite Streets",
            BasemapStyle::MapboxOutdoors => "Mapbox Outdoors",
            BasemapStyle::MapboxDark => "Mapbox Dark",
            BasemapStyle::MapboxLight => "Mapbox Light",
            BasemapStyle::MapboxNavDay => "Mapbox Navigation (day)",
            BasemapStyle::MapboxNavNight => "Mapbox Navigation (night)",
            BasemapStyle::OsmStandard => "OpenStreetMap",
            BasemapStyle::OpenTopoMap => "OpenTopoMap",
            BasemapStyle::CartoPositron => "Carto Positron",
            BasemapStyle::CartoDarkMatter => "Carto Dark Matter",
            BasemapStyle::CartoVoyager => "Carto Voyager",
            BasemapStyle::EsriImagery => "Esri World Imagery",
            BasemapStyle::EsriStreets => "Esri Streets",
            BasemapStyle::EsriTopo => "Esri Topographic",
            BasemapStyle::UsgsTopo => "USGS Topo",
            BasemapStyle::OsmHot => "OSM Humanitarian",
            BasemapStyle::CyclOsm => "CyclOSM",
            BasemapStyle::VectorLiberty => "Liberty",
            BasemapStyle::VectorBright => "Bright",
            BasemapStyle::VectorPositron => "Positron",
            BasemapStyle::VectorMidnight => "Midnight",
            BasemapStyle::Presentation => "Presentation",
            BasemapStyle::EsriDarkGray => "Esri Dark Gray Canvas",
            BasemapStyle::EsriLightGray => "Esri Light Gray Canvas",
            BasemapStyle::EsriNatGeo => "Esri National Geographic",
            BasemapStyle::EsriOcean => "Esri Ocean",
            BasemapStyle::HybridSatellite => "Hybrid Satellite",
            BasemapStyle::Auto => "Auto (follow theme)",
            BasemapStyle::CustomXyz => "Custom (XYZ URL)",
            BasemapStyle::MapTilerStreets => "MapTiler Streets",
            BasemapStyle::MapTilerSatellite => "MapTiler Satellite",
            BasemapStyle::MapTilerOutdoor => "MapTiler Outdoor",
            BasemapStyle::MapTilerTopo => "MapTiler Topo",
            BasemapStyle::MapTilerBasic => "MapTiler Basic",
            BasemapStyle::MapTilerDatavizDark => "MapTiler Dataviz Dark",
        }
    }

    /// Command-line / settings slug for the `--basemap` argument.
    pub fn slug(self) -> &'static str {
        match self {
            BasemapStyle::Dark => "dark",
            BasemapStyle::HighwaySpine => "highway-spine",
            BasemapStyle::Obsidian => "obsidian",
            BasemapStyle::Nocturne => "nocturne",
            BasemapStyle::Copper => "copper",
            BasemapStyle::Tidal => "tidal",
            BasemapStyle::Frost => "frost",
            BasemapStyle::Dusk => "dusk",
            BasemapStyle::Graphite => "graphite",
            BasemapStyle::Electric => "electric",
            BasemapStyle::Mist => "mist",
            BasemapStyle::Newsprint => "newsprint",
            BasemapStyle::Ridge => "ridge",
            BasemapStyle::Orbit => "orbit",
            BasemapStyle::Light => "light",
            BasemapStyle::Satellite => "satellite",
            BasemapStyle::None => "none",
            BasemapStyle::BlankWhite => "blank-white",
            BasemapStyle::BlueMap => "blue-map",
            BasemapStyle::GoesEast => "goes-east",
            BasemapStyle::GoesWest => "goes-west",
            BasemapStyle::GoesEastIR => "goes-east-ir",
            BasemapStyle::GoesWestIR => "goes-west-ir",
            BasemapStyle::GoesEastAirMass => "goes-east-airmass",
            BasemapStyle::GoesWestAirMass => "goes-west-airmass",
            BasemapStyle::GoesEastDust => "goes-east-dust",
            BasemapStyle::GoesWestDust => "goes-west-dust",
            BasemapStyle::GoesEastFire => "goes-east-fire",
            BasemapStyle::GoesWestFire => "goes-west-fire",
            BasemapStyle::HimawariIR => "himawari-ir",
            BasemapStyle::HimawariAirMass => "himawari-air-mass",
            BasemapStyle::HimawariVisible => "himawari-visible",
            BasemapStyle::ImergRate => "imerg-rate",
            BasemapStyle::DwdRadarRV => "dwd-radar-rv",
            BasemapStyle::DwdRadarWN => "dwd-radar-wn",
            BasemapStyle::EcccRadarRain => "eccc-radar-rain",
            BasemapStyle::EcccRadarSnow => "eccc-radar-snow",
            BasemapStyle::RainViewerGlobal => "rainviewer-global",
            BasemapStyle::OperaRadar => "opera-radar",
            BasemapStyle::JmaRadar => "jma-radar",
            BasemapStyle::TaiwanRadar => "taiwan-radar",
            BasemapStyle::KoreaRadar => "korea-radar",
            BasemapStyle::NdfdRainChance => "ndfd-rain-chance",
            BasemapStyle::NdfdMaxTemp => "ndfd-high-temp",
            BasemapStyle::NdfdMinTemp => "ndfd-low-temp",
            BasemapStyle::NdfdWindGust => "ndfd-wind-gust",
            BasemapStyle::NdfdWindSpeed => "ndfd-wind-speed",
            BasemapStyle::NdfdHawaiiRainChance => "ndfd-hawaii-rain-chance",
            BasemapStyle::NdfdHawaiiMaxTemp => "ndfd-hawaii-high-temp",
            BasemapStyle::NdfdHawaiiMinTemp => "ndfd-hawaii-low-temp",
            BasemapStyle::NdfdHawaiiWindGust => "ndfd-hawaii-wind-gust",
            BasemapStyle::NdfdHawaiiWindSpeed => "ndfd-hawaii-wind-speed",
            BasemapStyle::NdfdAlaskaRainChance => "ndfd-alaska-rain-chance",
            BasemapStyle::NdfdAlaskaMaxTemp => "ndfd-alaska-high-temp",
            BasemapStyle::NdfdAlaskaMinTemp => "ndfd-alaska-low-temp",
            BasemapStyle::NdfdAlaskaWindGust => "ndfd-alaska-wind-gust",
            BasemapStyle::NdfdAlaskaWindSpeed => "ndfd-alaska-wind-speed",
            BasemapStyle::MapboxStreets => "mapbox-streets",
            BasemapStyle::MapboxSatellite => "mapbox-satellite",
            BasemapStyle::MapboxSatelliteStreets => "mapbox-satellite-streets",
            BasemapStyle::MapboxOutdoors => "mapbox-outdoors",
            BasemapStyle::MapboxDark => "mapbox-dark",
            BasemapStyle::MapboxLight => "mapbox-light",
            BasemapStyle::MapboxNavDay => "mapbox-nav-day",
            BasemapStyle::MapboxNavNight => "mapbox-nav-night",
            BasemapStyle::OsmStandard => "osm",
            BasemapStyle::OpenTopoMap => "opentopo",
            BasemapStyle::CartoPositron => "carto-positron",
            BasemapStyle::CartoDarkMatter => "carto-dark",
            BasemapStyle::CartoVoyager => "carto-voyager",
            BasemapStyle::EsriImagery => "esri-imagery",
            BasemapStyle::EsriStreets => "esri-streets",
            BasemapStyle::EsriTopo => "esri-topo",
            BasemapStyle::UsgsTopo => "usgs-topo",
            BasemapStyle::OsmHot => "osm-hot",
            BasemapStyle::CyclOsm => "cyclosm",
            BasemapStyle::VectorLiberty => "liberty",
            BasemapStyle::VectorBright => "bright",
            BasemapStyle::VectorPositron => "positron",
            BasemapStyle::VectorMidnight => "midnight",
            BasemapStyle::Presentation => "presentation",
            BasemapStyle::EsriDarkGray => "esri-dark-gray",
            BasemapStyle::EsriLightGray => "esri-light-gray",
            BasemapStyle::EsriNatGeo => "esri-natgeo",
            BasemapStyle::EsriOcean => "esri-ocean",
            BasemapStyle::HybridSatellite => "hybrid-satellite",
            BasemapStyle::Auto => "auto",
            BasemapStyle::CustomXyz => "custom",
            BasemapStyle::MapTilerStreets => "maptiler-streets",
            BasemapStyle::MapTilerSatellite => "maptiler-satellite",
            BasemapStyle::MapTilerOutdoor => "maptiler-outdoor",
            BasemapStyle::MapTilerTopo => "maptiler-topo",
            BasemapStyle::MapTilerBasic => "maptiler-basic",
            BasemapStyle::MapTilerDatavizDark => "maptiler-dataviz-dark",
        }
    }

    /// Resolve a `--basemap` slug (unknown -> None).
    pub fn from_slug(s: &str) -> BasemapStyle {
        Self::lookup(s).unwrap_or(BasemapStyle::None)
    }

    /// Scene validation must distinguish an unknown map from a deliberate blank map.
    pub(crate) fn lookup(s: &str) -> Option<Self> {
        // USGS retired Imagery Topo. Keep old saved views and shared links usable.
        if s == "usgs-imagery-topo" { return Some(Self::UsgsTopo); }
        Self::ALL.into_iter().find(|st| st.slug() == s)
    }

    /// Which provider key this style requires.
    pub fn provider_kind(self) -> Provider {
        match self {
            BasemapStyle::MapboxStreets
            | BasemapStyle::MapboxSatellite
            | BasemapStyle::MapboxSatelliteStreets
            | BasemapStyle::MapboxOutdoors
            | BasemapStyle::MapboxDark
            | BasemapStyle::MapboxLight
            | BasemapStyle::MapboxNavDay
            | BasemapStyle::MapboxNavNight => Provider::Mapbox,
            BasemapStyle::MapTilerStreets
            | BasemapStyle::MapTilerSatellite
            | BasemapStyle::MapTilerOutdoor
            | BasemapStyle::MapTilerTopo
            | BasemapStyle::MapTilerBasic
            | BasemapStyle::MapTilerDatavizDark => Provider::MapTiler,
            _ => Provider::Builtin,
        }
    }

    /// Attribution line for the map corner.
    pub fn attribution(self) -> &'static str {
        match self.provider_kind() {
            Provider::Mapbox => "© Mapbox © OpenStreetMap",
            Provider::MapTiler => "© MapTiler © OpenStreetMap",
            Provider::Builtin => match self {
                BasemapStyle::Ridge | BasemapStyle::Orbit => "USGS The National Map · © OpenMapTiles © OpenStreetMap",
                BasemapStyle::Satellite | BasemapStyle::UsgsTopo => "USGS The National Map",
                BasemapStyle::OsmStandard | BasemapStyle::OsmHot | BasemapStyle::CyclOsm => {
                    "© OpenStreetMap contributors"
                }
                BasemapStyle::OpenTopoMap => "© OpenTopoMap (CC-BY-SA) © OpenStreetMap",
                BasemapStyle::CartoPositron
                | BasemapStyle::CartoDarkMatter
                | BasemapStyle::CartoVoyager => "© CARTO © OpenStreetMap",
                BasemapStyle::EsriImagery | BasemapStyle::HybridSatellite => {
                    "© Esri, Maxar, Earthstar Geographics"
                }
                BasemapStyle::EsriStreets | BasemapStyle::EsriTopo => "© Esri © OpenStreetMap",
                BasemapStyle::EsriDarkGray | BasemapStyle::EsriLightGray => {
                    "© Esri © OpenStreetMap, HERE, Garmin"
                }
                BasemapStyle::EsriNatGeo => "© Esri, National Geographic",
                BasemapStyle::EsriOcean => "© Esri, GEBCO, NOAA",
                // The template is the user's; we cannot know whose data it serves.
                BasemapStyle::CustomXyz => "Custom tile source",
                BasemapStyle::DwdRadarRV | BasemapStyle::DwdRadarWN => {
                    "Radar data © Deutscher Wetterdienst (DL-DE/BY-2.0)"
                }
                BasemapStyle::EcccRadarRain | BasemapStyle::EcccRadarSnow => {
                    "Radar data © Environment and Climate Change Canada (Open Government Licence – Canada)"
                }
                BasemapStyle::RainViewerGlobal => "Weather data by RainViewer ↗",
                BasemapStyle::OperaRadar => "EUMETNET OPERA · CC BY 4.0 · rendered by HookEcho",
                BasemapStyle::JmaRadar => "Japan Meteorological Agency · rainfall analysis · rendered by HookEcho",
                BasemapStyle::TaiwanRadar => "Taiwan Central Weather Administration · Open Government Data License · rendered by HookEcho",
                BasemapStyle::KoreaRadar => "Korea Meteorological Administration · rendered by HookEcho",
                _ if self.ndfd_layer().is_some() => "NOAA/NWS National Digital Forecast Database",
                BasemapStyle::HimawariIR
                | BasemapStyle::HimawariAirMass
                | BasemapStyle::HimawariVisible => "NASA GIBS · JMA Himawari",
                BasemapStyle::ImergRate => "NASA GIBS · NASA/JAXA GPM IMERG",
                _ if self.goes_layer().is_some() => "NASA GIBS · NOAA GOES",
                _ => "© OpenMapTiles © OpenStreetMap",
            },
        }
    }

    /// For a GIBS-backed style, its layer id + tile-matrix level (each layer serves a fixed max
    /// zoom). `None` for everything else.
    ///
    /// Named for GOES because that is all it held at first; it now carries Himawari and IMERG too,
    /// which reach GIBS through the same WMTS URL and the same DescribeDomains call and so need no
    /// code of their own. Every id and level below is read off the live
    /// `epsg3857/best/1.0.0/WMTSCapabilities.xml`, not guessed — a wrong level 404s at depth.
    pub(crate) fn goes_layer(self) -> Option<(&'static str, u8)> {
        match self {
            BasemapStyle::GoesEast => Some(("GOES-East_ABI_GeoColor", 7)),
            BasemapStyle::GoesWest => Some(("GOES-West_ABI_GeoColor", 7)),
            BasemapStyle::GoesEastIR => Some(("GOES-East_ABI_Band13_Clean_Infrared", 6)),
            BasemapStyle::GoesWestIR => Some(("GOES-West_ABI_Band13_Clean_Infrared", 6)),
            BasemapStyle::GoesEastAirMass => Some(("GOES-East_ABI_Air_Mass", 6)),
            BasemapStyle::GoesWestAirMass => Some(("GOES-West_ABI_Air_Mass", 6)),
            BasemapStyle::GoesEastDust => Some(("GOES-East_ABI_Dust", 7)),
            BasemapStyle::GoesWestDust => Some(("GOES-West_ABI_Dust", 7)),
            BasemapStyle::GoesEastFire => Some(("GOES-East_ABI_FireTemp", 7)),
            BasemapStyle::GoesWestFire => Some(("GOES-West_ABI_FireTemp", 7)),
            BasemapStyle::HimawariIR => Some(("Himawari_AHI_Band13_Clean_Infrared", 6)),
            BasemapStyle::HimawariAirMass => Some(("Himawari_AHI_Air_Mass", 6)),
            BasemapStyle::HimawariVisible => Some(("Himawari_AHI_Band3_Red_Visible_1km", 7)),
            BasemapStyle::ImergRate => Some(("IMERG_Precipitation_Rate_30min", 6)),
            _ => None,
        }
    }

    /// For a WMS-backed style, its `(endpoint, layer, step, lag)`. `None` for everything else.
    ///
    /// A WMS server renders an arbitrary bounding box rather than a fixed tile pyramid, so one
    /// helper ([`wms_url`]) turns an XYZ tile into a GetMap and every such layer is a row here.
    ///
    /// `step` and `lag` are minutes: the publishing interval a `TIME=` must land on, and how far
    /// behind the clock the newest published frame is. DWD uses this five-minute cadence grid;
    /// ECCC's six-minute cadence is descriptive here because frame discovery reads availability.
    pub(crate) fn wms_layer(self) -> Option<(&'static str, &'static str, i64, i64)> {
        const DWD: &str = "https://maps.dwd.de/geoserver/dwd/wms";
        const GEOMET: &str = "https://geo.weather.gc.ca/geomet";
        match self {
            BasemapStyle::DwdRadarRV => Some((DWD, "Radar_rv_product_1x1km_ger", 5, 10)),
            BasemapStyle::DwdRadarWN => Some((DWD, "Radar_wn-analysis_1x1km_ger", 5, 10)),
            BasemapStyle::EcccRadarRain => Some((GEOMET, "RADAR_1KM_RRAI", 6, 6)),
            BasemapStyle::EcccRadarSnow => Some((GEOMET, "RADAR_1KM_RSNO", 6, 6)),
            _ => None,
        }
    }

    /// NDFD uses WMS with the nonstandard VTIT valid-time dimension. Keep it separate from
    /// TIME-based radar WMS sources so a forecast request cannot silently return a default map.
    pub(crate) fn ndfd_layer(self) -> Option<&'static str> {
        match self {
            Self::NdfdRainChance => Some("ndfd.conus.pop12"),
            Self::NdfdMaxTemp => Some("ndfd.conus.maxt"),
            Self::NdfdMinTemp => Some("ndfd.conus.mint"),
            Self::NdfdWindGust => Some("ndfd.conus.windgust"),
            Self::NdfdWindSpeed => Some("ndfd.conus.windspd"),
            Self::NdfdHawaiiRainChance => Some("ndfd.hawaii.pop12"),
            Self::NdfdHawaiiMaxTemp => Some("ndfd.hawaii.maxt"),
            Self::NdfdHawaiiMinTemp => Some("ndfd.hawaii.mint"),
            Self::NdfdHawaiiWindGust => Some("ndfd.hawaii.windgust"),
            Self::NdfdHawaiiWindSpeed => Some("ndfd.hawaii.windspd"),
            Self::NdfdAlaskaRainChance => Some("ndfd.alaska.pop12"),
            Self::NdfdAlaskaMaxTemp => Some("ndfd.alaska.maxt"),
            Self::NdfdAlaskaMinTemp => Some("ndfd.alaska.mint"),
            Self::NdfdAlaskaWindGust => Some("ndfd.alaska.windgust"),
            Self::NdfdAlaskaWindSpeed => Some("ndfd.alaska.windspd"),
            _ => None,
        }
    }

    pub(crate) fn ndfd_region(self) -> Option<&'static str> {
        self.ndfd_layer().and_then(|layer| layer.split('.').nth(1))
    }

    /// Element, label and display unit for NOAA's raster-point lookup.
    pub(crate) fn ndfd_point(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::NdfdRainChance => Some(("pop12", "12-hour rain chance", "%")),
            Self::NdfdMaxTemp => Some(("maxt", "Daytime high", "°F")),
            Self::NdfdMinTemp => Some(("mint", "Overnight low", "°F")),
            Self::NdfdWindGust => Some(("windgust", "Wind gust", "mph")),
            Self::NdfdWindSpeed => Some(("windspd", "Wind speed", "mph")),
            Self::NdfdHawaiiMinTemp => Some(("mint", "Overnight low", "°F")),
            Self::NdfdHawaiiMaxTemp => Some(("maxt", "Daytime high", "°F")),
            Self::NdfdHawaiiRainChance => Some(("pop12", "12-hour rain chance", "%")),
            Self::NdfdHawaiiWindGust => Some(("windgust", "Wind gust", "mph")),
            Self::NdfdHawaiiWindSpeed => Some(("windspd", "Wind speed", "mph")),
            Self::NdfdAlaskaMinTemp => Some(("mint", "Overnight low", "°F")),
            Self::NdfdAlaskaMaxTemp => Some(("maxt", "Daytime high", "°F")),
            Self::NdfdAlaskaRainChance => Some(("pop12", "12-hour rain chance", "%")),
            Self::NdfdAlaskaWindGust => Some(("windgust", "Wind gust", "mph")),
            Self::NdfdAlaskaWindSpeed => Some(("windspd", "Wind speed", "mph")),
            _ => None,
        }
    }

    /// Does this style have a time dimension the frame bar can step through?
    pub fn timed(self) -> bool {
        self.goes_layer().is_some() || self.wms_layer().is_some()
            || self.ndfd_layer().is_some() || self.worldwide_radar()
    }

    pub fn worldwide_radar(self) -> bool {
        matches!(self, Self::RainViewerGlobal | Self::OperaRadar | Self::JmaRadar | Self::TaiwanRadar | Self::KoreaRadar
            | Self::EcccRadarRain | Self::EcccRadarSnow | Self::DwdRadarWN | Self::DwdRadarRV)
    }

    /// Select an observed regional product; a region is not a promise of coverage at every pixel.
    pub fn worldwide_for_location(lon: f64, lat: f64) -> Self {
        if (124.0..=131.5).contains(&lon) && (33.0..=39.5).contains(&lat) {
            if crate::world_tiles::korea_available() { Self::KoreaRadar } else { Self::RainViewerGlobal }
        } else if (119.0..=123.0).contains(&lon) && (21.0..=26.0).contains(&lat) {
            Self::TaiwanRadar
        } else if (123.0..=146.0).contains(&lon) && (24.0..=46.0).contains(&lat) {
            Self::JmaRadar
        } else if (-141.0..=-52.0).contains(&lon) && (49.0..=75.0).contains(&lat)
            || (-95.0..=-52.0).contains(&lon) && (42.0..49.0).contains(&lat) {
            Self::EcccRadarRain
        } else if (-25.0..=45.0).contains(&lon) && (34.0..=72.0).contains(&lat) {
            Self::OperaRadar
        } else {
            Self::RainViewerGlobal
        }
    }

    pub fn weather_product_kind(self) -> Option<&'static str> {
        match self {
            Self::OperaRadar | Self::TaiwanRadar | Self::KoreaRadar => Some("Radar composite · reflectivity (dBZ)"),
            Self::JmaRadar | Self::EcccRadarRain => Some("Radar-derived rainfall (mm/h)"),
            Self::EcccRadarSnow => Some("Radar-derived snowfall"),
            Self::ImergRate => Some("Satellite rainfall estimate · delayed observations"),
            Self::DwdRadarRV => Some("Radar analysis and forecast"),
            Self::DwdRadarWN => Some("Radar analysis"),
            Self::RainViewerGlobal => Some("Radar composite · coverage varies"),
            _ => None,
        }
    }

    /// Is this style a raster-tile source (as opposed to the vector MVT basemap or None)?
    /// Everything except the vector Dark/Light and None is a raster source.
    pub fn is_raster(self) -> bool {
        !matches!(
            self,
            BasemapStyle::Dark
                | BasemapStyle::Light
                | BasemapStyle::None
                | BasemapStyle::BlankWhite
                | BasemapStyle::BlueMap
                | BasemapStyle::HighwaySpine
                | BasemapStyle::Obsidian
                | BasemapStyle::Nocturne
                | BasemapStyle::Copper
                | BasemapStyle::Tidal
                | BasemapStyle::Frost
                | BasemapStyle::Dusk
                | BasemapStyle::Graphite
                | BasemapStyle::Electric
                | BasemapStyle::Mist
                | BasemapStyle::Newsprint
                | BasemapStyle::Auto
                | BasemapStyle::VectorLiberty
                | BasemapStyle::VectorBright
                | BasemapStyle::VectorPositron
                | BasemapStyle::VectorMidnight
                | BasemapStyle::Presentation
        )
    }

    /// Max zoom the raster source serves; deeper views upscale rather than fetch 404s. GIBS GOES
    /// layers top out at their matrix level.
    ///
    /// Every value below was checked against the live endpoint over Dallas: one level past the
    /// number here either 404s or returns the provider's fixed "no data" placeholder (OpenTopoMap
    /// hands back the same 4343-byte image at 18, 19 and 20). Guessing high is not free — a 404
    /// leaves a hole until an ancestor tile happens to be resident, which is what made the USGS
    /// satellite basemap blank out on close zoom: it served nothing past 16 but was asked for 18.
    fn max_raster_z(self) -> u8 {
        if self == BasemapStyle::RainViewerGlobal {
            return 7;
        }
        if matches!(self, Self::OperaRadar | Self::TaiwanRadar | Self::KoreaRadar) { return 10; }
        if self == Self::JmaRadar { return 10; }
        if let Some((_, level)) = self.goes_layer() {
            return level;
        }
        // The composites are 1-km grids: past z12 the server is upscaling its own pixels, and it
        // is cheaper for us to do that from a tile we already hold.
        if self.wms_layer().is_some() {
            return 12;
        }
        if self.ndfd_layer().is_some() {
            return 11;
        }
        match self {
            // USGS ArcGIS services (imagery and topo alike) stop at 16.
            BasemapStyle::Satellite | BasemapStyle::UsgsTopo | BasemapStyle::Orbit | BasemapStyle::Ridge => 16,
            BasemapStyle::OpenTopoMap => 17,
            // Measured over Dallas: the Canvas and NatGeo services hand back a fixed 2521-byte
            // placeholder from 17 up, and the ocean base does the same from 11.
            BasemapStyle::EsriOcean => 10,
            BasemapStyle::EsriDarkGray | BasemapStyle::EsriLightGray | BasemapStyle::EsriNatGeo => {
                16
            }
            // World Imagery serves real tiles through 20 and placeholders at 21.
            BasemapStyle::HybridSatellite => 20,
            // We cannot probe the user's own server, so we trust the max zoom they configured;
            // overzoom covers an overshoot by stretching the deepest tile that did load.
            // ponytail: no validation of the user's max_z beyond the settings clamp.
            BasemapStyle::CustomXyz => 22,
            BasemapStyle::OsmHot => 18,
            BasemapStyle::OsmStandard | BasemapStyle::CyclOsm => 19,
            BasemapStyle::CartoPositron
            | BasemapStyle::CartoDarkMatter
            | BasemapStyle::CartoVoyager => 20,
            BasemapStyle::EsriImagery | BasemapStyle::EsriStreets | BasemapStyle::EsriTopo => 20,
            _ => 20, // Mapbox and MapTiler raster both serve past 20; the vector styles never get here.
        }
    }

    /// USGS shaded relief has broad holes at level 9 (including KFWS). Use
    /// the continuous parent relief there, keeping the vector overlay independent.
    fn raster_level(self, z: u8) -> u8 {
        if self == Self::Ridge && z == 9 { 8 } else { z }
    }

    pub(crate) fn offline_raster_max_zoom(self) -> Option<u8> {
        matches!(self, Self::Satellite | Self::UsgsTopo | Self::Orbit | Self::Ridge)
            .then(|| self.max_raster_z())
    }

    /// Whether this source serves a true double-resolution tile at the same grid position (the
    /// `@2x` suffix). Worth more than the retina zoom bias it replaces: same tile count, twice the
    /// pixels, and the labels are drawn for the higher density instead of being magnified.
    fn has_2x(self) -> bool {
        matches!(
            self,
            BasemapStyle::CartoPositron
                | BasemapStyle::CartoDarkMatter
                | BasemapStyle::CartoVoyager
        )
    }

    /// Whether this style's tiles are 512 px rather than 256. Mapbox and MapTiler both serve the
    /// same tile grid at either size, so one 512 tile replaces the four 256 tiles a high-DPI
    /// screen would otherwise fetch a level deeper — same pixels on screen, a quarter of the
    /// requests. Callers use this to drop the retina zoom bias.
    pub fn tiles_are_512(self) -> bool {
        matches!(self.provider_kind(), Provider::Mapbox | Provider::MapTiler)
    }

    /// Is this style selectable given which provider keys are set and whether the user has
    /// configured a custom tile template?
    pub fn available(self, mapbox_key: bool, maptiler_key: bool, custom: bool) -> bool {
        if self == Self::KoreaRadar { return crate::world_tiles::korea_available(); }
        if self == BasemapStyle::CustomXyz {
            // Nothing to fetch without a template, and the web build cannot fetch an arbitrary
            // host at all: the proxy allowlist is exact-match, and a direct fetch is at the mercy
            // of whatever CORS headers the user's server happens to send.
            return custom && !cfg!(target_arch = "wasm32");
        }
        match self.provider_kind() {
            Provider::Mapbox => mapbox_key,
            Provider::MapTiler => maptiler_key,
            Provider::Builtin => true,
        }
    }

    /// Next *available* style in [`Self::ALL`] (wraps) — the `z`-cycle step.
    pub fn next(self, mapbox_key: bool, maptiler_key: bool, custom: bool) -> BasemapStyle {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        for step in 1..=Self::ALL.len() {
            let cand = Self::ALL[(i + step) % Self::ALL.len()];
            if cand.available(mapbox_key, maptiler_key, custom) {
                return cand;
            }
        }
        self
    }

    /// Which group this style belongs to in the picker.
    pub fn category(self) -> Category {
        // Satellite-derived, but what it shows is precipitation, so it belongs next to the radar
        // composites in the picker rather than next to the imagery.
        if self == BasemapStyle::ImergRate || self.worldwide_radar() {
            return Category::Weather;
        }
        if self.goes_layer().is_some() {
            return Category::Satellite;
        }
        if self.wms_layer().is_some() {
            return Category::Weather;
        }
        if self.ndfd_layer().is_some() {
            return Category::Forecast;
        }
        match self {
            BasemapStyle::None | BasemapStyle::BlankWhite | BasemapStyle::Auto | BasemapStyle::CustomXyz => Category::Other,
            BasemapStyle::Dark
            | BasemapStyle::Light
            | BasemapStyle::VectorLiberty
            | BasemapStyle::VectorBright
            | BasemapStyle::VectorPositron
            | BasemapStyle::VectorMidnight
            | BasemapStyle::Presentation
            | BasemapStyle::BlueMap
            | BasemapStyle::HighwaySpine
            | BasemapStyle::Obsidian
            | BasemapStyle::Nocturne
            | BasemapStyle::Copper
            | BasemapStyle::Tidal
            | BasemapStyle::Frost
            | BasemapStyle::Dusk
            | BasemapStyle::Graphite
            | BasemapStyle::Electric
            | BasemapStyle::Mist
            | BasemapStyle::Newsprint => Category::Vector,
            BasemapStyle::Satellite | BasemapStyle::Orbit
            | BasemapStyle::EsriImagery
            | BasemapStyle::HybridSatellite
            | BasemapStyle::MapboxSatellite
            | BasemapStyle::MapboxSatelliteStreets
            | BasemapStyle::MapTilerSatellite => Category::Satellite,
            BasemapStyle::OpenTopoMap
            | BasemapStyle::UsgsTopo | BasemapStyle::Ridge
            | BasemapStyle::EsriTopo
            | BasemapStyle::MapboxOutdoors
            | BasemapStyle::MapTilerOutdoor
            | BasemapStyle::MapTilerTopo
            | BasemapStyle::EsriOcean => Category::Topo,
            _ => Category::Streets,
        }
    }

    /// URL of the one tile used as this style's picker thumbnail: z6 over the middle of CONUS,
    /// which is the view the app opens on. Fetched through the same per-style disk cache as any
    /// other tile, so opening the picker twice costs nothing.
    pub(crate) fn thumb_url(self, mapbox: &str, maptiler: &str, custom: &str) -> Option<String> {
        self.url(6, 14, 24, false, mapbox, maptiler, custom)
    }

    /// [`Self::Auto`] resolved against the current theme; every other style is itself.
    ///
    /// Call this at the point a style is about to be *rendered or fetched*, not where it is
    /// stored — the stored value has to stay `Auto` or it would stop following the theme.
    pub fn resolve(self, dark_theme: bool) -> BasemapStyle {
        match self {
            BasemapStyle::Auto if dark_theme => BasemapStyle::Dark,
            BasemapStyle::Auto => BasemapStyle::Light,
            other => other,
        }
    }

    /// Which vector palette this style tessellates with, or `None` if it draws no vector geometry
    /// (raster basemaps other than hybrid, and `None`). Labels are drawn over every basemap
    /// regardless — this is about the roads/fills.
    pub fn vector_palette(self) -> Option<crate::basemap_style::Palette> {
        match self {
            BasemapStyle::Dark => Some(crate::basemap_style::Palette::Dark),
            BasemapStyle::Light => Some(crate::basemap_style::Palette::Light),
            BasemapStyle::VectorLiberty => Some(crate::basemap_style::Palette::Liberty),
            BasemapStyle::VectorBright => Some(crate::basemap_style::Palette::Bright),
            BasemapStyle::VectorPositron => Some(crate::basemap_style::Palette::Positron),
            BasemapStyle::VectorMidnight => Some(crate::basemap_style::Palette::Midnight),
            BasemapStyle::Presentation => Some(crate::basemap_style::Palette::Presentation),
            BasemapStyle::BlueMap => Some(crate::basemap_style::Palette::Blue),
            BasemapStyle::HighwaySpine => Some(crate::basemap_style::Palette::HighwaySpine),
            BasemapStyle::Obsidian => Some(crate::basemap_style::Palette::Obsidian),
            BasemapStyle::Nocturne => Some(crate::basemap_style::Palette::Nocturne),
            BasemapStyle::Copper => Some(crate::basemap_style::Palette::Copper),
            BasemapStyle::Tidal => Some(crate::basemap_style::Palette::Tidal),
            BasemapStyle::Frost => Some(crate::basemap_style::Palette::Frost),
            BasemapStyle::Dusk => Some(crate::basemap_style::Palette::Dusk),
            BasemapStyle::Graphite => Some(crate::basemap_style::Palette::Graphite),
            BasemapStyle::Electric => Some(crate::basemap_style::Palette::Electric),
            BasemapStyle::Mist => Some(crate::basemap_style::Palette::Mist),
            BasemapStyle::Newsprint => Some(crate::basemap_style::Palette::Newsprint),
            BasemapStyle::Ridge | BasemapStyle::Orbit => Some(crate::basemap_style::Palette::TerrainOverlay),
            BasemapStyle::HybridSatellite => Some(crate::basemap_style::Palette::HybridOverlay),
            _ if self.worldwide_radar() => Some(crate::basemap_style::Palette::Dark),
            _ if self.ndfd_layer().is_some() => Some(crate::basemap_style::Palette::HybridOverlay),
            _ => None,
        }
    }

    /// Stable small id for this style, used to key the GPU/fetch caches so panes showing
    /// different basemaps don't overwrite each other's tiles.
    pub fn key(self) -> u8 {
        // Reserve key 13 for the retired Imagery Topo layer. Later keys must stay stable.
        let index = Self::ALL.iter().position(|s| *s == self).unwrap_or(0) as u8;
        index + u8::from(index >= 13)
    }

    /// Per-style cache subdir so sources don't collide on disk. Keys never appear here.
    fn provider(self, retina: bool, custom: &str) -> String {
        // The user can repoint the custom slot at a different server; hashing the template keeps
        // the old server's tiles from being served for the new one.
        if self == BasemapStyle::CustomXyz {
            return format!("custom-{:08x}", template_hash(custom));
        }
        // 512-px tiles share the tile grid with the 256-px ones they replace, so a cache written
        // before the switch would keep serving blurry 256s from the same paths. Separate dir —
        // and `@2x` tiles get their own for the same reason.
        if self.tiles_are_512() {
            format!("{}-512", self.slug())
        } else if retina && self.has_2x() {
            format!("{}-2x", self.slug())
        } else {
            self.slug().to_string()
        }
    }

    /// Mapbox style-id / MapTiler map-id used in the tile URL.
    fn style_id(self) -> &'static str {
        match self {
            BasemapStyle::MapboxStreets => "streets-v12",
            BasemapStyle::MapboxSatellite => "satellite-v9",
            BasemapStyle::MapboxSatelliteStreets => "satellite-streets-v12",
            BasemapStyle::MapboxOutdoors => "outdoors-v12",
            BasemapStyle::MapboxDark => "dark-v11",
            BasemapStyle::MapboxLight => "light-v11",
            BasemapStyle::MapboxNavDay => "navigation-day-v1",
            BasemapStyle::MapboxNavNight => "navigation-night-v1",
            BasemapStyle::MapTilerStreets => "streets-v2",
            BasemapStyle::MapTilerSatellite => "satellite",
            BasemapStyle::MapTilerOutdoor => "outdoor-v2",
            BasemapStyle::MapTilerTopo => "topo-v2",
            BasemapStyle::MapTilerBasic => "basic-v2",
            BasemapStyle::MapTilerDatavizDark => "dataviz-dark",
            _ => "",
        }
    }

    /// Raster tile URL for `(z, x, y)`. Built-in Dark/Light are the vector MVT basemap and return
    /// `None` here. Provider styles inject the matching key (never logged/cached in a path).
    // Eight arguments because a URL needs all eight: the tile, whether to ask for @2x, and the
    // three user-supplied strings a style might interpolate. A struct here would be one field per
    // argument and one more thing to keep in sync.
    #[allow(clippy::too_many_arguments)]
    fn url(
        self,
        z: u8,
        x: u32,
        y: u32,
        retina: bool,
        mapbox_key: &str,
        maptiler_key: &str,
        custom: &str,
    ) -> Option<String> {
        // `@2x` on the sources that serve it; empty everywhere else, so the URL is unchanged.
        let hi = if retina && self.has_2x() { "@2x" } else { "" };
        match self.provider_kind() {
            Provider::Builtin => match self {
                // ArcGIS MapServer tiles (public). All use `{z}/{y}/{x}` order and serve JPEG.
                BasemapStyle::Ridge => Some(format!(
                    "https://basemap.nationalmap.gov/arcgis/rest/services/USGSShadedReliefOnly/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::Satellite | BasemapStyle::Orbit => Some(format!(
                    "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::UsgsTopo => Some(format!(
                    "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriImagery => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriStreets => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Street_Map/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriTopo => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/{z}/{y}/{x}"
                )),
                // Hybrid is World Imagery underneath; the roads and labels on top come from the
                // vector pipeline, not from a second raster fetch.
                BasemapStyle::HybridSatellite => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}"
                )),
                // These four also answer on `services.arcgisonline.com`, but only `server.` is in
                // the proxy allowlist, so the web build 403s on that host. Same tiles either way.
                BasemapStyle::EsriDarkGray => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriLightGray => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Light_Gray_Base/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriNatGeo => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/NatGeo_World_Map/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::EsriOcean => Some(format!(
                    "https://server.arcgisonline.com/ArcGIS/rest/services/Ocean/World_Ocean_Base/MapServer/tile/{z}/{y}/{x}"
                )),
                BasemapStyle::CustomXyz => valid_xyz_template(custom)
                    .then(|| crate::vector_tiles::fill_template(custom, z, x, y)),
                BasemapStyle::RainViewerGlobal => rainviewer_tile_url(None, z, x, y),
                BasemapStyle::OperaRadar | BasemapStyle::JmaRadar | BasemapStyle::TaiwanRadar | BasemapStyle::KoreaRadar =>
                    crate::world_tiles::tile_url(self, None, z, x, y),
                style if style.ndfd_layer().is_some() => Some(wms_url(
                    &format!("https://digital.weather.gov/ndfd.{}/wms", style.ndfd_region().unwrap()),
                    style.ndfd_layer().unwrap(), z, x, y, "",
                )),
                // Standard XYZ `{z}/{x}/{y}.png` slippy tiles. Single subdomain shard where the
                // provider uses them (ponytail: rotate a-c only if throttled).
                BasemapStyle::OsmStandard => {
                    Some(format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png"))
                }
                BasemapStyle::OpenTopoMap => {
                    Some(format!("https://a.tile.opentopomap.org/{z}/{x}/{y}.png"))
                }
                BasemapStyle::CartoPositron => {
                    Some(format!("https://basemaps.cartocdn.com/light_all/{z}/{x}/{y}{hi}.png"))
                }
                BasemapStyle::CartoDarkMatter => {
                    Some(format!("https://basemaps.cartocdn.com/dark_all/{z}/{x}/{y}{hi}.png"))
                }
                BasemapStyle::CartoVoyager => {
                    Some(format!("https://basemaps.cartocdn.com/rastertiles/voyager/{z}/{x}/{y}{hi}.png"))
                }
                BasemapStyle::OsmHot => {
                    Some(format!("https://a.tile.openstreetmap.fr/hot/{z}/{x}/{y}.png"))
                }
                BasemapStyle::CyclOsm => Some(format!(
                    "https://a.tile-cyclosm.openstreetmap.fr/cyclosm/{z}/{x}/{y}.png"
                )),
                _ => match self.wms_layer() {
                    // The layer's own default time; the fetch loop appends `TIME=` for a
                    // selected frame, the same way it rewrites the GIBS time slot.
                    Some((base, layer, ..)) => Some(wms_url(base, layer, z, x, y, "")),
                    // NASA GIBS WMTS (web mercator), latest GOES imagery. GIBS uses `{z}/{y}/{x}`.
                    None => self.goes_layer().map(|(layer, level)| {
                        format!(
                            "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/{layer}/default/default/GoogleMapsCompatible_Level{level}/{z}/{y}/{x}.png"
                        )
                    }),
                },
            },
            Provider::Mapbox => (!mapbox_key.is_empty()).then(|| {
                format!(
                    "https://api.mapbox.com/styles/v1/mapbox/{}/tiles/512/{z}/{x}/{y}?access_token={mapbox_key}",
                    self.style_id()
                )
            }),
            Provider::MapTiler => (!maptiler_key.is_empty()).then(|| {
                let ext = if self == BasemapStyle::MapTilerSatellite { "jpg" } else { "png" };
                format!(
                    "https://api.maptiler.com/maps/{}/{z}/{x}/{y}.{ext}?key={maptiler_key}",
                    self.style_id()
                )
            }),
        }
    }
}

/// Web-mercator metre bounds of tile `(z, x, y)`, as `(min_x, min_y, max_x, max_y)`.
fn tile_bbox_3857(z: u8, x: u32, y: u32) -> (f64, f64, f64, f64) {
    // Half the side of the square web mercator projects the world into.
    const HALF: f64 = 20_037_508.342_789_244;
    let span = 2.0 * HALF / f64::from(1u32 << z.min(30));
    let min_x = -HALF + f64::from(x) * span;
    let max_y = HALF - f64::from(y) * span;
    (min_x, max_y - span, min_x + span, max_y)
}

/// A WMS 1.3.0 GetMap URL rendering exactly the square that XYZ tile `(z, x, y)` covers.
///
/// `time` is an instant the server's time dimension accepts, or empty for the layer's default.
/// Servers reject an instant that is not on their published step, so the caller picks from
/// the advertised time dimension rather than rounding here.
fn wms_url(base: &str, layer: &str, z: u8, x: u32, y: u32, time: &str) -> String {
    let (x0, y0, x1, y1) = tile_bbox_3857(z, x, y);
    // EPSG:3857 is an easting/northing CRS, so 1.3.0's axis-order rule leaves BBOX as x,y; the
    // swap that rule is famous for only bites on geographic CRSs like EPSG:4326.
    let t = if time.is_empty() {
        String::new()
    } else {
        format!("&TIME={time}")
    };
    format!(
        "{base}?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&CRS=EPSG:3857\
&BBOX={x0:.3},{y0:.3},{x1:.3},{y1:.3}&WIDTH=256&HEIGHT=256&LAYERS={layer}\
&FORMAT=image/png&TRANSPARENT=TRUE{t}"
    )
}

/// Is this a tile-URL template we are willing to fetch?
///
/// Trust boundary: the string comes from the user's settings file, and whatever it points at gets
/// fetched with the app's HTTP client. `https` only — a plain-http template would silently
/// downgrade every tile request — and it has to actually be a slippy template, or every tile
/// would be the same URL hammered a screenful at a time.
pub fn valid_xyz_template(t: &str) -> bool {
    t.starts_with("https://") && t.contains("{z}") && t.contains("{x}") && t.contains("{y}")
}

/// Short stable hash of a custom template, for its cache directory name.
fn template_hash(t: &str) -> u32 {
    // ponytail: FNV-1a, not a crypto hash. This names a cache directory; a collision would serve
    // one custom source's tiles for another, which is why it is 32 bits and not 8.
    let mut h: u32 = 0x811c9dc5;
    for b in t.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// Integer tile ids covering `cam`'s view (zoom clamped to `max_z`) with their world rects.
/// Shared by raster (`max_z` 18) and vector (`max_z` 14) layers.
///
/// `zoom_bias` bumps the fetched tile detail level without changing the covered extent — used to
/// pull sharper raster tiles on high-DPI screens (a 256-px tile stretched over 4× physical pixels
/// looks blurry). The view geometry (`world_per_pixel`) still keys off the camera zoom, so only the
/// tile grid gets finer.
pub fn tile_cover(
    cam: &Camera,
    viewport_px: (f32, f32),
    max_z: u8,
    zoom_bias: f64,
) -> Vec<VisibleTile> {
    let min_z = max_z.min(2);
    let z = (cam.zoom + zoom_bias).round().clamp(f64::from(min_z), f64::from(max_z)) as u8;
    tile_cover_at_level(cam, viewport_px, z)
}

/// Per-pane detail selection with a 0.3-zoom dead band around each rounded boundary.
/// Crossing a boundary decisively still switches promptly; small reversals keep resident detail.
#[derive(Debug, Clone, Copy, Default)]
pub struct DetailLevel { level: Option<u8> }
impl DetailLevel {
    pub fn cover(&mut self, cam: &Camera, viewport: (f32, f32), max: u8, bias: f64) -> Vec<VisibleTile> {
        tile_cover_at_level(cam, viewport, self.level_for(cam, max, bias))
    }

    pub(crate) fn raster_cover(&mut self, style: BasemapStyle, cam: &Camera, viewport: (f32, f32), max: u8, bias: f64) -> Vec<VisibleTile> {
        let level = style.raster_level(self.level_for(cam, max, bias));
        tile_cover_at_level(cam, viewport, level)
    }

    fn level_for(&mut self, cam: &Camera, max: u8, bias: f64) -> u8 {
        let min = max.min(2);
        let q = (cam.zoom + bias).clamp(f64::from(min), f64::from(max));
        let mut z = self.level.unwrap_or(q.round() as u8).clamp(min, max);
        while z < max && q > z as f64 + 0.65 { z += 1; }
        while z > min && q < z as f64 - 0.65 { z -= 1; }
        self.level = Some(z);
        z
    }
}

/// Leave room for the displayed time and its one successor on every pane. The timed
/// WMS, GIBS and radar providers use 256 px tiles on the same grid.
pub(crate) fn fit_playback_cover(
    cam: &Camera, viewport: (f32, f32), mut visible: Vec<VisibleTile>, pane_count: usize,
) -> Vec<VisibleTile> {
    let slots = RASTER_TILE_CACHE.min((RASTER_TILE_BYTES / (256 * 256 * 4)) as usize);
    let per_frame = (slots / (2 * pane_count.max(1))).max(1);
    while visible.len() > per_frame {
        let Some(level) = visible[0].id.0.checked_sub(1) else { break };
        visible = tile_cover_at_level(cam, viewport, level);
    }
    visible
}

fn tile_cover_at_level(cam: &Camera, viewport_px: (f32, f32), mut z: u8) -> Vec<VisibleTile> {
    let ((mut west, mut north), (mut east, mut south)) = cam.visible_bounds(viewport_px);
    if let Some(((left, top), (right, bottom))) = cam.regional_bounds() {
        west = west.max(left);
        north = north.max(top);
        east = east.min(right);
        south = south.min(bottom);
    }
    if cam.globe || cam.pitch_deg != 0.0 || cam.bearing_deg != 0.0 {
        while z > if cam.globe { 2 } else { 0 } {
            let n = (1u32 << z) as f64;
            let count = ((east * n).ceil() - (west * n).floor())
                * ((south * n).ceil() - (north * n).floor());
            if count <= 512.0 { break; }
            z -= 1;
        }
    }
    let n = 1u32 << z;
    let nf = n as f64;
    let x0 = (west * nf).floor() as i64;
    let x1 = (east * nf).ceil() as i64;
    let y0 = ((north * nf).floor() as i64).max(0);
    let y1 = ((south * nf).ceil() as i64).min(n as i64);

    let mut out = Vec::new();
    for ty in y0..y1 {
        for tx in x0..x1 {
            let wrapped_x = tx.rem_euclid(n as i64) as u32;
            let id = (z, wrapped_x, ty as u32);
            // World rect uses the *unwrapped* tx so tiles tile seamlessly across the
            // antimeridian within one view.
            let wx0 = tx as f32 / nf as f32;
            let wy0 = ty as f32 / nf as f32;
            let wx1 = (tx + 1) as f32 / nf as f32;
            let wy1 = (ty + 1) as f32 / nf as f32;
            if cam.globe && !globe_tile_may_be_visible(cam, [wx0, wy0], [wx1, wy1]) { continue; }
            out.push(VisibleTile {
                id,
                world_min: [wx0, wy0],
                world_max: [wx1, wy1],
            });
        }
    }
    out
}

/// Conservative angular-cone test: never reject a tile that can cross the horizon.
fn globe_tile_may_be_visible(cam: &Camera, min: [f32; 2], max: [f32; 2]) -> bool {
    let (_, center_lat) = crate::render::mercator::world_to_lonlat(cam.center.0, cam.center.1);
    let latitude = |y: f32| (std::f64::consts::PI * (1.0 - 2.0 * y as f64)).sinh().atan();
    let south = latitude(max[1]);
    let north = latitude(min[1]);
    let lat = (south + north) / 2.0;
    let dl = ((min[0] as f64 + max[0] as f64) / 2.0 - cam.center.0) * std::f64::consts::TAU;
    let radius = (north - south).abs() / 2.0 + (max[0] - min[0]).abs() as f64 * std::f64::consts::PI;
    if radius >= std::f64::consts::FRAC_PI_2 { return true; }
    let center_lat = center_lat.to_radians();
    let facing = center_lat.sin() * lat.sin() + center_lat.cos() * lat.cos() * dl.cos();
    facing >= -radius.sin()
}

/// Parse the `<Domain>` time list from a GIBS DescribeDomains XML into sorted instants. The
/// domain is comma-separated `start/end/PT{n}M` (or `PT{n}H`) ranges; each is expanded to its
/// discrete steps. Returns at most `limit` most-recent instants.
pub fn parse_goes_domain(xml: &str, limit: usize) -> Vec<chrono::DateTime<chrono::Utc>> {
    use chrono::{DateTime, Utc};
    let Some(start) = xml.find("<Domain>") else {
        return Vec::new();
    };
    let Some(end) = xml[start..].find("</Domain>") else {
        return Vec::new();
    };
    let body = &xml[start + "<Domain>".len()..start + end];
    let mut out: Vec<DateTime<Utc>> = Vec::new();
    for range in body.split(',') {
        let parts: Vec<&str> = range.trim().split('/').collect();
        let (s, e, period) = match parts.as_slice() {
            [s, e, p] => (*s, *e, *p),
            [s] => (*s, *s, "PT10M"), // a lone instant
            _ => continue,
        };
        let (Some(s), Some(e)) = (parse_domain_instant(s), parse_domain_instant(e)) else {
            continue;
        };
        let step_min = parse_iso_minutes(period).unwrap_or(10).max(1);
        let mut t = s;
        while t <= e {
            out.push(t);
            t += chrono::Duration::minutes(step_min);
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.len() > limit {
        out.drain(0..out.len() - limit);
    }
    out
}

/// One bound of a domain range. GIBS writes most of them as full instants, but a layer whose
/// range opens at midnight is written as a bare date — IMERG's reads `2026-08-29/...T11:30:00Z` —
/// and parsing that as an instant fails, which silently dropped the whole range and left the layer
/// with no frames at all.
fn parse_domain_instant(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    use chrono::{DateTime, NaiveDate, Utc};
    if let Ok(t) = s.parse::<DateTime<Utc>>() {
        return Some(t);
    }
    Some(s.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?.and_utc())
}

/// Minutes in an ISO8601 duration like `PT10M` or `PT1H` (only the forms GIBS uses).
fn parse_iso_minutes(p: &str) -> Option<i64> {
    let p = p.strip_prefix("PT")?;
    if let Some(m) = p.strip_suffix('M') {
        m.parse().ok()
    } else if let Some(h) = p.strip_suffix('H') {
        h.parse::<i64>().ok().and_then(|h| h.checked_mul(60))
    } else {
        None
    }
}

/// Which GOES frame times to ask for, given the wall clock and the active pane's radar time.
///
/// Returns the archive hour the window covers (`None` while live) and the window itself. The hour
/// is the refetch key: scrubbing within it reuses the frames already loaded, and only crossing
/// into another hour asks GIBS again.
pub fn goes_window(
    now: chrono::DateTime<chrono::Utc>,
    radar: Option<chrono::DateTime<chrono::Utc>>,
) -> (
    Option<i64>,
    chrono::DateTime<chrono::Utc>,
    chrono::DateTime<chrono::Utc>,
) {
    // Four hours back is well past the point where a pane is replaying rather than lagging.
    let hour = radar
        .filter(|t| now.signed_duration_since(*t) > chrono::Duration::hours(4))
        .map(|t| t.timestamp().div_euclid(3600));
    match hour {
        // Brackets the hour so stepping either way stays inside what was loaded.
        Some(h) => {
            let c = chrono::DateTime::from_timestamp(h * 3600, 0).unwrap_or(now);
            (
                hour,
                c - chrono::Duration::hours(1),
                c + chrono::Duration::hours(2),
            )
        }
        None => (None, now - chrono::Duration::hours(8), now),
    }
}

/// Expand the advertised time dimension of the requested WMS layer, intersecting the
/// requested window before applying the frame limit. Never invent frames for an expired archive.
fn wms_advertised_frame_times(
    xml: &str,
    layer: &str,
    from: chrono::DateTime<chrono::Utc>,
    to: chrono::DateTime<chrono::Utc>,
    limit: usize,
) -> Vec<chrono::DateTime<chrono::Utc>> {
    let mut out = Vec::new();
    if from > to || limit == 0 {
        return out;
    }
    // GeoMet and DWD WMS 1.3 responses use unprefixed Name/Dimension elements.
    // Require the exact requested layer, and do not borrow a sibling's time dimension.
    let Some((_, tail)) = xml.split_once(&format!("<Name>{layer}</Name>")) else {
        return out;
    };
    let Some((body, _)) = tail.split_once("</Layer>") else {
        return out;
    };
    for dimension in body.split("<Dimension ").skip(1) {
        let Some((attrs, tail)) = dimension.split_once('>') else {
            continue;
        };
        if !attrs
            .split_whitespace()
            .any(|a| a == "name=\"time\"" || a == "name='time'")
        {
            continue;
        }
        let Some((times, _)) = tail.split_once("</Dimension>") else {
            continue;
        };
        for range in times.split(',') {
            let parts: Vec<_> = range.trim().split('/').collect();
            match parts.as_slice() {
                [instant] => {
                    if let Some(t) = parse_domain_instant(instant) {
                        if from <= t && t <= to {
                            out.push(t);
                        }
                    }
                }
                [start, end, period] => {
                    let (Some(start), Some(end), Some(minutes)) = (
                        parse_domain_instant(start),
                        parse_domain_instant(end),
                        parse_iso_minutes(period),
                    ) else {
                        continue;
                    };
                    if minutes <= 0 || minutes > 1440 || start > end {
                        continue;
                    }
                    let upper = to.min(end);
                    let lower = from.max(start);
                    if lower > upper {
                        continue;
                    }
                    let step = chrono::Duration::minutes(minutes);
                    let offset = (upper - start).num_seconds() / step.num_seconds();
                    let mut t = start + chrono::Duration::seconds(offset * step.num_seconds());
                    // Bound expansion even if an upstream document contains an enormous range.
                    for _ in 0..limit.min(512) {
                        if t < lower {
                            break;
                        }
                        out.push(t);
                        let Some(previous) = t.checked_sub_signed(step) else {
                            break;
                        };
                        t = previous;
                    }
                }
                _ => {}
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.len() > limit {
        out.drain(..out.len() - limit);
    }
    out
}

/// NDFD advertises discrete future valid times in a `vtit` dimension. Do not synthesize times:
/// the WMS serves its default map for an unavailable VTIT, which would mislabel a forecast.
fn ndfd_advertised_frame_times(
    xml: &str,
    layer: &str,
    from: chrono::DateTime<chrono::Utc>,
    to: chrono::DateTime<chrono::Utc>,
    limit: usize,
    now: chrono::DateTime<chrono::Utc>,
) -> Vec<chrono::DateTime<chrono::Utc>> {
    use chrono::NaiveDateTime;
    if from > to || limit == 0 { return Vec::new(); }
    let Some((_, tail)) = xml.split_once(&format!("<Name>{layer}</Name>")) else { return Vec::new() };
    let Some((body, _)) = tail.split_once("</Layer>") else { return Vec::new() };
    let Some((_, dimension)) = body.split_once("<Dimension name=\"vtit\"") else { return Vec::new() };
    let Some((_, dimension)) = dimension.split_once('>') else { return Vec::new() };
    let Some((values, _)) = dimension.split_once("</Dimension>") else { return Vec::new() };
    let mut out: Vec<_> = values.split(',').filter_map(|stamp| {
        let t = NaiveDateTime::parse_from_str(stamp.trim(), "%Y-%m-%dT%H:%M").ok()?.and_utc();
        (from <= t && t <= to).then_some(t)
    }).collect();
    out.sort_unstable(); out.dedup();
    if out.len() > limit {
        let first_future = out.partition_point(|time| *time < now);
        let start = first_future.min(out.len() - limit);
        out.drain(..start);
        out.truncate(limit);
    }
    out
}

#[derive(serde::Deserialize)]
struct RainviewerIndex {
    host: String,
    radar: RainviewerRadar,
}

#[derive(serde::Deserialize)]
struct RainviewerRadar {
    past: Vec<RainviewerFrame>,
}

#[derive(serde::Deserialize)]
struct RainviewerFrame {
    time: i64,
    path: String,
}

/// The catalog contains opaque per-frame paths rather than timestamps in tile URLs. Keep only
/// the short advertised window; an arbitrary host or path from remote JSON never becomes a URL.
fn rainviewer_frames() -> &'static Mutex<Vec<(i64, String)>> {
    static FRAMES: std::sync::OnceLock<Mutex<Vec<(i64, String)>>> = std::sync::OnceLock::new();
    FRAMES.get_or_init(|| Mutex::new(Vec::new()))
}

fn parse_rainviewer_index(bytes: &[u8]) -> Option<Vec<(i64, String)>> {
    let index: RainviewerIndex = serde_json::from_slice(bytes).ok()?;
    if index.host != "https://tilecache.rainviewer.com" {
        return None;
    }
    let mut frames = index.radar.past.into_iter().filter_map(|frame| {
        let suffix = frame.path.strip_prefix("/v2/radar/")?;
        if suffix.is_empty() || suffix.len() > 64 || !suffix.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        chrono::DateTime::from_timestamp(frame.time, 0)?;
        Some((frame.time, frame.path))
    }).collect::<Vec<_>>();
    frames.sort_unstable_by_key(|(time, _)| *time);
    frames.dedup_by_key(|(time, _)| *time);
    Some(frames)
}

fn rainviewer_tile_url(time: Option<chrono::DateTime<chrono::Utc>>, z: u8, x: u32, y: u32) -> Option<String> {
    let guard = rainviewer_frames().lock().ok()?;
    let (_, path) = match time {
        Some(time) => guard.iter().find(|(stamp, _)| *stamp == time.timestamp())?,
        None => guard.last()?,
    };
    Some(format!("https://tilecache.rainviewer.com{path}/256/{z}/{x}/{y}/2/1_1.png"))
}

/// Fetch imagery frame times for `style` between `from` and `to` (best-effort; empty on failure).
/// GIBS uses DescribeDomains; ECCC and DWD use their WMS availability documents.
///
/// The window is a parameter rather than "the last N hours" because the same call serves the live
/// loop and archive replay: GIBS keeps GeoColor about two weeks back and Band 13 several months,
/// so scrubbing the radar into last week's event can ask for that week's satellite frames.
pub async fn fetch_frame_times(
    client: &reqwest::Client,
    style: BasemapStyle,
    from: chrono::DateTime<chrono::Utc>,
    to: chrono::DateTime<chrono::Utc>,
    limit: usize,
) -> Vec<chrono::DateTime<chrono::Utc>> {
    if matches!(style, BasemapStyle::OperaRadar | BasemapStyle::JmaRadar | BasemapStyle::TaiwanRadar | BasemapStyle::KoreaRadar) {
        return crate::world_tiles::frame_times(client, style, from, to, limit).await.unwrap_or_else(|error| {
            log::warn!("{} catalog: {error}", style.label());
            Vec::new()
        });
    }
    if let Some(layer) = style.ndfd_layer() {
        let url = format!("https://digital.weather.gov/ndfd.{}/wms?REQUEST=GetCapabilities", style.ndfd_region().unwrap());
        let Ok(response) = client.get(wxdata::net::fetch_url(&url))
            .header("User-Agent", USER_AGENT).timeout(wxdata::net::FEED_TIMEOUT)
            .send().await.and_then(reqwest::Response::error_for_status) else { return Vec::new() };
        use futures_util::StreamExt;
        let mut body = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = body.next().await {
            match chunk {
                Ok(chunk) if bytes.len() + chunk.len() <= 1024 * 1024 => bytes.extend_from_slice(&chunk),
                _ => return Vec::new(),
            }
        }
        return std::str::from_utf8(&bytes).map_or_else(|_| Vec::new(), |xml| {
            ndfd_advertised_frame_times(xml, layer, from, to, limit, chrono::Utc::now())
        });
    }
    if style == BasemapStyle::RainViewerGlobal {
        let response = client
            .get(wxdata::net::fetch_url("https://api.rainviewer.com/public/weather-maps.json"))
            .header("User-Agent", USER_AGENT)
            .timeout(wxdata::net::FEED_TIMEOUT)
            .send()
            .await;
        let Ok(response) = response.and_then(reqwest::Response::error_for_status) else {
            return Vec::new();
        };
        use futures_util::StreamExt;
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) if bytes.len() + chunk.len() <= 64 * 1024 => bytes.extend_from_slice(&chunk),
                _ => return Vec::new(),
            }
        }
        let Some(frames) = parse_rainviewer_index(&bytes) else {
            return Vec::new();
        };
        let times = frames.iter().filter_map(|(time, _)| {
            let instant = chrono::DateTime::from_timestamp(*time, 0)?;
            (instant >= from && instant <= to).then_some(instant)
        }).rev().take(limit).collect::<Vec<_>>();
        *rainviewer_frames().lock().unwrap() = frames;
        return times.into_iter().rev().collect();
    }
    if let Some((endpoint, layer, _, _)) = style.wms_layer() {
        // GeoMet returns a ~21 KB layer-filtered document. DWD currently ignores LAYERS for
        // GetCapabilities and returns ~1 MB; both are capped before text parsing.
        let max_bytes = if matches!(style, BasemapStyle::DwdRadarRV | BasemapStyle::DwdRadarWN) {
            2 * 1024 * 1024
        } else {
            256 * 1024
        };
        let url = format!("{endpoint}?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetCapabilities&LAYERS={layer}");
        let response = client.get(wxdata::net::fetch_url(&url))
            .header("User-Agent", USER_AGENT)
            .timeout(wxdata::net::FEED_TIMEOUT).send().await;
        if let Ok(response) = response {
            if let Ok(response) = response.error_for_status() {
                use futures_util::StreamExt;
                // bytes_stream works on native and wasm; Response::chunk is native-only.
                let mut body = response.bytes_stream();
                let mut bytes = Vec::new();
                while let Some(chunk) = body.next().await {
                    match chunk {
                        Ok(chunk) if bytes.len() + chunk.len() <= max_bytes => bytes.extend_from_slice(&chunk),
                        _ => return Vec::new(),
                    }
                }
                if let Ok(xml) = std::str::from_utf8(&bytes) {
                    return wms_advertised_frame_times(xml, layer, from, to, limit);
                }
            }
        }
        return Vec::new();
    }
    let Some((layer, level)) = style.goes_layer() else {
        return Vec::new();
    };
    let from = from.format("%Y-%m-%dT%H:%M:%SZ");
    let to = to.format("%Y-%m-%dT%H:%M:%SZ");
    let url = format!(
        "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/1.0.0/{layer}/default/GoogleMapsCompatible_Level{level}/-180,-90,180,90/{from}--{to}.xml"
    );
    match client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .send()
        .await
    {
        Ok(resp) => match resp.text().await {
            Ok(xml) => parse_goes_domain(&xml, limit),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    }
}

struct FetchedTile {
    id: TileId,
    style: u64,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// A picker thumbnail's state.
enum Thumb {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

/// A finished fetch, or the id of one that failed (so it can leave `requested` and be retried).
type TileResult = Result<FetchedTile, crate::render::TileKey>;

/// How many tile fetches may be in flight at once. A screenful is ~28 tiles, and firing all of
/// them at a CDN at once means 28 TLS handshakes competing for the same radio: the first tile
/// lands later than it would have with a queue behind it.
/// Tile fetches allowed out at once.
///
/// Lower in the browser than on the desktop, and not for bandwidth. Chrome allows six connections
/// per origin, and the web build talks to exactly one origin: every tile, every feed and every
/// radar volume goes to the page's own `/proxy/`. At six this manager could hold all of them by
/// itself, so a provider that stalls does not just stop the basemap — it stops the radar too.
/// Four leaves room for the things the visitor actually came for.
const MAX_INFLIGHT: usize = if cfg!(target_arch = "wasm32") { 4 } else { 6 };

/// How long one tile fetch may take before its slot is taken back.
const TILE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How much later than the request's own deadline the outer one fires.
///
/// The two are not interchangeable and the order matters. `reqwest`'s per-request timeout is the
/// one that *aborts*: on wasm it drives an `AbortController`, which is the only thing that tells
/// the browser to stop. `task::timeout` only drops our future, which frees our bookkeeping and
/// nothing else. Set to the same duration, the outer one can win the race and drop the future
/// before the abort ever fires, so the abort is given a head start and this is the margin.
pub(crate) const BACKSTOP: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a failed tile is left alone before the next visibility pass retries it.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

pub struct TileManager {
    spawner: crate::rt::Spawner,
    client: reqwest::Client,
    tx: Sender<(u64, TileResult)>,
    rx: Receiver<(u64, TileResult)>,
    deferred_ready: Option<(u64, TileResult)>,
    generation: u64,
    /// Repaint handle. Tile fetches finish on a worker thread; without this the frame that would
    /// show them waits for whatever wakes egui next — on Android an idle heartbeat up to 250 ms
    /// away, per tile.
    ctx: Option<egui::Context>,
    /// Fetches currently in flight, shared with the tasks so they can decrement on the way out.
    inflight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Tiles whose fetch failed, and when. Retried after [`RETRY_AFTER`].
    failed: std::collections::HashMap<crate::render::TileKey, wxdata::clock::Instant>,
    requested: HashSet<crate::render::TileKey>,
    /// NDFD's VTIT names a valid time, not an immutable issue. Recheck resident forecast tiles
    /// once per hour even when the selected valid time has not changed.
    ndfd_refresh_hour: i64,
    /// Tiles believed to be live on the GPU, newest-touched first. This mirrors the renderer's
    /// tile map exactly: the CPU side decides what gets evicted and tells the renderer, so the
    /// two can never disagree about whether a tile still exists.
    /// Value is the tile's GPU byte size — 512-px providers cost four times what the 256-px
    /// entry count assumed, so eviction weighs bytes as well as entries.
    uploaded: LruCache<crate::render::TileKey, u32>,
    /// Ids evicted by the last `touch_visible`, handed to the renderer to drop.
    evicted: Vec<crate::render::TileKey>,
    /// Current covers and frame keys across all panes, including their world copies.
    frame_visible: Vec<(u64, VisibleTile)>,
    /// Exact lookaheads may be uploaded, but draw coverage gets first claim on GPU memory.
    frame_prefetch: HashSet<crate::render::TileKey>,
    /// Earlier pane callbacks may still draw fallbacks replaced by this frame's uploads.
    frame_protected: HashSet<crate::render::TileKey>,
    cache_root: Option<std::path::PathBuf>,
    mapbox_key: String,
    maptiler_key: String,
    /// Selected GOES frame time (`None` = latest/`default`). Only affects GOES styles.
    goes_time: Option<chrono::DateTime<chrono::Utc>>,
    /// Ask sources that serve them for `@2x` tiles (high-DPI screen, unmetered link).
    retina: bool,
    /// `{z}/{x}/{y}` template for [`BasemapStyle::CustomXyz`]. Empty until the user sets one.
    custom_template: String,
    /// Deepest zoom the custom source is configured to serve.
    custom_max_z: u8,
    /// Picker thumbnails, keyed by [`BasemapStyle::key`].
    thumbs: std::collections::HashMap<u8, Thumb>,
    thumb_tx: Sender<(u64, u8, Option<FetchedTile>)>,
    thumb_rx: Receiver<(u64, u8, Option<FetchedTile>)>,
}

impl TileManager {
    pub fn new(spawner: crate::rt::Spawner) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let (thumb_tx, thumb_rx) = std::sync::mpsc::channel();
        let client =
            crate::platform::http_timeouts(reqwest::Client::builder().user_agent(USER_AGENT))
                .build()
                .expect("build reqwest client");
        let cache_root = crate::paths::cache_dir().map(|d| d.join("tiles"));
        if let Some(root) = cache_root.clone() {
            sweep_later(root, "tile cache", tile_cache_bytes());
        }
        Self {
            spawner,
            client,
            tx,
            rx,
            ctx: None,
            inflight: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            failed: std::collections::HashMap::new(),
            requested: HashSet::new(),
            ndfd_refresh_hour: chrono::Utc::now().timestamp().div_euclid(3600),
            uploaded: LruCache::new(NonZeroUsize::new(RASTER_TILE_CACHE).unwrap()),
            evicted: Vec::new(),
            frame_visible: Vec::new(),
            frame_prefetch: HashSet::new(),
            frame_protected: HashSet::new(),
            custom_template: String::new(),
            custom_max_z: 19,
            thumbs: std::collections::HashMap::new(),
            thumb_tx,
            thumb_rx,
            deferred_ready: None,
            generation: 0,
            cache_root,
            mapbox_key: String::new(),
            maptiler_key: String::new(),
            goes_time: None,
            retina: false,
        }
    }

    /// Select a GOES frame time (`None` = latest). Returns true if it changed (caller clears the
    /// GPU tile cache). Only meaningful for GOES styles.
    pub fn set_goes_time(&mut self, t: Option<chrono::DateTime<chrono::Utc>>) -> bool {
        if self.goes_time == t {
            return false;
        }
        self.goes_time = t;
        true
    }

    /// Style and exact frame form one texture identity; switching panes does not flush peers.
    pub fn frame_key(&self, style: BasemapStyle) -> u64 {
        Self::key_at(style, self.goes_time)
    }

    fn key_at(style: BasemapStyle, time: Option<chrono::DateTime<chrono::Utc>>) -> u64 {
        let time = if style.timed() { time.map_or(0, |t| t.timestamp() as u64) } else { 0 };
        (time << 8) | u64::from(style.key())
    }

    fn refresh_ndfd_at(&mut self, now: chrono::DateTime<chrono::Utc>) {
        let hour = now.timestamp().div_euclid(3600);
        if self.ndfd_refresh_hour == hour { return; }
        self.ndfd_refresh_hour = hour;
        let mut ndfd_styles = [false; 256];
        for style in BasemapStyle::ALL {
            if style.ndfd_layer().is_some() { ndfd_styles[style.key() as usize] = true; }
        }
        // Leave resident GPU textures in place until replacement bytes arrive. An in-flight
        // tile has not yet been displayed, so let its bounded fetch finish rather than duplicate it.
        self.requested.retain(|key| {
            !ndfd_styles[(key.0 & 0xff) as usize] || !self.uploaded.contains(key)
        });
    }

    /// Turn `@2x` tiles on or off (high-DPI screen, and not on a metered link). Returns true if it
    /// changed, so the caller can clear the GPU cache: the old tiles are a different size.
    pub fn set_retina(&mut self, retina: bool) -> bool {
        if self.retina == retina { return false; }
        self.retina = retina;
        self.invalidate_configuration();
        true
    }

    fn invalidate_configuration(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.requested.clear();
        self.uploaded.clear();
        self.failed.clear();
        self.evicted.clear();
        self.deferred_ready = None;
        self.thumbs.clear();
        self.frame_visible.clear();
        self.frame_prefetch.clear();
        self.frame_protected.clear();
    }

    /// Whether `style` is being fetched at double resolution right now — the caller drops its
    /// retina zoom bias when this is true, since the extra pixels are already in the tile.
    pub fn is_retina(&self, style: BasemapStyle) -> bool {
        self.retina && style.has_2x()
    }

    /// Update the provider API keys (from Settings). Clears fetch state if a key changed so the
    /// active provider style refetches. Keys are held in memory only — never written to a path.
    pub fn set_keys(&mut self, mapbox: &str, maptiler: &str) -> bool {
        if self.mapbox_key == mapbox && self.maptiler_key == maptiler { return false; }
        self.mapbox_key = mapbox.to_string();
        self.maptiler_key = maptiler.to_string();
        self.invalidate_configuration();
        true
    }

    /// This style's picker thumbnail, fetching it the first time it is asked for.
    ///
    /// One z6 tile over the middle of CONUS per style, through the same disk cache as any other
    /// tile. Returns `None` while it is in flight, if it failed, or if the style has no raster
    /// URL — the picker paints a palette swatch in all of those cases, so nothing ever waits on
    /// a network round trip to draw.
    pub fn thumb(
        &mut self,
        style: BasemapStyle,
        ctx: &egui::Context,
    ) -> Option<egui::TextureHandle> {
        while let Ok((generation, key, fetched)) = self.thumb_rx.try_recv() {
            if generation != self.generation { continue; }
            let state = match fetched {
                Some(f) => {
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [f.width as usize, f.height as usize],
                        &f.rgba,
                    );
                    Thumb::Ready(ctx.load_texture(
                        format!("basemap-thumb-{key}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    ))
                }
                None => Thumb::Failed,
            };
            self.thumbs.insert(key, state);
        }
        let key = style.key();
        match self.thumbs.get(&key) {
            Some(Thumb::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        // A cellular link should not spend a screenful of tiles on decoration.
        if crate::platform::is_metered() {
            return None;
        }
        // Small separate budget: the picker opening must not stall the map's own tile fetches.
        // ponytail: flat 4, independent of MAX_INFLIGHT.
        if self
            .thumbs
            .values()
            .filter(|t| matches!(t, Thumb::Loading))
            .count()
            >= 4
        {
            return None;
        }
        let url = style.thumb_url(&self.mapbox_key, &self.maptiler_key, &self.custom_template)?;
        let path = self.cache_root.as_ref().map(|d| {
            d.join(style.provider(false, &self.custom_template))
                .join("default")
                .join("6/14/24")
        });
        self.thumbs.insert(key, Thumb::Loading);
        let client = self.client.clone();
        let tx = self.thumb_tx.clone();
        let ctx2 = self.ctx.clone();
        let generation = self.generation;
        self.spawner.spawn(async move {
            let decoded = load_raster_tile(&client, style, &url, path.as_deref()).await.ok().map(|rgba| {
                let (width, height) = rgba.dimensions();
                FetchedTile { id: (6, 14, 24), style: u64::from(key), rgba: rgba.into_raw(), width, height }
            });
            let _ = tx.send((generation, key, decoded));
            if let Some(ctx) = ctx2 { ctx.request_repaint(); }
        });
        None
    }

    /// Point the custom-XYZ slot at a template. Clears the caches on change, like the key setter
    /// above: the same `(z, x, y)` now means a different server's imagery.
    pub fn set_custom_max_z(&mut self, z: u8) {
        // Clamped rather than trusted: `tile_cover` builds a grid of `4^z` tiles, and a typo in
        // the settings file should not turn into an unbounded fetch loop.
        self.custom_max_z = z.clamp(1, 22);
    }

    pub fn set_custom_template(&mut self, template: &str) -> bool {
        if self.custom_template == template { return false; }
        self.custom_template = template.to_string();
        self.invalidate_configuration();
        true
    }

    /// Integer tile ids covering the current view, and their world-space rects. `zoom_bias`
    /// pulls sharper tiles on high-DPI displays (see [`tile_cover`]).
    pub fn visible(
        &self,
        style: BasemapStyle,
        cam: &Camera,
        viewport_px: (f32, f32),
        zoom_bias: f64,
    ) -> Vec<VisibleTile> {
        tile_cover(cam, viewport_px, self.max_z(style), zoom_bias)
    }

    /// Deepest zoom to fetch for `style` — the measured provider cap, except for the custom slot
    /// where only the user knows.
    pub(crate) fn max_z(&self, style: BasemapStyle) -> u8 {
        if style == BasemapStyle::CustomXyz {
            self.custom_max_z
        } else {
            style.max_raster_z()
        }
    }

    /// Kick off fetches for any visible tiles not yet requested.
    pub fn request_missing(&mut self, style: BasemapStyle, visible: &[VisibleTile]) {
        self.request_tiles(style, visible, MAX_INFLIGHT);
    }

    /// Use the same transfer, upload, and eviction budgets for one lookahead time.
    pub fn prefetch_exact_frame(&mut self, style: BasemapStyle, time: chrono::DateTime<chrono::Utc>, visible: &[VisibleTile]) {
        let previous = self.goes_time.replace(time);
        self.request_tiles(style, visible, MAX_INFLIGHT - 1);
        let key = self.frame_key(style);
        self.frame_prefetch.extend(visible.iter().map(|tile| (key, tile.id)));
        self.goes_time = previous;
    }

    fn request_tiles(&mut self, style: BasemapStyle, visible: &[VisibleTile], limit: usize) {
        use std::sync::atomic::Ordering;
        if style.ndfd_layer().is_some() { self.refresh_ndfd_at(chrono::Utc::now()); }
        let skey = self.frame_key(style);
        self.failed.retain(|_, time| time.elapsed() < RETRY_AFTER);
        for v in visible {
            if self.requested.contains(&(skey, v.id)) {
                continue;
            }
            if self
                .failed
                .get(&(skey, v.id))
                .is_some_and(|t| t.elapsed() < RETRY_AFTER)
            {
                continue;
            }
            // Queue the rest for a later pass rather than dumping a whole screenful on the radio.
            if self.inflight.load(Ordering::Relaxed) >= limit {
                break;
            }
            let (z, x, y) = v.id;
            let source_url = if style == BasemapStyle::RainViewerGlobal {
                rainviewer_tile_url(self.goes_time, z, x, y)
            } else if matches!(style, BasemapStyle::OperaRadar | BasemapStyle::JmaRadar | BasemapStyle::TaiwanRadar | BasemapStyle::KoreaRadar) {
                crate::world_tiles::tile_url(style, self.goes_time, z, x, y)
            } else {
                style.url(z, x, y, self.retina, &self.mapbox_key, &self.maptiler_key, &self.custom_template)
            };
            let Some(mut url) = source_url else {
                continue;
            };
            // GOES frame time: rewrite the `default` time slot in the GIBS URL and tag the cache
            // dir so different frames don't collide. Latest (`None`) keeps `default`.
            let time_tag = match self.goes_time {
                Some(t) if style.timed() => {
                    let iso = t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
                    if matches!(style, BasemapStyle::RainViewerGlobal | BasemapStyle::OperaRadar | BasemapStyle::JmaRadar | BasemapStyle::TaiwanRadar | BasemapStyle::KoreaRadar) {
                        // Its opaque path already names the selected immutable frame.
                    } else if style.ndfd_layer().is_some() {
                        url.push_str(&format!("&VTIT={}", t.format("%Y-%m-%dT%H:%M")));
                    } else if style.wms_layer().is_some() {
                        url.push_str(&format!("&TIME={iso}"));
                    } else {
                        url = url.replace(
                            "/default/GoogleMapsCompatible",
                            &format!("/{iso}/GoogleMapsCompatible"),
                        );
                    }
                    if style.ndfd_layer().is_some() {
                        format!("{}-r{}", t.format("%Y%m%dT%H%M%S"), self.ndfd_refresh_hour)
                    } else {
                        t.format("%Y%m%dT%H%M%S").to_string()
                    }
                }
                _ => "default".to_string(),
            };
            self.requested.insert((skey, v.id));
            let path = self.cache_root.as_ref().map(|d| {
                d.join(style.provider(self.retina, &self.custom_template))
                    .join(&time_tag)
                    .join(format!("{z}/{x}/{y}"))
            });
            let client = self.client.clone();
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            let inflight = self.inflight.clone();
            let generation = self.generation;
            self.inflight.fetch_add(1, Ordering::Relaxed);
            self.spawner.spawn(async move {
                let decoded = wxdata::task::timeout(
                    TILE_TIMEOUT + BACKSTOP,
                    load_raster_tile(&client, style, &url, path.as_deref()),
                ).await.ok().and_then(Result::ok).map(|rgba| {
                    let (width, height) = rgba.dimensions();
                    FetchedTile { id: (z, x, y), style: skey, rgba: rgba.into_raw(), width, height }
                });
                let _ = tx.send((generation, decoded.ok_or((skey, (z, x, y)))));
                inflight.fetch_sub(1, Ordering::Relaxed);
                if let Some(ctx) = ctx { ctx.request_repaint(); }
            });
        }
    }

    /// Max zoom `style` serves (for the chase-pack depth cap).
    pub fn max_pack_z(&self, style: BasemapStyle) -> u8 {
        self.max_z(style)
    }

    /// Whether `style` produces raster tiles a chase pack can pre-download (has a URL, isn't a
    /// time-tagged layer). Takes the style explicitly so it doesn't depend on which pane the
    /// tile manager last rendered.
    pub fn packable(&self, style: BasemapStyle) -> bool {
        style.offline_raster_max_zoom().is_some()
            && style
                .url(
                    0,
                    0,
                    0,
                    false,
                    &self.mapbox_key,
                    &self.maptiler_key,
                    &self.custom_template,
                )
                .is_some()
    }

    /// Build the `(url, cache_path)` jobs for an offline chase pack of the lon/lat bbox over
    /// `z_lo..=z_hi` in `style`. Empty for URL-less (Dark/Light/None) and time-tagged styles. Cache paths
    /// match the live read-through cache so pre-downloads are transparent.
    #[allow(clippy::too_many_arguments)] // scalar bbox mirrors pack_tile_count's tested signature
    pub fn pack_jobs(
        &self,
        style: BasemapStyle,
        min_lon: f64,
        min_lat: f64,
        max_lon: f64,
        max_lat: f64,
        z_lo: u8,
        z_hi: u8,
    ) -> Vec<PackJob> {
        let root = self.cache_root.clone().or_else(|| cfg!(target_arch = "wasm32").then(|| std::path::PathBuf::from("tiles")));
        let Some(root) = root else { return Vec::new() };
        if !self.packable(style) { return Vec::new(); }
        let z_hi = z_hi.min(self.max_z(style));
        // Packs are always 1x: a pack is written once and read on whatever device opens it later.
        let dir = root
            .join(style.provider(false, &self.custom_template))
            .join("default");
        pack_tile_ids(min_lon, min_lat, max_lon, max_lat, style.raster_level(z_lo), z_hi)
            .into_iter()
            .filter(|&(z, _, _)| style.raster_level(z) == z)
            .filter_map(|(z, x, y)| {
                let url = style.url(
                    z,
                    x,
                    y,
                    false,
                    &self.mapbox_key,
                    &self.maptiler_key,
                    &self.custom_template,
                )?;
                Some((url, dir.join(format!("{z}/{x}/{y}"))))
            })
            .collect()
    }

    /// Elevation-tile jobs for the same bbox, so a chase pack carries the DEM the beam-blockage
    /// overlay needs when the radio is off. One fixed zoom ([`crate::elevation::DEM_ZOOM`]), so
    /// this adds tens of tiles, not thousands — and it is independent of the basemap style, which
    /// is why it is its own call rather than a branch inside [`Self::pack_jobs`].
    pub fn dem_pack_jobs(
        &self,
        min_lon: f64,
        min_lat: f64,
        max_lon: f64,
        max_lat: f64,
    ) -> Vec<PackJob> {
        let z = crate::elevation::zoom();
        let root = self.cache_root.clone().or_else(|| cfg!(target_arch = "wasm32").then(|| std::path::PathBuf::from("tiles")));
        let Some(root) = root else { return Vec::new() };
        pack_tile_ids(min_lon, min_lat, max_lon, max_lat, z, z)
            .into_iter()
            .map(|(_, x, y)| {
                (
                    crate::elevation::tile_url(x, y),
                    crate::elevation::tile_path(&root, x, y),
                )
            })
            .collect()
    }

    /// Drain finished fetches into upload-ready tiles (each returned exactly once).
    pub fn drain_ready(&mut self) -> Vec<PendingTile> {
        self.drain_ready_budget(&mut crate::map_work::UploadBudget::legacy_batch())
    }

    pub fn drain_ready_budget(&mut self, budget: &mut crate::map_work::UploadBudget) -> Vec<PendingTile> {
        self.drain_ready_filtered(budget, false)
    }

    /// Call after every pane registered its cover; obsolete completions cost no upload budget.
    pub fn drain_ready_for_frame(&mut self, budget: &mut crate::map_work::UploadBudget) -> Vec<PendingTile> {
        self.drain_ready_filtered(budget, true)
    }

    fn drain_ready_filtered(&mut self, budget: &mut crate::map_work::UploadBudget, current_frame: bool) -> Vec<PendingTile> {
        let mut ready = Vec::new();
        // Uploading every tile that finished during a network burst turns one otherwise smooth
        // pan frame into a wall of texture allocation. Two matches the vector-tile budget; the
        // caller requests another frame while this batch is non-empty, so the queue still drains.
        let mut examined = 0;
        while !budget.exhausted() && examined < 32 {
            examined += 1;
            let Some((generation, t)) = self.deferred_ready.take().or_else(|| self.rx.try_recv().ok()) else { break };
            if generation != self.generation { continue; }
            let t = match t {
                Ok(t) => t,
                Err(id) => {
                    // Out of `requested` so the next visibility pass is the retry, and into
                    // `failed` so that pass isn't the very next frame.
                    self.requested.remove(&id);
                    self.failed.insert(id, wxdata::clock::Instant::now());
                    if let Some(ctx) = &self.ctx { ctx.request_repaint_after(RETRY_AFTER); }
                    continue;
                }
            };
            let key = (t.style, t.id);
            if current_frame && !self.frame_prefetch.contains(&key) && !self.frame_visible.iter().any(|(style, visible)| {
                *style == key.0 && crate::render::raster_tile_quads(*style, visible,
                    |id| *id == key || self.uploaded.contains(id)).iter().any(|quad| quad.0 == key)
            }) {
                self.requested.remove(&key);
                continue;
            }
            if !budget.take(t.width as usize * t.height as usize * 4) {
                self.deferred_ready = Some((generation, Ok(t)));
                break;
            }
            self.failed.remove(&key);
            // `push` (not `put`) hands back whatever it evicted, so the renderer can free the
            // texture instead of leaking it.
            let bytes = t.width * t.height * 4;
            // Defer eviction until all new tiles can replace their fallbacks together.
            if current_frame && self.uploaded.len() == self.uploaded.cap().get() && !self.uploaded.contains(&key) {
                self.uploaded.resize(NonZeroUsize::new(self.uploaded.len() + 1).unwrap());
            }
            let evicted = self.uploaded.push(key, bytes);
            if let Some((id, _)) = evicted.filter(|(id, _)| *id != key) {
                self.requested.remove(&id);
                self.evicted.push(id);
            }
            ready.push(PendingTile {
                id: t.id,
                style: t.style,
                rgba: t.rgba,
                width: t.width,
                height: t.height,
            });
        }
        if budget.exhausted() || self.deferred_ready.is_some() || examined == 32 {
            if let Some(ctx) = &self.ctx { ctx.request_repaint(); }
        }
        ready
    }

    /// Repaint handle for the fetch tasks — set once at startup.
    pub fn set_ctx(&mut self, ctx: egui::Context) {
        self.ctx = Some(ctx);
    }

    /// Register this frame's cover. Called once per pane, because panes can
    /// show different basemaps and each pane's tiles must survive the others' eviction pass.
    /// Eviction itself runs once per frame in [`Self::evict_excess`], after every pane has been
    /// counted — evicting mid-frame would drop tiles a later pane still needs.
    pub fn promote_visible(&mut self, style: BasemapStyle, visible: &[VisibleTile]) {
        let skey = self.frame_key(style);
        for v in visible {
            self.frame_protected.extend(crate::render::raster_tile_quads(skey, v,
                |id| self.uploaded.contains(id)).into_iter().map(|quad| quad.0));
        }
        self.frame_visible.extend(visible.iter().map(|v| (skey, *v)));
    }

    pub fn visible_failed(&self, style: BasemapStyle, visible: &[VisibleTile]) -> bool {
        self.visible_failed_at(style, self.goes_time, visible)
    }

    pub fn visible_failed_at(&self, style: BasemapStyle, time: Option<chrono::DateTime<chrono::Utc>>, visible: &[VisibleTile]) -> bool {
        let key = Self::key_at(style, time);
        visible.iter().any(|tile| self.failed.get(&(key, tile.id)).is_some_and(|time| time.elapsed() < RETRY_AFTER))
    }

    pub fn visible_ready(&self, style: BasemapStyle, visible: &[VisibleTile]) -> bool {
        self.visible_ready_at(style, self.goes_time, visible)
    }

    pub fn visible_ready_at(&self, style: BasemapStyle, time: Option<chrono::DateTime<chrono::Utc>>, visible: &[VisibleTile]) -> bool {
        let key = Self::key_at(style, time);
        !visible.is_empty() && visible.iter().all(|tile| self.uploaded.contains(&(key, tile.id)))
    }

    /// Shrink the cache back to its resting size and return what fell out, so the renderer can
    /// free those textures. Run after the last pane's [`Self::promote_visible`].
    pub fn evict_excess(&mut self) -> Vec<crate::render::TileKey> {
        self.frame_protected.extend(self.frame_visible.iter().flat_map(|(style, visible)| {
            crate::render::raster_tile_quads(*style, visible, |id| self.uploaded.contains(id))
                .into_iter().map(|quad| quad.0)
        }));
        // A partly uploaded successor must survive until its last tile arrives. During playback
        // its footprint is capped by fit_playback_cover. Release it on the first frame without
        // a lookahead so idle panes immediately return to the normal cache budget.
        self.frame_protected.extend(self.frame_prefetch.drain().filter(|key| self.uploaded.contains(key)));
        let protected = std::mem::take(&mut self.frame_protected);
        for id in &protected { self.uploaded.promote(id); }
        // Grow to fit a wide (or multi-pane) frame: the cap is a resting size, not a per-frame
        // limit. An evicted tile also drops out of `requested`, so revisiting that area re-fetches
        // it (from disk, usually) instead of leaving a black square.
        let want = RASTER_TILE_CACHE.max(self.frame_visible.len().max(protected.len()) + 16);
        // What this frame drew must survive the byte sweep, exactly as it survives the entry cap.
        let floor = protected.len();
        self.frame_visible.clear();
        // Entry count alone let a 512-px provider (Mapbox/MapTiler, Carto @2x) hold four times
        // the intended GPU memory. Cheap to total: at most `want` entries.
        while self.uploaded.len() > floor.max(1)
            && self.uploaded.iter().map(|(_, b)| *b as u64).sum::<u64>() > RASTER_TILE_BYTES
        {
            match self.uploaded.pop_lru() {
                Some((id, _)) => {
                    self.requested.remove(&id);
                    self.evicted.push(id);
                }
                None => break,
            }
        }
        // Pop down to size FIRST: shrinking an `LruCache` evicts silently, and a silently evicted
        // tile is a texture the renderer never hears about again.
        while self.uploaded.len() > want {
            if let Some((id, _)) = self.uploaded.pop_lru() {
                self.requested.remove(&id);
                self.evicted.push(id);
            }
        }
        if self.uploaded.cap().get() != want {
            self.uploaded.resize(NonZeroUsize::new(want).unwrap());
        }
        while self.uploaded.len() > want {
            if let Some((id, _)) = self.uploaded.pop_lru() {
                self.requested.remove(&id);
                self.evicted.push(id);
            }
        }
        std::mem::take(&mut self.evicted)
    }
}

/// Fetch and decode all `visible` tiles for `style` (used by the headless verify harness,
/// which has no async drain loop). Missing tiles are skipped.
pub async fn fetch_visible(
    client: &reqwest::Client,
    style: BasemapStyle,
    visible: &[VisibleTile],
    mapbox_key: &str,
    maptiler_key: &str,
) -> Vec<PendingTile> {
    if visible.is_empty() { return Vec::new(); }
    // Standalone renders have no UI timeline to initialize these catalogs. Resolve one actual
    // observed frame up front and pin it across the whole image, including WMS sources.
    let latest = if style.worldwide_radar() {
        if style == BasemapStyle::KoreaRadar {
            crate::world_tiles::discover_providers(client).await;
        }
        let now = chrono::Utc::now();
        let Some(time) = fetch_frame_times(client, style, now - chrono::Duration::hours(3), now, 1)
            .await.into_iter().max() else {
            log::warn!("{}: no recent advertised radar frame", style.label());
            return Vec::new();
        };
        Some(time)
    } else { None };
    let mut out = Vec::new();
    for v in visible {
        let (z, x, y) = v.id;
        let source_url = if style == BasemapStyle::RainViewerGlobal {
            rainviewer_tile_url(latest, z, x, y)
        } else if matches!(style, BasemapStyle::OperaRadar | BasemapStyle::JmaRadar | BasemapStyle::TaiwanRadar | BasemapStyle::KoreaRadar) {
            crate::world_tiles::tile_url(style, latest, z, x, y)
        } else {
            style.url(z, x, y, false, mapbox_key, maptiler_key, "")
        };
        let Some(mut url) = source_url else {
            continue;
        };
        if let Some(time) = latest.filter(|_| style.wms_layer().is_some()) {
            url.push_str(&format!("&TIME={}", time.format("%Y-%m-%dT%H:%M:%SZ")));
        }
        match load_raster_tile(client, style, &url, None).await {
            Ok(rgba) => {
                let (width, height) = rgba.dimensions();
                out.push(PendingTile { id: v.id, style: u64::from(style.key()), rgba: rgba.into_raw(), width, height });
            }
            Err(e) => log::warn!("tile fetch/decode {url}: {e}"),
        }
    }
    out
}

/// Maximum encoded size for one raster/vector tile, including disk and offline cache reads.
pub(crate) const MAX_TILE_BYTES: usize = crate::image_load::MAX_BYTES;

/// Read-through disk cache: return the cached tile if present, else fetch and store it.
/// Decoders use `load_tile_decoded` to evict corrupt entries and retry once.
pub(crate) async fn load_tile_bytes(
    client: &reqwest::Client,
    url: &str,
    path: Option<&std::path::Path>,
) -> anyhow::Result<Vec<u8>> {
    load_tile_decoded(client, url, path, |bytes| async move { Ok(bytes) }).await
}

async fn load_tile_bytes_inner(
    client: &reqwest::Client,
    url: &str,
    path: Option<&std::path::Path>,
    refresh: bool,
    write_cache: bool,
) -> anyhow::Result<Vec<u8>> {
    let weather = crate::weather_tile_cache::is_weather_tile(url);
    let max_bytes = if weather { 4 * 1024 * 1024 } else { MAX_TILE_BYTES };
    if refresh && weather { crate::weather_tile_cache::invalidate(url); }
    if !refresh {
        if weather {
            if let Some(bytes) = crate::weather_tile_cache::get(url) {
                anyhow::ensure!(bytes.len() <= max_bytes, "Cached tile exceeds size limit");
                return Ok(bytes.as_ref().clone());
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(bytes) = crate::offline::cached_tile(url).await {
            anyhow::ensure!(bytes.len() <= max_bytes, "Cached tile exceeds size limit");
            return Ok(bytes);
        }
        if let Some(p) = path {
            if let Ok(file) = std::fs::File::open(p) {
                use std::io::Read;
                let mut bytes = Vec::new();
                file.take(max_bytes as u64 + 1).read_to_end(&mut bytes)?;
                anyhow::ensure!(bytes.len() <= max_bytes, "Cached tile exceeds size limit");
                return Ok(bytes);
            }
        }
    }
    // Browser builds cannot fetch most tile hosts directly — they send no CORS header — so the
    // request goes to the page's own `/proxy/{host}/...` instead, which also means one visitor's
    // tile is the next visitor's edge-cache hit. `fetch_url` leaves the keyed providers alone:
    // api.mapbox.com and api.maptiler.com answer CORS themselves, and proxying them would put a
    // user's API key in a shared cache. Native builds get the URL back unchanged.
    let http = client.clone();
    let request_url = wxdata::net::fetch_url(url);
    let source_url = url.to_owned();
    let bytes = wxdata::shared_read::bytes(format!("tile:{refresh}:{request_url}"), async move {
        let _permit = if weather { Some(crate::weather_tile_cache::start(&source_url).await?) } else { None };
        let mut request = http.get(request_url).timeout(TILE_TIMEOUT);
        if refresh { request = request.header(reqwest::header::CACHE_CONTROL, "no-cache"); }
        let response = request.send().await?.error_for_status()?;
        anyhow::ensure!(response.content_length().is_none_or(|n| n <= max_bytes as u64), "Tile exceeds size limit");
        use futures_util::StreamExt;
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            anyhow::ensure!(bytes.len().saturating_add(chunk.len()) <= max_bytes, "Tile exceeds size limit");
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }).await?;
    if weather && write_cache { crate::weather_tile_cache::put(url, Arc::clone(&bytes)); }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = path.filter(|_| write_cache) {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = write_tile_cache(p, bytes.as_slice());
        if let Some(root) = crate::paths::cache_dir() {
            for sub in ["tiles", "vector"] {
                let cache = root.join(sub);
                if p.starts_with(&cache) {
                    sweep_later(cache, "map cache", tile_cache_bytes());
                }
            }
        }
    }
    Ok(bytes.as_ref().clone())
}

/// A bad cached response must not survive every subsequent decode attempt.
pub(crate) async fn load_tile_decoded<T, F, Fut>(
    client: &reqwest::Client, url: &str, path: Option<&std::path::Path>, decode: F,
) -> anyhow::Result<T>
where
    F: Fn(Vec<u8>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    load_tile_decoded_with_cache(client, url, path, true, decode).await
}

async fn load_tile_decoded_with_cache<T, F, Fut>(
    client: &reqwest::Client, url: &str, path: Option<&std::path::Path>, write_cache: bool, decode: F,
) -> anyhow::Result<T>
where
    F: Fn(Vec<u8>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    for attempt in 0..2 {
        let decoded = async {
            let bytes = load_tile_bytes_inner(client, url, path, attempt > 0, write_cache).await?;
            decode(bytes).await
        }.await;
        match decoded {
            Ok(tile) => return Ok(tile),
            Err(error) => {
                if let Some(path) = path { let _ = std::fs::remove_file(path); }
                crate::weather_tile_cache::invalidate(url);
                crate::offline::invalidate_tile(url).await;
                if attempt == 1 { return Err(error); }
            }
        }
    }
    unreachable!()
}

async fn load_raster_tile(client: &reqwest::Client, style: BasemapStyle, url: &str, path: Option<&std::path::Path>) -> anyhow::Result<image::RgbaImage> {
    if url.starts_with("world-radar:") { return crate::world_tiles::load_tile(client, url).await; }
    load_tile_decoded(client, url, path, |bytes| async move {
        wxdata::task::blocking(move || {
            let mut rgba = crate::image_load::decode_tile(&bytes)?;
            // Tone the ground once, before upload. Never tint roads, labels or radar pixels.
            if matches!(style, BasemapStyle::Ridge | BasemapStyle::Orbit) {
                for pixel in rgba.pixels_mut() {
                    if style == BasemapStyle::Ridge {
                        let shade = (i16::from(pixel[0]) - 180).clamp(-42, 60);
                        for (ch, base) in pixel.0[..3].iter_mut().zip([51, 70, 49]) {
                            *ch = (base + shade) as u8;
                        }
                    } else {
                        for ch in &mut pixel.0[..3] {
                            *ch = (u16::from(*ch) * 3 / 4) as u8;
                        }
                    }
                }
            }
            Ok(rgba)
        }).await?
    }).await
}

#[cfg(not(target_arch = "wasm32"))]
fn write_tile_cache(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let pending = path.with_extension(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    // Cache files can be re-downloaded; atomic replacement needs no per-tile fsync.
    let result = std::fs::write(&pending, bytes).and_then(|_| crate::settings::replace_file(&pending, path));
    if result.is_err() { let _ = std::fs::remove_file(pending); }
    result
}

/// How much GPU memory the uploaded raster tiles may rest at. This is the budget the entry cap
/// below was always *meant* to express; entries alone under-counted a 512-px provider fourfold.
const RASTER_TILE_BYTES: u64 = if cfg!(target_os = "android") {
    34 * 1024 * 1024
} else if cfg!(target_arch = "wasm32") {
    50 * 1024 * 1024
} else {
    134 * 1024 * 1024
};

/// How many uploaded raster tiles to keep, whatever their size. Still a hard ceiling because
/// `MAX_TILE_VERTS` sizes the vertex buffer to it; [`RASTER_TILE_BYTES`] is the memory budget.
const RASTER_TILE_CACHE: usize = if cfg!(target_os = "android") {
    128
} else if cfg!(target_arch = "wasm32") {
    192
} else {
    512
};

/// Largest the on-disk tile cache may get. It grows by ~20 KB a tile and nothing ever removed
/// anything, so a few long sessions of panning could quietly fill a phone.
// Two independently swept caches share a 250 MB maximum through equal reservations.
pub(crate) const DISK_CACHE_BYTES: u64 = 125 * 1024 * 1024;

/// User overrides for the two disk caps, in bytes; 0 means "use the platform default".
///
/// Globals because the sweeps run from three places that construct before — and without — the
/// settings: the raster and vector tile managers, and the startup volume sweep. One `set` at
/// startup beats threading a cap through every constructor.
static TILE_CAP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static VOLUME_CAP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Apply the user's cap settings (in MB, 0 = platform default). Call once, before the managers.
pub(crate) fn set_cache_caps(tile_mb: u32, volume_mb: u32) {
    use std::sync::atomic::Ordering::Relaxed;
    TILE_CAP.store(u64::from(tile_mb) * 1024 * 1024, Relaxed);
    VOLUME_CAP.store(u64::from(volume_mb) * 1024 * 1024, Relaxed);
}

/// Cap for each on-disk tile cache; the two equal caps form the combined 250 MB ceiling.
pub(crate) fn tile_cache_bytes() -> u64 {
    match TILE_CAP.load(std::sync::atomic::Ordering::Relaxed) {
        0 => DISK_CACHE_BYTES,
        n => n.min(DISK_CACHE_BYTES),
    }
}

/// Cap for the on-disk radar-volume cache.
pub(crate) fn volume_cache_bytes() -> u64 {
    match VOLUME_CAP.load(std::sync::atomic::Ordering::Relaxed) {
        0 => VOLUME_CACHE_BYTES,
        n => n,
    }
}

/// Trim `root` to `cap` bytes, deleting oldest-touched files first.
///
/// Runs once at startup on its own thread: a cache sweep mid-session would race the fetch tasks
/// writing into it, and a file deleted out from under a read just gets re-fetched anyway. Chase
/// packs live under the tile root and are deliberately not spared — they are re-downloadable, and
/// a pack the user still cares about is a pack they have been looking at recently.
/// How long a cache sweep waits before it starts.
///
/// Four janitor threads used to walk four cache trees while the app was still opening its window,
/// reading its settings and asking for its first tiles — competing for the same disk with the
/// reads a launch is actually waiting on. Nothing here is urgent: these caps are tripwires
/// against a cache that grew for weeks.
#[cfg(not(target_arch = "wasm32"))]
fn janitor_delay() -> std::time::Duration {
    // Tests want the same thread, spawn and drain, not the wait.
    match cfg!(test) {
        true => std::time::Duration::from_millis(50),
        false => std::time::Duration::from_secs(20),
    }
}

/// One sweep job: the directory, what to call it in the log, and its cap.
#[cfg(not(target_arch = "wasm32"))]
struct SweepJob(std::path::PathBuf, &'static str, u64);

#[cfg(not(target_arch = "wasm32"))]
static JANITOR: std::sync::Mutex<(Vec<SweepJob>, bool)> =
    std::sync::Mutex::new((Vec::new(), false));

/// Queue a cache sweep for the shared janitor: one thread, started once, running every queued
/// sweep in turn after [`janitor_delay`].
///
/// ponytail: a `Vec` and a `bool` rather than a channel — the queue is four entries deep at
/// startup and empty forever after.
pub(crate) fn sweep_later(root: std::path::PathBuf, label: &'static str, cap: u64) {
    // The browser has no cache directory to sweep and no threads to sweep it with; the callers
    // are the same on both targets so the caps have one definition, not two.
    #[cfg(target_arch = "wasm32")]
    let _ = (root, label, cap);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Ok(mut j) = JANITOR.lock() else { return };
        if j.0.iter().any(|job| job.0 == root) { return; }
        j.0.push(SweepJob(root, label, cap));
        if j.1 {
            return;
        }
        j.1 = true;
        std::thread::spawn(|| {
            std::thread::sleep(janitor_delay());
            loop {
                // The flag is cleared under the same lock the queue is popped from, so a sweep
                // queued after this thread gives up starts a new one rather than being forgotten.
                let job = {
                    let Ok(mut j) = JANITOR.lock() else { return };
                    match j.0.pop() {
                        Some(job) => job,
                        None => {
                            j.1 = false;
                            return;
                        }
                    }
                };
                sweep_cache_dir(&job.0, job.1, job.2);
            }
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sweep_cache_dir(root: &std::path::Path, label: &str, cap: u64) {
    fn walk(
        dir: &std::path::Path,
        out: &mut Vec<(std::time::SystemTime, u64, std::path::PathBuf)>,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                walk(&e.path(), out);
            } else {
                let t = md.modified().unwrap_or(std::time::UNIX_EPOCH);
                out.push((t, md.len(), e.path()));
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    let pinned = crate::offline::pinned_paths();
    let total: u64 = files.iter().map(|(_, n, _)| *n).sum();
    if total <= cap {
        return;
    }
    files.sort_by_key(|(t, _, _)| *t); // oldest first
    let mut freed = 0u64;
    for (_, n, path) in files {
        if total - freed <= cap {
            break;
        }
        if !pinned.contains(&path) && std::fs::remove_file(&path).is_ok() {
            freed += n;
        }
    }
    // Was "{n} MB over cap, freed {n} MB" with the same number twice (they are equal by
    // construction) and MB-as-1e6 against MiB caps, which read as a sweep that had done nothing.
    log::info!(
        "{label}: {:.0} MB (cap {:.0} MB), freed {:.0} MB",
        total as f64 / (1024.0 * 1024.0),
        cap as f64 / (1024.0 * 1024.0),
        freed as f64 / (1024.0 * 1024.0)
    );
}

/// Default cap for the on-disk volume cache. An Archive II volume is 3-8 MB, so the desktop cap
/// holds a few hundred — an afternoon of scrubbing one event — and the phone cap a couple of dozen.
/// The Storage tab can override it; see [`volume_cache_bytes`].
pub(crate) const VOLUME_CACHE_BYTES: u64 = if cfg!(target_os = "android") {
    300 * 1024 * 1024
} else {
    2 * 1024 * 1024 * 1024
};

/// Cap applied to each of the small caches — zone geometry, RAOB soundings, server snapshots,
/// placefile icons — separately (see the sweep loop in `App::new`). Zone and RAOB data is a few MB
/// in normal use; snapshots on a long-lived box are not, which is what the tripwire is for.
pub(crate) const SMALL_CACHE_BYTES: u64 = 50 * 1024 * 1024;

/// A chase-pack download job: the tile URL and the disk path to cache it at.
pub type PackJob = (String, std::path::PathBuf);

/// Number of tiles a chase-pack download covers over zoom `z_lo..=z_hi` for the lon/lat bbox.
/// Pure — the drawer's Map section calls it each frame for a live size estimate. `≈ tiles × 25 KB`.
pub fn pack_tile_count(
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
    z_lo: u8,
    z_hi: u8,
) -> u64 {
    let z_hi = z_hi.min(22); // guard the shifts below — a junk CLI zmax must not overflow 1<<z
    let a = crate::render::mercator::lonlat_to_world(min_lon, min_lat);
    let b = crate::render::mercator::lonlat_to_world(max_lon, max_lat);
    let (wxmin, wxmax) = (a.0.min(b.0), a.0.max(b.0));
    let (wymin, wymax) = (a.1.min(b.1), a.1.max(b.1));
    let mut count = 0u64;
    for z in z_lo..=z_hi {
        let n = 1u64 << z;
        let nf = n as f64;
        let tx0 = (wxmin * nf).floor() as i64;
        let tx1 = (wxmax * nf).ceil() as i64;
        let ty0 = ((wymin * nf).floor() as i64).max(0);
        let ty1 = ((wymax * nf).ceil() as i64).min(n as i64);
        let width = tx1.saturating_sub(tx0).max(0) as u64;
        let height = (ty1 - ty0).max(0) as u64;
        count = count.saturating_add(width.saturating_mul(height));
    }
    count
}

/// The `(z, x, y)` tile ids covering the lon/lat bbox over `z_lo..=z_hi` (x wrapped into range).
/// Shared by the raster and vector chase-pack job builders.
pub(crate) fn pack_tile_ids(
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
    z_lo: u8,
    z_hi: u8,
) -> Vec<TileId> {
    let z_hi = z_hi.min(22); // guard 1u32 << z (see pack_tile_count)
    let a = crate::render::mercator::lonlat_to_world(min_lon, min_lat);
    let b = crate::render::mercator::lonlat_to_world(max_lon, max_lat);
    let (wxmin, wxmax) = (a.0.min(b.0), a.0.max(b.0));
    let (wymin, wymax) = (a.1.min(b.1), a.1.max(b.1));
    let mut ids = Vec::new();
    for z in z_lo..=z_hi {
        let n = 1u32 << z;
        let nf = n as f64;
        let tx0 = (wxmin * nf).floor() as i64;
        let tx1 = (wxmax * nf).ceil() as i64;
        let ty0 = ((wymin * nf).floor() as i64).max(0);
        let ty1 = ((wymax * nf).ceil() as i64).min(n as i64);
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                ids.push((z, tx.rem_euclid(n as i64) as u32, ty as u32));
            }
        }
    }
    ids
}

async fn load_pack_tile(client: &reqwest::Client, url: &str, path: &std::path::Path) -> anyhow::Result<Vec<u8>> {
    let kind = crate::offline::TileKind::from_cache_path(path);
    // The pack writes accepted bytes only after validation and its size/cancellation checks.
    load_tile_decoded_with_cache(client, url, Some(path), false, |bytes| async move {
        wxdata::task::blocking(move || {
            kind.validate(&bytes)?;
            Ok(bytes)
        }).await?
    }).await
}

/// Download a user-selected area with at most four requests; every success is persisted.
pub fn start_pack_download(
    spawner: &crate::rt::Spawner,
    jobs: Vec<PackJob>,
    cancel: Arc<AtomicBool>,
    tx: Sender<Result<u64, String>>,
    #[cfg(target_arch = "wasm32")] cache_name: String,
) {
    let spawner = spawner.clone();
    #[cfg(not(target_arch = "wasm32"))]
    let worker_spawner = spawner.clone();
    spawner.spawn(async move {
        if !crate::offline::within_budget(jobs.len() as u64, 0) {
            let _ = tx.send(Err("Area exceeds 3,000 tiles; zoom in before downloading".into()));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = crate::offline::prepare((jobs.len() as u64 * 25_000).min(crate::offline::BYTE_LIMIT)).await {
            let _ = tx.send(Err(error.to_string()));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        let expected = jobs.iter().map(|(url, _)| wxdata::net::fetch_url(url))
            .collect::<std::collections::HashSet<_>>().len();
        let queue = Arc::new(Mutex::new(jobs.into_iter()));
        let bytes_used = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let client = reqwest::Client::builder().user_agent(USER_AGENT).build().expect("build reqwest client");
        #[cfg(target_arch = "wasm32")]
        let mut workers = Vec::with_capacity(4);
        for _ in 0..4 {
            #[cfg(target_arch = "wasm32")]
            let cache_name = cache_name.clone();
            let (queue, cancel, tx, client, bytes_used) = (queue.clone(), cancel.clone(), tx.clone(), client.clone(), bytes_used.clone());
            let worker = async move {
                loop {
                    if cancel.load(Ordering::Relaxed) { break; }
                    let Some((url, path)) = queue.lock().unwrap().next() else { break };
                    let result: anyhow::Result<u64> = async {
                        let bytes = load_pack_tile(&client, &url, &path).await?;
                        let total = bytes_used.fetch_add(bytes.len() as u64, Ordering::Relaxed).saturating_add(bytes.len() as u64);
                        anyhow::ensure!(total <= crate::offline::BYTE_LIMIT, "Area exceeds 50 MB; choose a smaller area");
                        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "Download cancelled");
                        #[cfg(target_arch = "wasm32")]
                        crate::offline::store_tile(&cache_name, &url, &bytes).await?;
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
                            // A pack must propagate disk-full errors; the ordinary cache is best effort.
                            write_tile_cache(&path, &bytes)?;
                        }
                        Ok(bytes.len() as u64)
                    }.await;
                    if result.is_err() { cancel.store(true, Ordering::Relaxed); }
                    let _ = tx.send(result.map_err(|e| e.to_string()));
                }
            };
            #[cfg(target_arch = "wasm32")]
            workers.push(worker);
            #[cfg(not(target_arch = "wasm32"))]
            worker_spawner.spawn(worker);
        }
        #[cfg(target_arch = "wasm32")]
        {
            futures_util::future::join_all(workers).await;
            if !cancel.load(Ordering::Relaxed) {
                if let Err(error) = crate::offline::complete(&cache_name, expected).await {
                    let _ = tx.send(Err(error.to_string()));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn corrupt_tile_cache_is_replaced_once_and_bad_responses_are_removed() {
        use std::io::{Read, Write};
        let client = reqwest::Client::new();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let mut oversized_png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(8193, 1).write_to(&mut oversized_png, image::ImageFormat::Png).unwrap();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::copy(&mut std::io::repeat(0).take(16 * 1024 * 1024 + 1), &mut gzip).unwrap();
        let oversized_gzip = gzip.finish().unwrap();
        for (index, (cached, body, vector, valid)) in [
            (b"not a tile".to_vec(), png.clone(), false, true),
            (b"not a tile".to_vec(), Vec::new(), true, true),
            (b"not a tile".to_vec(), b"<html>upstream error</html>".to_vec(), false, false),
            (vec![0; MAX_TILE_BYTES + 1], png.clone(), false, true),
            (oversized_png.into_inner(), png, false, true),
            (oversized_gzip, Vec::new(), true, true),
            (b"not a tile".to_vec(), vec![0; MAX_TILE_BYTES + 1], false, false),
        ].into_iter().enumerate() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/tile-{index}", listener.local_addr().unwrap());
            let expected = body.clone();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                stream.set_write_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                let mut request = [0; 2048];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                // The byte limit may reject the header before reading the advertised body.
                let _ = stream.write_all(&body);
            });
            let path = std::env::temp_dir().join(format!("hookecho-corrupt-tile-{}-{index}", std::process::id()));
            std::fs::write(&path, cached).unwrap();
            let result = super::load_tile_decoded(&client, &url, Some(&path), |bytes| async move {
                if vector {
                    crate::vector_tiles::build_tile(&bytes, (2, 1, 1), crate::basemap_style::Palette::Dark, 2.0).map(|_| ())
                } else { crate::image_load::decode_tile(&bytes).map(|_| ()) }
            }).await;
            server.join().unwrap();
            assert_eq!(result.is_ok(), valid);
            if valid {
                assert_eq!(std::fs::read(&path).unwrap(), expected);
                std::fs::remove_file(path).unwrap();
            } else { assert!(!path.exists(), "a failed retry must not leave another poisoned entry"); }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn offline_pack_rejects_http_success_with_an_html_error() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/tile", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let body = b"<html>upstream error</html>";
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
                assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let path = std::env::temp_dir().join(format!("hookecho-pack-invalid-{}", std::process::id()));
        assert!(super::load_pack_tile(&reqwest::Client::new(), &url, &path).await.is_err());
        server.join().unwrap();
        assert!(!path.exists());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn tile_downloads_bound_headers_and_chunked_bodies_before_caching() {
        use std::io::{Read, Write};
        for chunked in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/tile", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                stream.set_write_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let _ = stream.read(&mut [0; 4096]);
                if chunked {
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n", MAX_TILE_BYTES + 1);
                    let _ = stream.write_all(&vec![0; MAX_TILE_BYTES + 1]);
                    let _ = stream.write_all(b"\r\n0\r\n\r\n");
                } else {
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", MAX_TILE_BYTES + 1).unwrap();
                }
            });
            let path = std::env::temp_dir().join(format!("hookecho-tile-limit-{}-{chunked}", std::process::id()));
            let error = load_tile_bytes_inner(&reqwest::Client::new(), &url, Some(&path), false, true).await.unwrap_err();
            assert!(error.to_string().contains("size limit"));
            assert!(!path.exists(), "oversized responses must not enter the disk cache");
            server.join().unwrap();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn configuration_changes_reject_late_tiles_and_reset_all_derived_state() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut manager = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let id = (4, 3, 5);
        let key = (manager.frame_key(BasemapStyle::CustomXyz), id);
        for change in 0..3 {
            let old = manager.generation;
            manager.failed.insert(key, wxdata::clock::Instant::now());
            manager.thumbs.insert(BasemapStyle::CustomXyz.key(), Thumb::Failed);
            manager.deferred_ready = Some((old, Err(key)));
            assert!(match change {
                0 => manager.set_custom_template("https://new.test/{z}/{x}/{y}"),
                1 => manager.set_keys("new-key", ""),
                _ => manager.set_retina(true),
            });
            assert!(manager.failed.is_empty() && manager.thumbs.is_empty() && manager.deferred_ready.is_none());
            manager.requested.insert(key);
            let tile = |pixel| FetchedTile { id, style: key.0, rgba: vec![pixel; 4], width: 1, height: 1 };
            manager.tx.send((old, Err(key))).unwrap();
            manager.tx.send((manager.generation, Ok(tile(2)))).unwrap();
            manager.tx.send((old, Ok(tile(1)))).unwrap();
            let ready = manager.drain_ready();
            assert_eq!(ready.len(), 1);
            assert_eq!(ready[0].rgba, vec![2; 4]);
            assert!(manager.requested.contains(&key));
            assert!(!manager.failed.contains_key(&key));
        }
        assert!(!manager.set_retina(true));
    }
    use super::*;

    #[test]
    fn globe_tile_culling_keeps_every_sample_that_can_face_the_viewer() {
        for (lon, lat) in [(0.0, 0.0), (179.0, 70.0), (-97.0, 35.0), (40.0, -75.0)] {
            let mut camera = Camera::at_lonlat(lon, lat, 1.0); camera.globe = true;
            for x in 0..16 { for y in 0..16 {
                let min = [x as f32 / 16.0, y as f32 / 16.0];
                let max = [(x + 1) as f32 / 16.0, (y + 1) as f32 / 16.0];
                if !globe_tile_may_be_visible(&camera, min, max) {
                    for sx in 0..=8 { for sy in 0..=8 {
                        let world = (min[0] as f64 + sx as f64 / 128.0, min[1] as f64 + sy as f64 / 128.0);
                        assert!(!camera.world_visible(world), "culled a visible sample");
                    } }
                }
            } }
        }
    }

    #[test]
    fn wide_playback_cover_fits_two_frames_per_pane_before_loading() {
        let cam = Camera::at_lonlat(-97.0, 32.0, 8.0);
        let viewport = (4000.0, 2500.0);
        let fine = tile_cover(&cam, viewport, 18, 1.0);
        let fine_level = fine[0].id.0;
        let fitted = fit_playback_cover(&cam, viewport, fine, 4);
        assert!(fitted[0].id.0 < fine_level);
        assert!(8 * fitted.len() <= RASTER_TILE_CACHE);
        assert!(8 * fitted.len() as u64 * 256 * 256 * 4 <= RASTER_TILE_BYTES);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn partially_staged_time_survives_other_visible_panes_until_it_can_be_presented() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let style = BasemapStyle::GoesEast;
        let old = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let new = old + chrono::Duration::minutes(10);
        let shown = TileManager::key_at(style, Some(old));
        let staged = TileManager::key_at(style, Some(new));
        let bytes = 256 * 256 * 4;
        // Model other panes already using the budget. Only requested tiles can lift the floor.
        let pinned = (RASTER_TILE_BYTES / bytes as u64) as u32;
        m.uploaded.resize(NonZeroUsize::new(pinned as usize + 4).unwrap());
        for x in 0..pinned {
            let key = (shown, (10, x, 0));
            m.uploaded.put(key, bytes);
            m.frame_protected.insert(key);
        }
        let next = (staged, (10, 1, 0));
        let unrelated = (staged, (10, 300, 0));
        m.uploaded.put(next, bytes);
        m.uploaded.put(unrelated, bytes);
        m.frame_prefetch.insert(next);
        let evicted = m.evict_excess();
        assert!(evicted.contains(&unrelated));
        assert!(m.uploaded.contains(&next));
        assert!(m.uploaded.contains(&(shown, (10, 0, 0))));
        m.evict_excess();
        assert!(m.uploaded.len() <= RASTER_TILE_CACHE);
        assert!(m.uploaded.iter().map(|(_, bytes)| *bytes as u64).sum::<u64>() <= RASTER_TILE_BYTES);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn frame_switches_keep_separate_resident_and_inflight_identities() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut manager = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let style = BasemapStyle::GoesEast;
        let first = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        manager.set_goes_time(Some(first));
        let key = manager.frame_key(style);
        let id = (4, 3, 5);
        manager.requested.insert((key, id));
        manager.uploaded.put((key, id), 16);
        manager.set_goes_time(Some(first + chrono::Duration::minutes(10)));
        assert_ne!(manager.frame_key(style), key);
        assert!(manager.requested.contains(&(key, id)));
        assert!(manager.uploaded.contains(&(key, id)));
        assert!(!manager.uploaded.contains(&(manager.frame_key(style), id)));
        manager.set_goes_time(Some(first));
        assert_eq!(manager.frame_key(style), key);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn canada_lookahead_uploads_and_backs_off_the_exact_time() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut tiles = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let style = BasemapStyle::EcccRadarRain;
        let first = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let next = first + chrono::Duration::minutes(6);
        let visible = [VisibleTile { id: (6, 12, 20), world_min: [0.0; 2], world_max: [1.0; 2] }];
        let id = visible[0].id;
        let next_key = {
            tiles.set_goes_time(Some(next));
            tiles.frame_key(style)
        };
        tiles.set_goes_time(Some(first));
        let first_key = tiles.frame_key(style);
        tiles.uploaded.put((first_key, id), 4);
        tiles.requested.insert((next_key, id));
        tiles.tx.send((tiles.generation, Err((next_key, id)))).unwrap();
        tiles.promote_visible(style, &visible);
        tiles.drain_ready_for_frame(&mut crate::map_work::UploadBudget::legacy_batch());
        tiles.evict_excess();
        tiles.prefetch_exact_frame(style, next, &visible);
        assert_eq!(tiles.frame_key(style), first_key);
        assert!(tiles.visible_ready(style, &visible));
        assert!(!tiles.requested.contains(&(next_key, id)), "a failed lookahead must back off");
        tiles.tx.send((tiles.generation, Ok(FetchedTile {
            id, style: next_key, rgba: vec![0; 4], width: 1, height: 1,
        }))).unwrap();
        assert_eq!(tiles.drain_ready_for_frame(&mut crate::map_work::UploadBudget::legacy_batch()).len(), 1);
        tiles.evict_excess();
        tiles.set_goes_time(Some(next));
        assert!(tiles.visible_ready(style, &visible));
        assert!(!tiles.visible_failed(style, &visible));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ndfd_new_issue_replaces_resident_tile_without_blanking_map() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut manager = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let now = chrono::Utc::now();
        manager.ndfd_refresh_hour = now.timestamp().div_euclid(3600);
        manager.set_goes_time(Some(now + chrono::Duration::hours(3)));
        let forecast = (manager.frame_key(BasemapStyle::NdfdWindSpeed), (4, 3, 5));
        let streets = (manager.frame_key(BasemapStyle::OsmStandard), (4, 3, 5));
        for key in [forecast, streets] {
            manager.requested.insert(key);
            manager.uploaded.put(key, 4);
        }
        manager.refresh_ndfd_at(now + chrono::Duration::hours(1));
        assert!(!manager.requested.contains(&forecast));
        assert!(manager.uploaded.contains(&forecast), "keep the old forecast visible during refresh");
        assert!(manager.requested.contains(&streets), "do not reload unrelated map sources");
        manager.tx.send((manager.generation, Ok(FetchedTile {
            id: forecast.1, style: forecast.0, rgba: vec![4, 3, 2, 1], width: 1, height: 1,
        }))).unwrap();
        let ready = manager.drain_ready();
        assert_eq!(ready.len(), 1, "a resident key must accept replacement pixels");
        assert_eq!(ready[0].rgba, vec![4, 3, 2, 1]);
        assert_eq!(ready[0].style, forecast.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn completed_tiles_are_uploaded_in_bounded_batches() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        for x in 0..5 {
            m.tx.send((m.generation, Ok(FetchedTile {
                id: (4, x, 5),
                style: 0,
                rgba: vec![0; 4],
                width: 1,
                height: 1,
            })))
            .unwrap();
        }
        assert_eq!(m.drain_ready().len(), 2);
        assert_eq!(m.drain_ready().len(), 2);
        assert_eq!(m.drain_ready().len(), 1);
        assert!(m.drain_ready().is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn raster_zoom_out_protects_actual_fallbacks_across_panes_and_replacements() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let count = RASTER_TILE_CACHE + 32;
        m.uploaded.resize(NonZeroUsize::new(count + 32).unwrap());
        let style = BasemapStyle::Satellite;
        let key = m.frame_key(style);
        let parents: Vec<_> = (0..count as u32 / 4).map(|x| VisibleTile {
            id: (10, x, 0), world_min: [x as f32 / 1024.0, 0.0],
            world_max: [(x + 1) as f32 / 1024.0, 1.0 / 1024.0],
        }).collect();
        let children: Vec<_> = parents.iter().flat_map(|tile| (0..2).flat_map(move |dx| (0..2)
            .map(move |dy| (key, (11, tile.id.1 * 2 + dx, dy))))).collect();
        for id in &children { m.uploaded.put(*id, 512 * 512 * 4); m.requested.insert(*id); }
        let peer_style = BasemapStyle::UsgsTopo;
        let peer = (m.frame_key(peer_style), (8, 0, 0));
        m.uploaded.put(peer, 512 * 512 * 4);
        let unrelated = (key, (10, 900, 900));
        m.uploaded.put(unrelated, 512 * 512 * 4);
        m.promote_visible(style, &parents);
        m.promote_visible(peer_style, &parents[..1]);
        let dropped = m.evict_excess();
        assert_eq!(dropped, vec![unrelated]);
        assert!(children.iter().all(|id| m.uploaded.contains(id)));
        assert!(m.uploaded.contains(&peer), "another pane's ancestor must survive");

        m.promote_visible(style, &parents);
        m.tx.send((m.generation, Ok(FetchedTile { id: parents[0].id, style: key,
            rgba: vec![0; 4], width: 1, height: 1 }))).unwrap();
        assert_eq!(m.drain_ready_for_frame(&mut crate::map_work::UploadBudget::frame(true)).len(), 1);
        m.evict_excess();
        assert!(children.iter().all(|id| m.uploaded.contains(id)), "already staged pane fallbacks survive replacement uploads");
        m.evict_excess();
        assert!(m.uploaded.len() <= RASTER_TILE_CACHE);
        assert!(m.uploaded.iter().map(|(_, bytes)| *bytes as u64).sum::<u64>() <= RASTER_TILE_BYTES);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn raster_completions_use_current_pane_union_and_exact_frame_keys_before_budget() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let visible = [VisibleTile { id: (6, 12, 20), world_min: [0.0; 2], world_max: [1.0; 2] }];
        let style = BasemapStyle::GoesEast;
        m.set_goes_time(chrono::DateTime::from_timestamp(1_700_000_000, 0));
        let first = m.frame_key(style);
        m.promote_visible(style, &visible);
        m.set_goes_time(chrono::DateTime::from_timestamp(1_700_000_600, 0));
        let second = m.frame_key(style);
        m.promote_visible(style, &visible);
        let stale = [(u64::from(style.key()), visible[0].id),
            (first, (6, 40, 20)), (m.frame_key(BasemapStyle::Satellite), visible[0].id),
            (first, (8, 48, 80))];
        let useful = [(first, (5, 6, 10)), (second, visible[0].id)];
        for (style, id) in stale.into_iter().chain(useful) {
            m.requested.insert((style, id));
            m.tx.send((m.generation, Ok(FetchedTile { id, style, rgba: vec![0; 4], width: 1, height: 1 }))).unwrap();
        }
        let ready = m.drain_ready_for_frame(&mut crate::map_work::UploadBudget::frame(true));
        assert_eq!(ready.iter().map(|tile| (tile.style, tile.id)).collect::<Vec<_>>(), useful);
        assert!(stale.iter().all(|id| !m.requested.contains(id)));
        assert!(useful.iter().all(|id| m.requested.contains(id)));
        // A late parent is no longer useful once this pane has exact imagery.
        let redundant = (second, (5, 6, 10));
        m.requested.insert(redundant);
        m.tx.send((m.generation, Ok(FetchedTile { id: redundant.1, style: redundant.0,
            rgba: vec![0; 4], width: 1, height: 1 }))).unwrap();
        assert!(m.drain_ready_for_frame(&mut crate::map_work::UploadBudget::frame(true)).is_empty());
        assert!(!m.requested.contains(&redundant));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn raster_deferred_completions_are_rechecked_after_view_change_or_disabling_raster() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let style = BasemapStyle::Satellite;
        let key = m.frame_key(style);
        let visible: Vec<_> = (0..2).map(|x| VisibleTile { id: (6, x, 0), world_min: [0.0; 2], world_max: [1.0; 2] }).collect();
        m.promote_visible(style, &visible);
        for tile in &visible {
            m.requested.insert((key, tile.id));
            m.tx.send((m.generation, Ok(FetchedTile { id: tile.id, style: key,
                rgba: vec![0; 4], width: 1024, height: 1024 }))).unwrap();
        }
        assert_eq!(m.drain_ready_for_frame(&mut crate::map_work::UploadBudget::frame(true)).len(), 1);
        assert!(m.deferred_ready.is_some());
        m.evict_excess();
        let mut budget = crate::map_work::UploadBudget::frame(true);
        assert!(m.drain_ready_for_frame(&mut budget).is_empty());
        assert!(m.deferred_ready.is_none());
        assert!(!m.requested.contains(&(key, visible[1].id)));
        assert!(budget.take(1));
        assert!(budget.take(1), "discarded raster work must leave both shared upload slots available");
    }

    /// 512-px providers made the 512-entry cache four times the memory the entry count assumed.
    /// Eviction has to weigh bytes, and has to leave the frame's own tiles alone.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn eviction_weighs_bytes() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let mut m = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        // 512-px tiles: 1 MB each, so well under 512 entries busts the byte budget.
        let per = 512u32 * 512 * 4;
        let n = (RASTER_TILE_BYTES / per as u64) as usize + 20;
        for i in 0..n {
            m.uploaded.push((0, (6, i as u32, 0)), per);
        }
        let dropped = m.evict_excess();
        assert!(!dropped.is_empty(), "byte budget must evict");
        let total: u64 = m.uploaded.iter().map(|(_, b)| *b as u64).sum();
        assert!(
            total <= RASTER_TILE_BYTES,
            "{total} over {RASTER_TILE_BYTES}"
        );
    }

    /// The shipped default. A fresh install with no settings file and no API key anywhere lands
    /// here, so it has to be keyless, reachable on the web build, and offered on a phone.
    #[test]
    fn the_default_basemap_ships_usable() {
        let d = BasemapStyle::default();
        assert_eq!(d, BasemapStyle::Obsidian);
        assert_eq!(d.slug(), "obsidian");
        // Keyless: `available` says yes with no Mapbox key, no MapTiler key, no custom template.
        assert!(d.available(false, false, false));
        // One vector source supplies the dark ground, streets and labels; no second raster layer.
        assert!(!d.is_raster());
        assert_eq!(
            d.vector_palette(),
            Some(crate::basemap_style::Palette::Obsidian)
        );
        // Reachable from the phone's quick chips, and named short enough to fit one.
        assert_eq!(BasemapStyle::COMMON[0], d);
        assert!(d.short_label().len() <= 14, "{}", d.short_label());
    }

    /// Panes render their own basemap, so the caches are keyed by style as well as tile id. Two
    /// styles must never collapse onto the same key — that is what put one pane's imagery under
    /// another pane's radar.
    #[test]
    fn style_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for s in BasemapStyle::ALL {
            assert!(seen.insert(s.key()), "duplicate style key for {s:?}");
        }
        assert_eq!(seen.len(), BasemapStyle::ALL.len());
    }

    #[test]
    fn palette_tiles_are_recognized_across_frames_without_recoloring_basemaps() {
        use BasemapStyle::{JmaRadar, KoreaRadar, OperaRadar, TaiwanRadar};
        for style in BasemapStyle::ALL {
            let local = matches!(style, JmaRadar | KoreaRadar | OperaRadar | TaiwanRadar);
            for time in [None, Some(chrono::Utc::now())] {
                assert_eq!(is_palette_tile(TileManager::key_at(style, time)), local, "{style:?}");
            }
        }
    }

    #[test]
    fn radar_basemaps_keep_saved_slugs_and_legacy_cache_keys() {
        use crate::basemap_style::Palette;
        assert_eq!(BasemapStyle::UsgsTopo.key(), 12);
        assert_eq!(BasemapStyle::OsmHot.key(), 14);
        assert_eq!(BasemapStyle::HighwaySpine.key(), 82);
        for (style, slug, palette, key) in [
            (BasemapStyle::Obsidian, "obsidian", Palette::Obsidian, 83),
            (BasemapStyle::Nocturne, "nocturne", Palette::Nocturne, 84),
            (BasemapStyle::Copper, "copper", Palette::Copper, 85),
            (BasemapStyle::Tidal, "tidal", Palette::Tidal, 86),
            (BasemapStyle::Frost, "frost", Palette::Frost, 87),
        ] {
            assert_eq!(BasemapStyle::lookup(slug), Some(style));
            assert_eq!(style.key(), key);
            assert_eq!(style.category(), Category::Vector);
            assert_eq!(style.vector_palette(), Some(palette));
            assert!(style.available(false, false, false));
            assert!(!style.is_raster() && style.thumb_url("", "", "").is_none());
        }
    }

    #[test]
    fn cache_caps_fall_back_to_the_platform_default_at_zero() {
        assert_eq!(tile_cache_bytes(), DISK_CACHE_BYTES);
        assert_eq!(volume_cache_bytes(), VOLUME_CACHE_BYTES);
        set_cache_caps(64, 128);
        assert_eq!(tile_cache_bytes(), 64 * 1024 * 1024);
        assert_eq!(volume_cache_bytes(), 128 * 1024 * 1024);
        set_cache_caps(0, 0);
        assert_eq!(tile_cache_bytes(), DISK_CACHE_BYTES);
    }

    #[test]
    fn north_america_tile_cover_includes_hawaii_and_the_aleutians_once() {
        let viewport = (4500.0, 560.0);
        let mut camera = Camera::at_lonlat(-110.0, 35.0, 1.0);
        camera.restrict_north_america(viewport);
        let tiles = tile_cover(&camera, viewport, 18, 0.0);
        let unique: std::collections::HashSet<_> = tiles.iter().map(|tile| tile.id).collect();
        assert_eq!(tiles.len(), unique.len());
        let z = tiles[0].id.0;
        let n = (1u32 << z) as f64;
        let at = |lon, lat| {
            let (x, y) = crate::render::mercator::lonlat_to_world(lon, lat);
            unique.contains(&(z, (x * n) as u32, (y * n) as u32))
        };
        assert!(at(-155.5, 19.5), "Hawaii");
        assert!(at(173.2, 52.8), "western Aleutians");
        assert!(!at(13.4, 52.5), "Europe");
        assert!(!at(-47.9, -15.8), "inland South America");
    }

    #[test]
    fn zoom_one_provider_works_with_both_tile_selectors() {
        let camera = Camera::at_lonlat(-97.3, 35.3, 8.0);
        let viewport = (800.0, 600.0);
        let fixed = tile_cover(&camera, viewport, 1, 1.0);
        let mut detail = DetailLevel::default();
        assert!(detail.cover(&camera, viewport, 18, 1.0)[0].id.0 > 1);
        let switched = detail.cover(&camera, viewport, 1, 1.0);
        assert!(!fixed.is_empty() && fixed.iter().all(|tile| tile.id.0 == 1));
        assert_eq!(fixed, switched);
    }

    #[test]
    fn pack_tile_count_covers_expected() {
        // The whole world at z0 is a single tile.
        assert_eq!(pack_tile_count(-179.9, -85.0, 179.9, 85.0, 0, 0), 1);
        // A sub-tile-sized box still needs at least one tile at each level.
        assert_eq!(pack_tile_count(-97.52, 35.30, -97.50, 35.32, 6, 6), 1);
        // Summing a range equals summing its levels.
        let a = pack_tile_count(-97.52, 35.30, -97.50, 35.32, 5, 5);
        let b = pack_tile_count(-97.52, 35.30, -97.50, 35.32, 6, 6);
        assert_eq!(pack_tile_count(-97.52, 35.30, -97.50, 35.32, 5, 6), a + b);
        // The estimate must reject extreme spans without overflowing before the budget check.
        assert_eq!(pack_tile_count(-1e200, -80.0, 1e200, 80.0, 16, 16), u64::MAX);
        // id list length matches the count.
        assert_eq!(
            pack_tile_ids(-99.0, 34.0, -96.0, 36.0, 7, 9).len() as u64,
            pack_tile_count(-99.0, 34.0, -96.0, 36.0, 7, 9)
        );
    }

    /// The janitor really does run: one thread, spawned once, sweeping every queued directory
    /// after its delay. Without this the sweeps could stop happening and nothing would say so —
    /// `sweep_cache_dir` is silent when a cache is under its cap.
    #[test]
    fn the_janitor_thread_sweeps_what_is_queued() {
        let root = std::env::temp_dir().join(format!("hookecho-janitor-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        let file = root.join("big.bin");
        std::fs::write(&file, vec![0u8; 4096]).expect("write");
        super::sweep_later(root.clone(), "janitor test", 1024);
        for _ in 0..100 {
            if !file.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!file.exists(), "the queued sweep never ran");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sweep_trims_oldest_first() {
        let root = std::env::temp_dir().join(format!("hookecho-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        // Three 1 KB files written in order, one nested, so the walk has to recurse. Filesystem
        // mtime resolution is finer than the write loop, so "a" really is the oldest.
        let files = [root.join("a"), root.join("sub/b"), root.join("c")];
        for p in &files {
            std::fs::write(p, vec![0u8; 1024]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Cap of 2 KB has to evict exactly one file, and it must be the oldest.
        sweep_cache_dir(&root, "test", 2048);
        assert!(!files[0].exists(), "oldest goes first");
        assert!(files[1].exists() && files[2].exists(), "the rest stay");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_goes_domain_ranges() {
        let xml = "<Domains><DimensionDomain><ows:Identifier>time</ows:Identifier>\
            <Domain>2026-07-18T22:00:00Z/2026-07-18T22:20:00Z/PT10M,2026-07-18T23:00:00Z/2026-07-18T23:00:00Z/PT10M</Domain>\
            </DimensionDomain></Domains>";
        let times = parse_goes_domain(xml, 100);
        // 22:00, 22:10, 22:20, 23:00 = 4 instants, sorted ascending.
        assert_eq!(times.len(), 4);
        assert_eq!(times.last().unwrap().format("%H:%M").to_string(), "23:00");
        assert_eq!(times[0].format("%H:%M").to_string(), "22:00");
    }

    /// IMERG's range opens on a bare date rather than an instant, and a parse that only accepts
    /// instants drops the whole range — leaving the layer with an empty frame bar instead of a
    /// visible error.
    #[test]
    fn a_domain_range_may_open_on_a_bare_date() {
        let xml = "<Domain>2026-08-29/2026-08-29T01:00:00Z/PT30M</Domain>";
        let times = parse_goes_domain(xml, 100);
        assert_eq!(times.len(), 3, "00:00, 00:30, 01:00");
        assert_eq!(
            times[0].format("%Y-%m-%dT%H:%M").to_string(),
            "2026-08-29T00:00"
        );
    }

    /// The non-GOES GIBS layers ride the GOES bridge unchanged, so what has to hold is that each
    /// resolves to a real layer id and credits the agency that flies the satellite.
    #[test]
    fn the_gibs_table_reaches_past_goes() {
        for (style, layer, level, credit) in [
            (
                BasemapStyle::HimawariIR,
                "Himawari_AHI_Band13_Clean_Infrared",
                6,
                "Himawari",
            ),
            (
                BasemapStyle::HimawariVisible,
                "Himawari_AHI_Band3_Red_Visible_1km",
                7,
                "Himawari",
            ),
            (
                BasemapStyle::ImergRate,
                "IMERG_Precipitation_Rate_30min",
                6,
                "IMERG",
            ),
        ] {
            assert_eq!(style.goes_layer(), Some((layer, level)), "{style:?}");
            assert!(style.timed(), "{style:?} has a time dimension");
            let url = style
                .url(4, 3, 6, false, "", "", "")
                .expect("a GIBS style resolves");
            assert!(url.contains(&format!("/{layer}/default/default/")), "{url}");
            assert!(
                url.contains(&format!("GoogleMapsCompatible_Level{level}/4/6/3")),
                "{url}"
            );
            assert!(
                style.attribution().contains(credit),
                "{style:?}: {}",
                style.attribution()
            );
        }
        // Precipitation sits with the radar composites, not with the imagery.
        assert_eq!(BasemapStyle::ImergRate.category(), Category::Weather);
        assert_eq!(BasemapStyle::HimawariIR.category(), Category::Satellite);
    }

    #[test]
    fn goes_domain_limit_keeps_most_recent() {
        let xml = "<Domain>2026-07-18T00:00:00Z/2026-07-18T01:00:00Z/PT10M</Domain>"; // 7 instants
        let times = parse_goes_domain(xml, 3);
        assert_eq!(times.len(), 3);
        assert_eq!(times.last().unwrap().format("%H:%M").to_string(), "01:00");
    }

    #[test]
    fn retired_imagery_topo_opens_a_working_common_map() {
        let style = BasemapStyle::from_slug("usgs-imagery-topo");
        assert_eq!(style, BasemapStyle::UsgsTopo);
        assert!(BasemapStyle::COMMON.contains(&style));
        assert!(style.thumb_url("", "", "").unwrap().contains("/USGSTopo/"));
        assert_eq!(BasemapStyle::OsmHot.key(), 14);
    }

    #[test]
    fn slug_roundtrips_for_all_styles() {
        for s in BasemapStyle::ALL {
            assert_eq!(BasemapStyle::from_slug(s.slug()), s, "slug roundtrip {s:?}");
        }
    }

    #[test]
    fn keyless_rasters_have_urls() {
        // The new keyless providers must produce a URL with no API key set.
        let keyless = [
            BasemapStyle::OsmStandard,
            BasemapStyle::OpenTopoMap,
            BasemapStyle::CartoPositron,
            BasemapStyle::CartoDarkMatter,
            BasemapStyle::CartoVoyager,
            BasemapStyle::EsriImagery,
            BasemapStyle::EsriStreets,
            BasemapStyle::EsriTopo,
            BasemapStyle::UsgsTopo,
            BasemapStyle::OsmHot,
            BasemapStyle::CyclOsm,
            BasemapStyle::EsriDarkGray,
            BasemapStyle::EsriLightGray,
            BasemapStyle::EsriNatGeo,
            BasemapStyle::EsriOcean,
            BasemapStyle::HybridSatellite,
        ];
        for s in keyless {
            assert!(s.is_raster(), "{s:?} should be raster");
            assert!(
                s.url(6, 15, 25, false, "", "", "").is_some(),
                "{s:?} should have a keyless URL"
            );
        }
        // ArcGIS services use {z}/{y}/{x}: y before x in the path.
        let esri = BasemapStyle::EsriImagery
            .url(6, 15, 25, false, "", "", "")
            .unwrap();
        assert!(esri.ends_with("/6/25/15"), "Esri y/x order: {esri}");
        // Standard slippy tiles use {z}/{x}/{y}.
        let osm = BasemapStyle::OsmStandard
            .url(6, 15, 25, false, "", "", "")
            .unwrap();
        assert!(osm.ends_with("/6/15/25.png"), "OSM x/y order: {osm}");
        // Mapbox nav styles stay key-gated.
        assert!(BasemapStyle::MapboxNavDay
            .url(6, 15, 25, false, "", "", "")
            .is_none());
        assert!(BasemapStyle::MapboxNavDay
            .url(6, 15, 25, false, "k", "", "")
            .is_some());
    }

    /// Retina asks for the `@2x` tile only where the provider serves one, and those tiles get
    /// their own cache directory so a 1x and a 2x tile never overwrite each other on disk.
    #[test]
    fn retina_only_changes_the_sources_that_serve_2x() {
        let carto = BasemapStyle::CartoDarkMatter;
        assert!(carto
            .url(6, 15, 25, true, "", "", "")
            .unwrap()
            .ends_with("@2x.png"));
        assert!(carto
            .url(6, 15, 25, false, "", "", "")
            .unwrap()
            .ends_with("/25.png"));
        assert_ne!(carto.provider(true, ""), carto.provider(false, ""));
        // No `@2x` upstream: the URL and the cache path are identical either way.
        let osm = BasemapStyle::OsmStandard;
        assert_eq!(
            osm.url(6, 15, 25, true, "", "", ""),
            osm.url(6, 15, 25, false, "", "", "")
        );
        assert_eq!(osm.provider(true, ""), osm.provider(false, ""));
    }

    /// The USGS satellite basemap serves nothing past zoom 16; asking for 17 got a 404 and left a
    /// hole in the map, which is what "blurry, then blank, when you zoom in" turned out to be.
    #[test]
    fn max_zoom_matches_what_the_providers_actually_serve() {
        assert_eq!(BasemapStyle::Satellite.max_raster_z(), 16);
        assert_eq!(BasemapStyle::OpenTopoMap.max_raster_z(), 17);
        assert_eq!(BasemapStyle::OsmStandard.max_raster_z(), 19);
        assert_eq!(BasemapStyle::CartoDarkMatter.max_raster_z(), 20);
        // GOES layers keep their own matrix level, whatever the table above says.
        assert_eq!(
            BasemapStyle::GoesEast.max_raster_z(),
            BasemapStyle::GoesEast.goes_layer().unwrap().1
        );
    }

    /// `Auto` is a marker, not something the tile layer should ever be asked to fetch.
    #[test]
    fn auto_resolves_to_a_real_style_and_nothing_else_moves() {
        assert_eq!(BasemapStyle::Auto.resolve(true), BasemapStyle::Dark);
        assert_eq!(BasemapStyle::Auto.resolve(false), BasemapStyle::Light);
        assert!(!BasemapStyle::Auto.is_raster());
        for s in BasemapStyle::ALL {
            if s != BasemapStyle::Auto {
                assert_eq!(s.resolve(true), s, "{s:?} should not follow the theme");
                assert_eq!(s.resolve(false), s, "{s:?} should not follow the theme");
            }
        }
    }

    /// These raster sources draw transparent weather/imagery tiles over a vector reference map.
    #[test]
    fn hybrid_sources_draw_raster_and_vector() {
        for s in BasemapStyle::ALL {
            let both = s.is_raster() && s.vector_palette().is_some();
            assert_eq!(
                both,
                matches!(s, BasemapStyle::HybridSatellite | BasemapStyle::Ridge | BasemapStyle::Orbit) || s.worldwide_radar()
                    || s.ndfd_layer().is_some(),
                "{s:?} raster+vector should be an intentional hybrid"
            );
        }
        assert_eq!(
            BasemapStyle::HybridSatellite.vector_palette(),
            Some(crate::basemap_style::Palette::HybridOverlay)
        );
    }

    /// The custom template comes out of the settings file, so it is a trust boundary: anything
    /// that is not an https slippy template must not be fetched at all.
    #[test]
    fn custom_template_is_validated_and_keyed_by_content() {
        assert!(valid_xyz_template("https://t.example/{z}/{x}/{y}.png"));
        assert!(!valid_xyz_template("http://t.example/{z}/{x}/{y}.png"));
        assert!(!valid_xyz_template("https://t.example/tiles.png"));
        assert!(!valid_xyz_template(""));
        assert!(!valid_xyz_template("file:///etc/{z}/{x}/{y}"));

        let good = "https://t.example/{z}/{x}/{y}.png";
        assert_eq!(
            BasemapStyle::CustomXyz.url(6, 15, 25, false, "", "", good),
            Some("https://t.example/6/15/25.png".to_string())
        );
        // An invalid template produces no URL rather than a request to something unexpected.
        assert!(BasemapStyle::CustomXyz
            .url(6, 15, 25, false, "", "", "http://t.example/{z}/{x}/{y}")
            .is_none());
        // Repointing the slot must not read the previous server's tiles out of the cache.
        assert_ne!(
            BasemapStyle::CustomXyz.provider(false, good),
            BasemapStyle::CustomXyz.provider(false, "https://other.example/{z}/{x}/{y}.png")
        );
        // And it is only selectable once a template exists.
        assert!(!BasemapStyle::CustomXyz.available(true, true, false));
    }

    /// Every vector look has to be selectable, or it is dead code that still costs a review.
    #[test]
    fn every_palette_has_a_basemap_entry() {
        for pal in crate::basemap_style::Palette::ALL {
            assert!(
                BasemapStyle::ALL
                    .iter()
                    .any(|s| s.vector_palette() == Some(pal)),
                "{pal:?} is not reachable from the basemap list"
            );
        }
    }

    #[test]
    fn blank_white_is_a_tile_free_style_with_a_stable_slug() {
        let style = BasemapStyle::BlankWhite;
        assert_eq!(BasemapStyle::from_slug("blank-white"), style);
        assert_eq!(style.category(), Category::Other);
        assert!(!style.is_raster());
        assert!(style.vector_palette().is_none());
        assert!(style.thumb_url("", "", "").is_none());
        assert_eq!(style.key(), 60);
    }

    #[test]
    fn blue_map_is_a_keyless_vector_style() {
        let style = BasemapStyle::BlueMap;
        assert_eq!(BasemapStyle::from_slug("blue-map"), style);
        assert_eq!(style.category(), Category::Vector);
        assert!(!style.is_raster());
        assert_eq!(style.vector_palette(), Some(crate::basemap_style::Palette::Blue));
        assert_eq!(style.key(), 61);
    }

    #[test]
    fn rainviewer_catalog_uses_only_advertised_safe_paths() {
        let body = br#"{"host":"https://tilecache.rainviewer.com","radar":{"past":[{"time":1792044000,"path":"/v2/radar/2675d40cc6ca"},{"time":1792044600,"path":"/v2/radar/next123"},{"time":1792045200,"path":"/v2/radar/../../private"}]}}"#;
        let frames = parse_rainviewer_index(body).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].0, 1792044000);
        assert_eq!(frames[1].1, "/v2/radar/next123");
        assert!(parse_rainviewer_index(br#"{"host":"https://evil.example","radar":{"past":[]}}"#).is_none());
        assert_eq!(BasemapStyle::RainViewerGlobal.category(), Category::Weather);
        assert_eq!(BasemapStyle::RainViewerGlobal.max_raster_z(), 7);
        assert!(BasemapStyle::RainViewerGlobal.timed());
        assert_eq!(BasemapStyle::RainViewerGlobal.key(), 62);
    }

    #[test]
    fn worldwide_sources_keep_region_identity_without_automatic_satellite_substitution() {
        for (lon, lat, source) in [
            (2.35, 48.86, BasemapStyle::OperaRadar),
            (-79.38, 43.65, BasemapStyle::EcccRadarRain),
            (139.69, 35.68, BasemapStyle::JmaRadar),
            (121.56, 25.03, BasemapStyle::TaiwanRadar),
            (151.21, -33.87, BasemapStyle::RainViewerGlobal),
            (179.9, -20.0, BasemapStyle::RainViewerGlobal),
        ] {
            assert_eq!(BasemapStyle::worldwide_for_location(lon, lat), source);
            assert!(source.worldwide_radar() && source.timed() && source.is_raster());
            assert!(source.vector_palette().is_some());
            assert!(source.weather_product_kind().is_some());
        }
        assert!(!BasemapStyle::ImergRate.worldwide_radar());
        assert!(BasemapStyle::ImergRate.weather_product_kind().unwrap().contains("Satellite"));
    }

    #[test]
    fn ndfd_uses_advertised_forecast_times_and_valid_time_urls() {
        let from = chrono::DateTime::parse_from_rfc3339("2026-10-15T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let to = from + chrono::Duration::days(2);
        let xml = r#"<Layer><Name>ndfd.conus.maxt</Name><Dimension name="vtit" default="1970-01-01T00:00">2026-10-15T00:00,2026-10-16T00:00,2026-10-17T00:00</Dimension></Layer>"#;
        assert_eq!(ndfd_advertised_frame_times(xml, "ndfd.conus.maxt", from, to, 2, from),
            vec![from, from + chrono::Duration::days(1)]);
        assert!(ndfd_advertised_frame_times(xml, "ndfd.conus.pop12", from, to, 8, from).is_empty());
        for style in [BasemapStyle::NdfdRainChance, BasemapStyle::NdfdMaxTemp, BasemapStyle::NdfdMinTemp,
            BasemapStyle::NdfdAlaskaRainChance, BasemapStyle::NdfdAlaskaMaxTemp, BasemapStyle::NdfdAlaskaMinTemp,
            BasemapStyle::NdfdHawaiiRainChance, BasemapStyle::NdfdHawaiiMaxTemp, BasemapStyle::NdfdHawaiiMinTemp,
            BasemapStyle::NdfdWindGust, BasemapStyle::NdfdAlaskaWindGust, BasemapStyle::NdfdHawaiiWindGust,
            BasemapStyle::NdfdWindSpeed, BasemapStyle::NdfdAlaskaWindSpeed, BasemapStyle::NdfdHawaiiWindSpeed] {
            assert!(style.timed());
            assert_eq!(style.category(), Category::Forecast);
            assert!(style.attribution().contains("NOAA/NWS"));
            let url = style.url(5, 7, 12, false, "", "", "").unwrap();
            assert!(url.contains(&format!("digital.weather.gov/ndfd.{}/wms", style.ndfd_region().unwrap())));
            assert!(url.contains(style.ndfd_layer().unwrap()));
            assert!(!url.contains("&TIME="));
        }
        for (style, region) in [(BasemapStyle::NdfdWindGust, "conus"),
            (BasemapStyle::NdfdAlaskaWindGust, "alaska"),
            (BasemapStyle::NdfdHawaiiWindGust, "hawaii")] {
            assert_eq!(style.ndfd_layer(), Some(match region {
                "conus" => "ndfd.conus.windgust",
                "alaska" => "ndfd.alaska.windgust",
                _ => "ndfd.hawaii.windgust",
            }));
            assert_eq!(style.ndfd_point(), Some(("windgust", "Wind gust", "mph")));
        }
        for (style, layer) in [(BasemapStyle::NdfdWindSpeed, "ndfd.conus.windspd"),
            (BasemapStyle::NdfdAlaskaWindSpeed, "ndfd.alaska.windspd"),
            (BasemapStyle::NdfdHawaiiWindSpeed, "ndfd.hawaii.windspd")] {
            assert_eq!(style.ndfd_layer(), Some(layer));
            assert_eq!(style.ndfd_point(), Some(("windspd", "Wind speed", "mph")));
        }
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_ndfd_catalog_has_current_and_future_forecasts() {
        let client = reqwest::Client::new();
        let now = chrono::Utc::now();
        for style in [BasemapStyle::NdfdRainChance, BasemapStyle::NdfdMaxTemp, BasemapStyle::NdfdMinTemp] {
            let times = fetch_frame_times(&client, style, now - chrono::Duration::hours(12),
                now + chrono::Duration::days(8), 48).await;
            assert!(times.iter().any(|time| *time > now), "{style:?}: {times:?}");
        }
    }

    #[test]
    fn dense_ndfd_catalog_keeps_the_next_valid_period() {
        let now = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let from = now - chrono::Duration::hours(12);
        let to = now + chrono::Duration::days(4);
        let advertised = (0..90).map(|hour| {
            (from + chrono::Duration::hours(hour)).format("%Y-%m-%dT%H:%M").to_string()
        }).collect::<Vec<_>>().join(",");
        let xml = format!(r#"<Layer><Name>ndfd.conus.windgust</Name><Dimension name="vtit">{advertised}</Dimension></Layer>"#);
        let frames = ndfd_advertised_frame_times(&xml, "ndfd.conus.windgust", from, to, 48, now);
        assert_eq!(frames.len(), 48);
        let next = crate::satellite_time::Selection::default().selected_forecast(&frames, now);
        assert!((now..now + chrono::Duration::hours(1)).contains(&next.unwrap()));
    }

    /// The picker draws one section per category. A style in no section is invisible, and a
    /// section with nothing in it is a stray heading.
    #[test]
    fn categories_partition_the_style_list() {
        let mut seen = 0;
        for cat in Category::ALL {
            let n = BasemapStyle::ALL
                .iter()
                .filter(|s| s.category() == cat)
                .count();
            assert!(n > 0, "{cat:?} has no styles");
            seen += n;
        }
        assert_eq!(seen, BasemapStyle::ALL.len());
        // The three that are not a map of anywhere belong together, away from the imagery.
        for s in [
            BasemapStyle::None,
            BasemapStyle::BlankWhite,
            BasemapStyle::Auto,
            BasemapStyle::CustomXyz,
        ] {
            assert_eq!(s.category(), Category::Other, "{s:?}");
        }
        // Every GIBS imagery product lands under Satellite whatever else the match says. IMERG is
        // the one exception, and deliberately so: it is a precipitation field, not a picture.
        for s in BasemapStyle::ALL {
            if s.goes_layer().is_some() && s != BasemapStyle::ImergRate {
                assert_eq!(s.category(), Category::Satellite, "{s:?}");
            }
        }
    }

    /// The GetMap bbox has to be the exact square the XYZ tile covers, or the composite lands
    /// offset from the ground under it — the failure mode nobody notices until a storm sits a
    /// county to the left of where it is.
    #[test]
    fn a_wms_tile_asks_for_the_square_it_covers() {
        const HALF: f64 = 20_037_508.342_789_244;
        let (x0, y0, x1, y1) = tile_bbox_3857(0, 0, 0);
        assert!((x0 + HALF).abs() < 1e-6 && (y1 - HALF).abs() < 1e-6);
        assert!((x1 - HALF).abs() < 1e-6 && (y0 + HALF).abs() < 1e-6);
        // Tile (1, 1, 0) is the north-east quadrant: east of the meridian, north of the equator.
        let (x0, y0, x1, y1) = tile_bbox_3857(1, 1, 0);
        assert!(x0.abs() < 1e-6 && y0.abs() < 1e-6);
        assert!((x1 - HALF).abs() < 1e-6 && (y1 - HALF).abs() < 1e-6);
        // Neighbours share an edge, so tiles neither overlap nor leave a seam. Within a
        // nanometre: the URL rounds to millimetres and the pixel is a kilometre wide.
        assert!((tile_bbox_3857(5, 16, 10).2 - tile_bbox_3857(5, 17, 10).0).abs() < 1e-6);
        assert!((tile_bbox_3857(5, 16, 10).1 - tile_bbox_3857(5, 16, 11).3).abs() < 1e-6);
    }

    /// The DWD composites are one URL flavour, not a subsystem: the style resolves to a GetMap on
    /// the allowlisted host, with no TIME until a frame is picked.
    #[test]
    fn the_dwd_composite_resolves_to_a_getmap() {
        let url = BasemapStyle::DwdRadarRV
            .url(6, 33, 21, false, "", "", "")
            .expect("a WMS style must resolve to a URL");
        assert!(
            url.starts_with("https://maps.dwd.de/geoserver/dwd/wms?"),
            "{url}"
        );
        for want in [
            "SERVICE=WMS",
            "VERSION=1.3.0",
            "REQUEST=GetMap",
            "CRS=EPSG:3857",
            "LAYERS=Radar_rv_product_1x1km_ger",
            "FORMAT=image/png",
            "TRANSPARENT=TRUE",
        ] {
            assert!(url.contains(want), "{want} missing from {url}");
        }
        // The layer's own default frame until the fetch loop appends one.
        assert!(!url.contains("TIME="), "{url}");
        assert!(BasemapStyle::DwdRadarRV.timed());
        assert_eq!(BasemapStyle::DwdRadarRV.category(), Category::Weather);
        // A time-tagged style has no fixed pyramid to pre-download into a chase pack.
        assert!(BasemapStyle::DwdRadarWN.timed());

        // The Canadian composites ride the same bridge, on their own endpoint and cadence.
        let url = BasemapStyle::EcccRadarSnow
            .url(6, 18, 22, false, "", "", "")
            .expect("a WMS style must resolve to a URL");
        assert!(
            url.starts_with("https://geo.weather.gc.ca/geomet?"),
            "{url}"
        );
        assert!(url.contains("LAYERS=RADAR_1KM_RSNO"), "{url}");
        assert!(!url.contains("TIME="), "{url}");
        assert_eq!(BasemapStyle::EcccRadarRain.category(), Category::Weather);
        assert_eq!(
            BasemapStyle::EcccRadarRain.wms_layer().map(|w| (w.2, w.3)),
            Some((6, 6)),
            "GeoMet publishes on 6 minutes, not DWD's 5"
        );
    }


}

#[cfg(test)]
mod goes_window_tests {
    use super::goes_window;

    #[test]
    fn live_asks_for_the_last_eight_hours_and_an_archive_brackets_its_hour() {
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let (hour, from, to) = goes_window(now, Some(now - chrono::Duration::minutes(6)));
        assert_eq!(hour, None, "a lagging live pane is still live");
        assert_eq!(to, now);
        assert_eq!(now - from, chrono::Duration::hours(8));

        let old = now - chrono::Duration::days(3);
        let (hour, from, to) = goes_window(now, Some(old));
        let h = hour.expect("three days back is an archive");
        assert_eq!(h, old.timestamp().div_euclid(3600));
        assert!(
            from <= old && old <= to,
            "the frame we are replaying is covered"
        );
        assert_eq!(to - from, chrono::Duration::hours(3));
        // Scrubbing a few minutes inside the same hour must not change the refetch key.
        let (again, ..) = goes_window(now, Some(old + chrono::Duration::minutes(5)));
        assert_eq!(again, hour);
    }
}

#[cfg(test)]
mod detail_transition_tests {
    use super::*;
    #[test]
    fn ridge_uses_parent_relief_without_changing_roads_or_other_imagery() {
        let mut detail = DetailLevel::default();
        let mut cam = Camera::at_lonlat(-96.85, 32.85, 9.);
        let viewport = (1468., 950.);
        for (style, level) in [(BasemapStyle::Ridge, 8), (BasemapStyle::Orbit, 9)] {
            let cover = detail.raster_cover(style, &cam, viewport, 16, 0.);
            assert!(!cover.is_empty() && cover.iter().all(|tile| tile.id.0 == level));
        }
        assert_eq!(detail.cover(&cam, viewport, 16, 0.)[0].id.0, 9);
        cam.zoom = 10.;
        assert_eq!(detail.raster_cover(BasemapStyle::Ridge, &cam, viewport, 16, 0.)[0].id.0, 10);
    }

    #[test]
    fn small_boundary_reversals_do_not_thrash_and_large_moves_still_switch() {
        let mut level = DetailLevel::default();
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 6.4);
        let z = |d: &mut DetailLevel, c: &Camera| d.cover(c, (800.0,600.0),18,0.0)[0].id.0;
        assert_eq!(z(&mut level,&cam),6);
        for zoom in [6.51,6.49,6.6,6.42] { cam.zoom=zoom;assert_eq!(z(&mut level,&cam),6); }
        cam.zoom=6.7;assert_eq!(z(&mut level,&cam),7);
        cam.zoom=6.4;assert_eq!(z(&mut level,&cam),7);
        cam.zoom=6.3;assert_eq!(z(&mut level,&cam),6);
        cam.zoom=12.0;assert_eq!(z(&mut level,&cam),12);
        cam.zoom=20.0;assert_eq!(z(&mut level,&cam),18);
    }
}

#[cfg(test)]
mod eccc_availability_tests {
    use super::*;

    fn instant(s: &str) -> chrono::DateTime<chrono::Utc> {
        s.parse().unwrap()
    }
    fn capabilities(domain: &str) -> String {
        format!("<WMS_Capabilities><Layer><Name>RADAR_1KM_RRAI</Name><Dimension name=\"time\" units=\"ISO8601\">{domain}</Dimension></Layer></WMS_Capabilities>")
    }

    /// A captured public GetCapabilities response can exercise the exact production parser
    /// without making default tests network-dependent or committing a changing live document.
    #[test]
    #[ignore = "set HOOKECHO_ECCC_CAPABILITIES_FIXTURE to a captured public response"]
    fn eccc_captured_proxy_response_parses() {
        let path = std::env::var("HOOKECHO_ECCC_CAPABILITIES_FIXTURE").expect("fixture path");
        let xml = std::fs::read_to_string(path).expect("read captured XML");
        let frames = wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RRAI",
            chrono::DateTime::<chrono::Utc>::MIN_UTC,
            chrono::DateTime::<chrono::Utc>::MAX_UTC,
            48,
        );
        assert!(!frames.is_empty(), "requested live layer must expose frame times");
        assert!(frames.windows(2).all(|pair| pair[1] - pair[0] == chrono::Duration::minutes(6)));
        println!("Parsed {} advertised frames: {} through {}", frames.len(), frames[0], frames[frames.len() - 1]);
    }

    #[test]
    fn eccc_advertised_window_rejects_expired_archive_and_future_frames() {
        let xml = capabilities("2026-10-14T13:00:00Z/2026-10-14T16:00:00Z/PT6M");
        let frames = wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RRAI",
            instant("2026-10-14T08:00:00Z"),
            instant("2026-10-14T18:00:00Z"),
            48,
        );
        assert_eq!(frames.len(), 31);
        assert_eq!(frames[0], instant("2026-10-14T13:00:00Z"));
        assert_eq!(frames[30], instant("2026-10-14T16:00:00Z"));
        assert!(wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RRAI",
            instant("2026-10-13T08:00:00Z"),
            instant("2026-10-13T18:00:00Z"),
            48
        )
        .is_empty());
        assert!(wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RRAI",
            instant("2026-10-14T16:01:00Z"),
            instant("2026-10-14T18:00:00Z"),
            48
        )
        .is_empty());
    }

    #[test]
    fn eccc_intersects_before_limiting_and_honors_six_minute_boundaries() {
        let xml = capabilities("2026-10-14T13:00:00Z/2026-10-14T16:00:00Z/PT6M");
        let frames = wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RRAI",
            instant("2026-10-14T13:01:00Z"),
            instant("2026-10-14T13:29:00Z"),
            2,
        );
        assert_eq!(
            frames,
            vec![
                instant("2026-10-14T13:18:00Z"),
                instant("2026-10-14T13:24:00Z")
            ]
        );
        assert!(wms_advertised_frame_times(
            &xml,
            "RADAR_1KM_RSNO",
            instant("2026-10-14T13:00:00Z"),
            instant("2026-10-14T16:00:00Z"),
            48
        )
        .is_empty());
    }

    #[test]
    fn eccc_malformed_or_empty_availability_never_falls_back_to_guessed_times() {
        let from = instant("2026-10-14T13:00:00Z");
        let to = instant("2026-10-14T16:00:00Z");
        for xml in [
            String::new(),
            capabilities("bad"),
            capabilities("2026-10-14T13:00:00Z/2026-10-14T16:00:00Z/PT0M"),
            capabilities("2026-10-14T13:00:00Z/2026-10-14T16:00:00Z/PT9223372036854775807H"),
        ] {
            assert!(wms_advertised_frame_times(&xml, "RADAR_1KM_RRAI", from, to, 48).is_empty());
        }
        assert!(wms_advertised_frame_times(
            &capabilities("2026-10-14T14:00:00Z"),
            "RADAR_1KM_RRAI",
            from,
            to,
            0
        )
        .is_empty());
    }

    #[test]
    fn dwd_availability_uses_only_the_requested_layer_and_expired_scans_are_absent() {
        let xml = concat!(
            "<WMS_Capabilities><Layer><Name>Radar_rv_product_1x1km_ger</Name>",
            "<Dimension name=\"time\" default=\"current\" units=\"ISO8601\">",
            "2026-10-11T00:00:00.000Z/2026-10-15T02:00:00.000Z/PT5M",
            "</Dimension></Layer><Layer><Name>Radar_wn-analysis_1x1km_ger</Name>",
            "<Dimension name=\"time\" default=\"2026-10-15T00:00:00Z\" units=\"ISO8601\">",
            "2026-10-11T00:00:00.000Z/2026-10-15T00:00:00.000Z/PT5M",
            "</Dimension></Layer></WMS_Capabilities>"
        );
        let from = instant("2026-10-14T23:30:00Z");
        let to = instant("2026-10-15T00:30:00Z");
        let analysis = wms_advertised_frame_times(xml, "Radar_wn-analysis_1x1km_ger", from, to, 48);
        assert_eq!(analysis.len(), 7);
        assert_eq!(analysis.last().copied(), Some(instant("2026-10-15T00:00:00Z")));
        let nowcast = wms_advertised_frame_times(xml, "Radar_rv_product_1x1km_ger", from, to, 48);
        assert_eq!(nowcast.last().copied(), Some(to));
        assert!(wms_advertised_frame_times(
            xml,
            "Radar_wn-analysis_1x1km_ger",
            instant("2026-10-10T00:00:00Z"),
            instant("2026-10-10T23:59:00Z"),
            48
        ).is_empty());
    }

    #[test]
    #[ignore = "set HOOKECHO_DWD_CAPABILITIES_FIXTURE to a captured public response"]
    fn dwd_captured_capabilities_parse() {
        let path = std::env::var("HOOKECHO_DWD_CAPABILITIES_FIXTURE").expect("fixture path");
        let xml = std::fs::read_to_string(path).expect("read captured XML");
        for layer in ["Radar_rv_product_1x1km_ger", "Radar_wn-analysis_1x1km_ger"] {
            let frames = wms_advertised_frame_times(
                &xml,
                layer,
                // The advertised window moves with each capture.
                chrono::DateTime::<chrono::Utc>::MIN_UTC,
                chrono::DateTime::<chrono::Utc>::MAX_UTC,
                48,
            );
            assert!(frames.len() >= 2, "{layer} needs two frames to check cadence");
            assert!(frames.windows(2).all(|pair| pair[1] - pair[0] == chrono::Duration::minutes(5)));
        }
    }

    #[tokio::test]
    #[ignore = "live DWD service check; run explicitly"]
    async fn dwd_live_frame_discovery() {
        let now = chrono::Utc::now();
        let frames = fetch_frame_times(
            &reqwest::Client::new(),
            BasemapStyle::DwdRadarWN,
            now - chrono::Duration::hours(2),
            now,
            24,
        ).await;
        assert!(!frames.is_empty(), "DWD WN advertised no recent frames");
        assert!(frames.windows(2).all(|pair| pair[1] - pair[0] == chrono::Duration::minutes(5)));
        assert!(frames.last().is_some_and(|last| *last <= now));
    }
    #[test]
    fn pitched_tile_cover_is_bounded_and_covers_inverse_viewport_samples() {
        let vp=(1200.0,800.0);
        for pitch in [0.0,60.0] { for bearing in [0.0,45.0,90.0,225.0] {
            let mut cam=Camera::at_lonlat(179.9,35.0,8.0);
            cam.set_orientation(pitch,bearing);
            let cover=tile_cover_at_level(&cam,vp,8);
            assert!(cover.len()<=512);
            for iy in 0..10 { for ix in 0..10 {
                let world=cam.screen_to_world((vp.0*(ix as f32+0.5)/10.0,vp.1*(iy as f32+0.5)/10.0),vp);
                assert!(cover.iter().any(|t| world.0>=t.world_min[0] as f64 && world.0<=t.world_max[0] as f64 && world.1>=t.world_min[1] as f64 && world.1<=t.world_max[1] as f64), "missing tile at {world:?}");
            } }
        } }
    }

}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod regional_feed_contracts {
    use super::*;

    async fn check(style: BasemapStyle, tile: (u8, u32, u32)) {
        wxdata::task::timeout(std::time::Duration::from_secs(120), async {
            let client = reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(10))
                .timeout(std::time::Duration::from_secs(30))
                .build().unwrap();
            let now = chrono::Utc::now();
            let frames = fetch_frame_times(&client, style, now - chrono::Duration::hours(2), now, 4).await;
            assert!(frames.windows(2).all(|pair| pair[0] < pair[1]), "{} unordered catalog", style.slug());
            let time = frames.last().copied().unwrap_or_else(|| panic!("{} has no recent observed frame", style.slug()));
            assert!(time <= now && now - time <= chrono::Duration::minutes(90), "{} stale/future frame: {time}", style.slug());
            let (z, x, y) = tile;
            let url = if style == BasemapStyle::EcccRadarRain {
                format!("{}&TIME={}", style.url(z, x, y, false, "", "", "").unwrap(), time.format("%Y-%m-%dT%H:%M:%SZ"))
            } else {
                crate::world_tiles::tile_url(style, Some(time), z, x, y).expect("advertised frame URL")
            };
            // Production paths check OPERA file time, parse CWA's physical grid, and decode
            // JMA/GeoMet PNG samples. Dry weather may legitimately produce a transparent tile.
            let image = load_raster_tile(&client, style, &url, None).await.unwrap_or_else(|error| {
                panic!("{} frame {time} sample decode failed: {error}", style.slug())
            });
            assert_eq!(image.dimensions(), (256, 256), "{} sample dimensions", style.slug());
            println!("{} observed={time} sample={z}/{x}/{y} rgba_bytes={}", style.slug(), image.len());
        }).await.unwrap_or_else(|error| panic!("{} exceeded live-check deadline: {error}", style.slug()));
    }

    #[tokio::test]
    #[ignore = "scheduled live regional provider contract"]
    async fn live_regional_contract_opera() { check(BasemapStyle::OperaRadar, (4, 8, 5)).await; }

    #[tokio::test]
    #[ignore = "scheduled live regional provider contract"]
    async fn live_regional_contract_jma() { check(BasemapStyle::JmaRadar, (5, 28, 12)).await; }

    #[tokio::test]
    #[ignore = "scheduled live regional provider contract"]
    async fn live_regional_contract_cwa() { check(BasemapStyle::TaiwanRadar, (5, 26, 13)).await; }

    #[tokio::test]
    #[ignore = "scheduled live regional provider contract"]
    async fn live_regional_contract_canada() { check(BasemapStyle::EcccRadarRain, (4, 4, 5)).await; }
}
