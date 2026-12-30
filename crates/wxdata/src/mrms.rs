//! MRMS (Multi-Radar Multi-Sensor) national reflectivity mosaic from the NOAA AWS PDS bucket.
//!
//! Fetches the latest `MergedReflectivityQCComposite` GRIB2 (gzipped), decodes it with
//! `gribberish`, and returns a plate-carrée dBZ grid + its lat/lon bounds. The renderer warps
//! the regular lat/lon grid onto web-mercator in a shader.

use chrono::{DateTime, Utc};
use gribberish::data_message::DataMessage;
use gribberish::message::read_message;

use crate::field::{
    DataClass, DataStamp, FieldDescriptor, FieldFamily, FieldFrame, FieldId, MissingData,
    QualitySummary, SamplingPolicy, ValueKind,
};

const BUCKET: &str = "https://noaa-mrms-pds.s3.amazonaws.com";
const MAX_COMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const MAX_GRIB_BYTES: usize = 512 * 1024 * 1024;
// Includes the 14000 × 7000 high-resolution MRMS products.
const MAX_GRID_CELLS: usize = 100_000_000;

/// National composite reflectivity mosaic (dBZ).
pub const REFLECTIVITY: &str = "CONUS/MergedReflectivityQCComposite_00.50";

pub static REFLECTIVITY_DESCRIPTOR: FieldDescriptor = FieldDescriptor {
    id: FieldId("mrms.composite-reflectivity"),
    source: "NOAA MRMS",
    family: FieldFamily::Mrms,
    display_name: "MRMS composite reflectivity",
    short_name: "MRMS Reflectivity",
    search_aliases: &["mosaic", "dbz", "reflectivity"],
    units: "dBZ",
    value_kind: ValueKind::Scalar,
    palette_key: "reflectivity",
    sampling: SamplingPolicy::Bilinear,
    missing: MissingData::Nan,
    time_policy: None,
    supports_contours: true,
    supports_difference: true,
};

macro_rules! descriptor {
    ($name:ident, $id:literal, $display:literal, $short:literal, $units:literal, $kind:ident, $palette:literal, $sampling:ident, $difference:literal, [$($alias:literal),* $(,)?]) => {
        pub static $name: FieldDescriptor = FieldDescriptor {
            id: FieldId($id),
            source: "NOAA MRMS",
            family: FieldFamily::Mrms,
            display_name: $display,
            short_name: $short,
            search_aliases: &[$($alias),*],
            units: $units,
            value_kind: ValueKind::$kind,
            palette_key: $palette,
            sampling: SamplingPolicy::$sampling,
            missing: MissingData::Nan,
            time_policy: None,
            supports_contours: matches!(ValueKind::$kind, ValueKind::Scalar),
            supports_difference: $difference,
        };
    };
}

descriptor!(LOW_LEVEL_REFLECTIVITY_DESCRIPTOR, "mrms.low-level-composite-reflectivity", "Low-level composite reflectivity", "Low-level Reflectivity", "dBZ", Scalar, "reflectivity", Bilinear, true, ["mosaic", "dbz", "low level"]);
descriptor!(LIGHTNING_DESCRIPTOR, "mrms.nldn-cg-density", "Cloud-to-ground lightning density", "CG Lightning", "strikes/km²/min", Scalar, "lightning", Bilinear, false, ["nldn", "lightning"]);
descriptor!(MESH_DESCRIPTOR, "mrms.mesh", "Maximum estimated hail size", "MESH", "mm", Scalar, "mesh", Bilinear, true, ["hail", "mesh"]);
descriptor!(HAIL_SWATH_DESCRIPTOR, "mrms.mesh-max", "Maximum hail-size swath", "Hail Swath", "mm", Accumulation, "hail-swath", Nearest, false, ["hail track", "mesh max"]);
descriptor!(AZSHEAR_DESCRIPTOR, "mrms.azshear-0-2km", "0–2 km azimuthal shear", "AzShear", "s⁻¹", Scalar, "azshear", Bilinear, true, ["rotation", "shear"]);
descriptor!(AZSHEAR_MID_DESCRIPTOR, "mrms.azshear-3-6km", "3–6 km azimuthal shear", "Mid-level AzShear", "s⁻¹", Scalar, "azshear", Bilinear, true, ["rotation", "shear", "mid level"]);
descriptor!(POSH_DESCRIPTOR, "mrms.posh", "Probability of severe hail", "POSH", "%", Probability, "posh", Bilinear, false, ["hail", "probability"]);
descriptor!(ECHO_TOP_18_DESCRIPTOR, "mrms.echo-top-18", "18 dBZ echo-top height", "MRMS Echo Tops", "km AGL", Scalar, "echo-tops", Bilinear, true, ["storm top", "cloud top", "height"]);
descriptor!(VIL_DESCRIPTOR, "mrms.vil", "Vertically integrated liquid", "MRMS VIL", "kg/m²", Scalar, "vil", Bilinear, true, ["water aloft", "hail"]);
descriptor!(ECHO_TOP_30_DESCRIPTOR, "mrms.echo-top-30", "30 dBZ echo-top height", "MRMS 30 dBZ Top", "km AGL", Scalar, "echo-tops", Bilinear, true, ["storm top", "height"]);
descriptor!(ECHO_TOP_50_DESCRIPTOR, "mrms.echo-top-50", "50 dBZ echo-top height", "MRMS 50 dBZ Top", "km AGL", Scalar, "echo-tops", Bilinear, true, ["storm top", "hail", "height"]);
descriptor!(ECHO_TOP_60_DESCRIPTOR, "mrms.echo-top-60", "60 dBZ echo-top height", "MRMS 60 dBZ Top", "km AGL", Scalar, "echo-tops", Bilinear, true, ["storm top", "hail", "height"]);
descriptor!(VIL_DENSITY_DESCRIPTOR, "mrms.vil-density", "VIL density", "MRMS VIL Density", "g/m³", Scalar, "vil-density", Bilinear, true, ["water aloft", "hail"]);
descriptor!(RADAR_QPE_01H_DESCRIPTOR, "mrms.radar-qpe-1h", "Radar-only 1-hour precipitation", "Radar QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_03H_DESCRIPTOR, "mrms.radar-qpe-3h", "Radar-only 3-hour precipitation", "Radar QPE 3h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_06H_DESCRIPTOR, "mrms.radar-qpe-6h", "Radar-only 6-hour precipitation", "Radar QPE 6h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_12H_DESCRIPTOR, "mrms.radar-qpe-12h", "Radar-only 12-hour precipitation", "Radar QPE 12h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_24H_DESCRIPTOR, "mrms.radar-qpe-24h", "Radar-only 24-hour precipitation", "Radar QPE 24h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_48H_DESCRIPTOR, "mrms.radar-qpe-48h", "Radar-only 48-hour precipitation", "Radar QPE 48h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(RADAR_QPE_72H_DESCRIPTOR, "mrms.radar-qpe-72h", "Radar-only 72-hour precipitation", "Radar QPE 72h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(LAYER_REFLECTIVITY_LOW_DESCRIPTOR, "mrms.layer-reflectivity-low", "Low-layer composite reflectivity", "Low-layer Reflectivity", "dBZ", Scalar, "reflectivity", Bilinear, true, ["mosaic", "dbz", "0-24 kft"]);
descriptor!(LAYER_REFLECTIVITY_HIGH_DESCRIPTOR, "mrms.layer-reflectivity-high", "High-layer composite reflectivity", "High-layer Reflectivity", "dBZ", Scalar, "reflectivity", Bilinear, true, ["mosaic", "dbz", "24-60 kft"]);
descriptor!(LAYER_REFLECTIVITY_SUPER_DESCRIPTOR, "mrms.layer-reflectivity-super", "Super-high composite reflectivity", "Super-high Reflectivity", "dBZ", Scalar, "reflectivity", Bilinear, true, ["mosaic", "dbz", "33-60 kft"]);
descriptor!(REFLECTIVITY_0C_DESCRIPTOR, "mrms.reflectivity-0c", "Reflectivity at the 0 °C level", "Reflectivity at 0 °C", "dBZ", Scalar, "reflectivity", Bilinear, true, ["freezing level", "hail", "isothermal"]);
descriptor!(REFLECTIVITY_MINUS10C_DESCRIPTOR, "mrms.reflectivity-minus-10c", "Reflectivity at the -10 °C level", "Reflectivity at -10 °C", "dBZ", Scalar, "reflectivity", Bilinear, true, ["hail growth", "isothermal"]);
descriptor!(REFLECTIVITY_MINUS20C_DESCRIPTOR, "mrms.reflectivity-minus-20c", "Reflectivity at the -20 °C level", "Reflectivity at -20 °C", "dBZ", Scalar, "reflectivity", Bilinear, true, ["hail growth", "isothermal"]);
descriptor!(FLASH_ARI01H_DESCRIPTOR, "mrms.flash-ari-1h", "1-hour flash-flood recurrence interval", "FLASH ARI 1h", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_ARI03H_DESCRIPTOR, "mrms.flash-ari-3h", "3-hour flash-flood recurrence interval", "FLASH ARI 3h", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_ARI06H_DESCRIPTOR, "mrms.flash-ari-6h", "6-hour flash-flood recurrence interval", "FLASH ARI 6h", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_ARI12H_DESCRIPTOR, "mrms.flash-ari-12h", "12-hour flash-flood recurrence interval", "FLASH ARI 12h", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_ARI24H_DESCRIPTOR, "mrms.flash-ari-24h", "24-hour flash-flood recurrence interval", "FLASH ARI 24h", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_ARIMAX_DESCRIPTOR, "mrms.flash-ari-max", "Maximum flash-flood recurrence interval", "FLASH ARI Max", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari", "recurrence"]);
descriptor!(FLASH_FFG01H_DESCRIPTOR, "mrms.flash-ffg-1h", "1-hour QPE-to-FFG ratio", "FLASH FFG Ratio 1h", "ratio", Scalar, "ffg-ratio", Bilinear, false, ["flood", "guidance", "exceedance"]);
descriptor!(FLASH_FFG03H_DESCRIPTOR, "mrms.flash-ffg-3h", "3-hour QPE-to-FFG ratio", "FLASH FFG Ratio 3h", "ratio", Scalar, "ffg-ratio", Bilinear, false, ["flood", "guidance", "exceedance"]);
descriptor!(FLASH_FFG06H_DESCRIPTOR, "mrms.flash-ffg-6h", "6-hour QPE-to-FFG ratio", "FLASH FFG Ratio 6h", "ratio", Scalar, "ffg-ratio", Bilinear, false, ["flood", "guidance", "exceedance"]);
descriptor!(FLASH_FFGMAX_DESCRIPTOR, "mrms.flash-ffg-max", "Maximum QPE-to-FFG ratio", "FLASH FFG Ratio Max", "ratio", Scalar, "ffg-ratio", Bilinear, false, ["flood", "guidance", "exceedance"]);
descriptor!(FLASH_CREST_UNIT_FLOW_DESCRIPTOR, "mrms.flash-crest-unit-flow", "CREST maximum unit streamflow", "FLASH CREST Unit Flow", "m³/s/km²", Scalar, "unit-streamflow", Bilinear, false, ["flood", "crest", "streamflow"]);
descriptor!(FLASH_CREST_SOIL_SAT_DESCRIPTOR, "mrms.flash-crest-soil-saturation", "CREST maximum soil saturation", "FLASH CREST Soil Saturation", "%", Scalar, "soil-saturation", Bilinear, false, ["flood", "crest", "soil moisture"]);
descriptor!(COMPOSITE_HEIGHT_DESCRIPTOR, "mrms.composite-reflectivity-height", "Composite reflectivity height", "Composite Height", "m MSL", Scalar, "height-msl", Bilinear, true, ["reflectivity height", "storm height", "altitude"]);
descriptor!(LOW_LEVEL_HEIGHT_DESCRIPTOR, "mrms.low-level-reflectivity-height", "Low-level composite reflectivity height", "Low-level Height", "m MSL", Scalar, "height-msl", Bilinear, true, ["reflectivity height", "low level", "altitude"]);
descriptor!(SEAMLESS_HSR_HEIGHT_DESCRIPTOR, "mrms.seamless-hsr-height", "Seamless hybrid-scan reflectivity height", "Hybrid-scan Height", "km AGL", Scalar, "echo-tops", Bilinear, true, ["hybrid scan", "reflectivity height", "beam height"]);
descriptor!(BREF_1H_MAX_DESCRIPTOR, "mrms.base-reflectivity-max-1h", "One-hour maximum base reflectivity", "Base Reflectivity Max 1h", "dBZ", Scalar, "reflectivity", Bilinear, true, ["base reflectivity", "maximum", "swath"]);
descriptor!(CREF_1H_MAX_DESCRIPTOR, "mrms.composite-reflectivity-max-1h", "One-hour maximum composite reflectivity", "Composite Reflectivity Max 1h", "dBZ", Scalar, "reflectivity", Bilinear, true, ["composite reflectivity", "maximum", "swath"]);
descriptor!(BRIGHT_BAND_BOTTOM_DESCRIPTOR, "mrms.bright-band-bottom-height", "Bright-band bottom height", "Bright-band Bottom", "m AGL", Scalar, "height-msl", Bilinear, true, ["melting layer", "bright band", "height"]);
descriptor!(BRIGHT_BAND_TOP_DESCRIPTOR, "mrms.bright-band-top-height", "Bright-band top height", "Bright-band Top", "m AGL", Scalar, "height-msl", Bilinear, true, ["melting layer", "bright band", "height"]);
descriptor!(MODEL_FREEZING_HEIGHT_DESCRIPTOR, "mrms.model-freezing-level-height", "Model freezing-level height", "Freezing-level Height", "m MSL", Scalar, "height-msl", Bilinear, true, ["model", "zero c", "freezing level"]);
descriptor!(RADAR_QPE_15M_DESCRIPTOR, "mrms.radar-qpe-15m", "Radar-only 15-minute precipitation", "Radar QPE 15m", "mm", Accumulation, "qpe-1h", Nearest, false, ["rain", "precipitation", "radar only"]);
descriptor!(REFLECTIVITY_MINUS5C_DESCRIPTOR, "mrms.reflectivity-minus-5c", "Reflectivity at the -5 °C level", "Reflectivity at -5 °C", "dBZ", Scalar, "reflectivity", Bilinear, true, ["freezing level", "hail", "isothermal"]);
descriptor!(REFLECTIVITY_MINUS15C_DESCRIPTOR, "mrms.reflectivity-minus-15c", "Reflectivity at the -15 °C level", "Reflectivity at -15 °C", "dBZ", Scalar, "reflectivity", Bilinear, true, ["hail growth", "isothermal"]);
descriptor!(SEAMLESS_HSR_DESCRIPTOR, "mrms.seamless-hsr", "Seamless hybrid-scan reflectivity", "Seamless HSR", "dBZ", Scalar, "reflectivity", Bilinear, true, ["hybrid scan", "lowest altitude", "vpr"]);
descriptor!(REFLECTIVITY_00_50_KM_DESCRIPTOR, "mrms.reflectivity-0-5-km", "Reflectivity at 0.5 km MSL", "Reflectivity 0.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_00_75_KM_DESCRIPTOR, "mrms.reflectivity-0-75-km", "Reflectivity at 0.75 km MSL", "Reflectivity 0.75 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_01_00_KM_DESCRIPTOR, "mrms.reflectivity-1-km", "Reflectivity at 1.0 km MSL", "Reflectivity 1.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_01_25_KM_DESCRIPTOR, "mrms.reflectivity-1-25-km", "Reflectivity at 1.25 km MSL", "Reflectivity 1.25 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_01_50_KM_DESCRIPTOR, "mrms.reflectivity-1-5-km", "Reflectivity at 1.5 km MSL", "Reflectivity 1.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_01_75_KM_DESCRIPTOR, "mrms.reflectivity-1-75-km", "Reflectivity at 1.75 km MSL", "Reflectivity 1.75 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_02_00_KM_DESCRIPTOR, "mrms.reflectivity-2-km", "Reflectivity at 2.0 km MSL", "Reflectivity 2.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_02_25_KM_DESCRIPTOR, "mrms.reflectivity-2-25-km", "Reflectivity at 2.25 km MSL", "Reflectivity 2.25 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_02_50_KM_DESCRIPTOR, "mrms.reflectivity-2-5-km", "Reflectivity at 2.5 km MSL", "Reflectivity 2.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_02_75_KM_DESCRIPTOR, "mrms.reflectivity-2-75-km", "Reflectivity at 2.75 km MSL", "Reflectivity 2.75 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_03_00_KM_DESCRIPTOR, "mrms.reflectivity-3-km", "Reflectivity at 3.0 km MSL", "Reflectivity 3.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_03_50_KM_DESCRIPTOR, "mrms.reflectivity-3-5-km", "Reflectivity at 3.5 km MSL", "Reflectivity 3.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_04_00_KM_DESCRIPTOR, "mrms.reflectivity-4-km", "Reflectivity at 4.0 km MSL", "Reflectivity 4.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_04_50_KM_DESCRIPTOR, "mrms.reflectivity-4-5-km", "Reflectivity at 4.5 km MSL", "Reflectivity 4.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_05_00_KM_DESCRIPTOR, "mrms.reflectivity-5-km", "Reflectivity at 5.0 km MSL", "Reflectivity 5.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_05_50_KM_DESCRIPTOR, "mrms.reflectivity-5-5-km", "Reflectivity at 5.5 km MSL", "Reflectivity 5.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_06_00_KM_DESCRIPTOR, "mrms.reflectivity-6-km", "Reflectivity at 6.0 km MSL", "Reflectivity 6.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_06_50_KM_DESCRIPTOR, "mrms.reflectivity-6-5-km", "Reflectivity at 6.5 km MSL", "Reflectivity 6.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_07_00_KM_DESCRIPTOR, "mrms.reflectivity-7-km", "Reflectivity at 7.0 km MSL", "Reflectivity 7.0 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(REFLECTIVITY_07_50_KM_DESCRIPTOR, "mrms.reflectivity-7-5-km", "Reflectivity at 7.5 km MSL", "Reflectivity 7.5 km", "dBZ", Scalar, "reflectivity", Bilinear, true, ["constant altitude", "vertical level", "capppi"]);
descriptor!(ALASKA_REFLECTIVITY_DESCRIPTOR, "mrms.alaska-composite-reflectivity", "Alaska composite reflectivity", "Alaska MRMS", "dBZ", Scalar, "reflectivity", Bilinear, true, ["alaska", "ak", "mosaic"]);
descriptor!(HAWAII_REFLECTIVITY_DESCRIPTOR, "mrms.hawaii-composite-reflectivity", "Hawaii composite reflectivity", "Hawaii MRMS", "dBZ", Scalar, "reflectivity", Bilinear, true, ["hawaii", "hi", "mosaic"]);
descriptor!(GUAM_REFLECTIVITY_DESCRIPTOR, "mrms.guam-composite-reflectivity", "Guam composite reflectivity", "Guam MRMS", "dBZ", Scalar, "reflectivity", Bilinear, true, ["guam", "gu", "mosaic"]);
descriptor!(CARIB_REFLECTIVITY_DESCRIPTOR, "mrms.caribbean-composite-reflectivity", "Caribbean composite reflectivity", "Caribbean MRMS", "dBZ", Scalar, "reflectivity", Bilinear, true, ["caribbean", "puerto rico", "pr", "mosaic"]);
descriptor!(ALASKA_PRECIP_RATE_DESCRIPTOR, "mrms.alaska-precip-rate", "Alaska precipitation rate", "Alaska Rain Rate", "mm/hr", Scalar, "precip-rate", Bilinear, true, ["alaska", "rain rate"]);
descriptor!(HAWAII_PRECIP_RATE_DESCRIPTOR, "mrms.hawaii-precip-rate", "Hawaii precipitation rate", "Hawaii Rain Rate", "mm/hr", Scalar, "precip-rate", Bilinear, true, ["hawaii", "rain rate"]);
descriptor!(GUAM_PRECIP_RATE_DESCRIPTOR, "mrms.guam-precip-rate", "Guam precipitation rate", "Guam Rain Rate", "mm/hr", Scalar, "precip-rate", Bilinear, true, ["guam", "rain rate"]);
descriptor!(CARIB_PRECIP_RATE_DESCRIPTOR, "mrms.caribbean-precip-rate", "Caribbean precipitation rate", "Caribbean Rain Rate", "mm/hr", Scalar, "precip-rate", Bilinear, true, ["caribbean", "puerto rico", "rain rate"]);
descriptor!(ALASKA_RADAR_QPE_01H_DESCRIPTOR, "mrms.alaska-radar-qpe-1h", "Alaska radar-only one-hour precipitation", "Alaska Radar QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["alaska", "rainfall", "radar only"]);
descriptor!(HAWAII_RADAR_QPE_01H_DESCRIPTOR, "mrms.hawaii-radar-qpe-1h", "Hawaii radar-only one-hour precipitation", "Hawaii Radar QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["hawaii", "rainfall", "radar only"]);
descriptor!(GUAM_RADAR_QPE_01H_DESCRIPTOR, "mrms.guam-radar-qpe-1h", "Guam radar-only one-hour precipitation", "Guam Radar QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["guam", "rainfall", "radar only"]);
descriptor!(CARIB_RADAR_QPE_01H_DESCRIPTOR, "mrms.caribbean-radar-qpe-1h", "Caribbean radar-only one-hour precipitation", "Caribbean Radar QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["caribbean", "puerto rico", "rainfall", "radar only"]);

pub struct CatalogProduct {
    pub descriptor: &'static FieldDescriptor,
    pub product: &'static str,
    pub slug: &'static str,
    pub description: &'static str,
}

impl CatalogProduct {
    /// Constant-altitude reflectivity level encoded by the operational object path.
    pub fn height_msl_km(&self) -> Option<f32> {
        self.product
            .strip_prefix("CONUS/MergedReflectivityQC_")?
            .parse()
            .ok()
    }
}

pub static CATALOG: [CatalogProduct; 75] = [
    CatalogProduct { descriptor: &ECHO_TOP_30_DESCRIPTOR, product: "CONUS/EchoTop_30_00.50", slug: "mrms-echo-top-30", description: "Height of the 30 dBZ storm top above ground" },
    CatalogProduct { descriptor: &ECHO_TOP_50_DESCRIPTOR, product: "CONUS/EchoTop_50_00.50", slug: "mrms-echo-top-50", description: "Height of the 50 dBZ core for storm-severity analysis" },
    CatalogProduct { descriptor: &ECHO_TOP_60_DESCRIPTOR, product: "CONUS/EchoTop_60_00.50", slug: "mrms-echo-top-60", description: "Height of the strongest 60 dBZ core" },
    CatalogProduct { descriptor: &VIL_DENSITY_DESCRIPTOR, product: "CONUS/VIL_Density_00.50", slug: "mrms-vil-density", description: "Liquid water normalized by storm depth" },
    CatalogProduct { descriptor: &RADAR_QPE_01H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_01H_00.00", slug: "mrms-radar-qpe-1h", description: "One-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_03H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_03H_00.00", slug: "mrms-radar-qpe-3h", description: "Three-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_06H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_06H_00.00", slug: "mrms-radar-qpe-6h", description: "Six-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_12H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_12H_00.00", slug: "mrms-radar-qpe-12h", description: "12-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_24H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_24H_00.00", slug: "mrms-radar-qpe-24h", description: "24-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_48H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_48H_00.00", slug: "mrms-radar-qpe-48h", description: "48-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &RADAR_QPE_72H_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_72H_00.00", slug: "mrms-radar-qpe-72h", description: "72-hour precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &LAYER_REFLECTIVITY_LOW_DESCRIPTOR, product: "CONUS/LayerCompositeReflectivity_Low_00.50", slug: "mrms-layer-reflectivity-low", description: "Strongest reflectivity in the low 0–24 kft layer" },
    CatalogProduct { descriptor: &LAYER_REFLECTIVITY_HIGH_DESCRIPTOR, product: "CONUS/LayerCompositeReflectivity_High_00.50", slug: "mrms-layer-reflectivity-high", description: "Strongest reflectivity in the high 24–60 kft layer" },
    CatalogProduct { descriptor: &LAYER_REFLECTIVITY_SUPER_DESCRIPTOR, product: "CONUS/LayerCompositeReflectivity_Super_00.50", slug: "mrms-layer-reflectivity-super", description: "Strongest reflectivity in the 33–60 kft layer" },
    CatalogProduct { descriptor: &FLASH_ARI01H_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARI01H_00.00", slug: "mrms-flash-ari-1h", description: "How rare the last hour of rainfall is at this location" },
    CatalogProduct { descriptor: &FLASH_ARI03H_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARI03H_00.00", slug: "mrms-flash-ari-3h", description: "How rare the last three hours of rainfall are" },
    CatalogProduct { descriptor: &FLASH_ARI06H_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARI06H_00.00", slug: "mrms-flash-ari-6h", description: "How rare the last six hours of rainfall are" },
    CatalogProduct { descriptor: &FLASH_ARI12H_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARI12H_00.00", slug: "mrms-flash-ari-12h", description: "How rare the last 12 hours of rainfall are" },
    CatalogProduct { descriptor: &FLASH_ARI24H_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARI24H_00.00", slug: "mrms-flash-ari-24h", description: "How rare the last 24 hours of rainfall are" },
    CatalogProduct { descriptor: &FLASH_ARIMAX_DESCRIPTOR, product: "CONUS/FLASH_QPE_ARIMAX_00.00", slug: "mrms-flash-ari-max", description: "Largest recurrence interval across FLASH rainfall windows" },
    CatalogProduct { descriptor: &REFLECTIVITY_0C_DESCRIPTOR, product: "CONUS/Reflectivity_0C_00.50", slug: "mrms-reflectivity-0c", description: "Reflectivity intersecting the analyzed freezing level" },
    CatalogProduct { descriptor: &REFLECTIVITY_MINUS10C_DESCRIPTOR, product: "CONUS/Reflectivity_-10C_00.50", slug: "mrms-reflectivity-minus-10c", description: "Reflectivity in the -10 °C hail-growth layer" },
    CatalogProduct { descriptor: &REFLECTIVITY_MINUS20C_DESCRIPTOR, product: "CONUS/Reflectivity_-20C_00.50", slug: "mrms-reflectivity-minus-20c", description: "Reflectivity in the -20 °C hail-growth layer" },
    CatalogProduct { descriptor: &QPE_48H_DESCRIPTOR, product: "CONUS/MultiSensor_QPE_48H_Pass2_00.00", slug: "mrms-qpe-48h", description: "Gauge-corrected precipitation accumulated over 48 hours" },
    CatalogProduct { descriptor: &QPE_72H_DESCRIPTOR, product: "CONUS/MultiSensor_QPE_72H_Pass2_00.00", slug: "mrms-qpe-72h", description: "Gauge-corrected precipitation accumulated over 72 hours" },
    CatalogProduct { descriptor: &FLASH_FFG01H_DESCRIPTOR, product: "CONUS/FLASH_QPE_FFG01H_00.00", slug: "mrms-flash-ffg-1h", description: "One-hour rainfall divided by current flash-flood guidance" },
    CatalogProduct { descriptor: &FLASH_FFG03H_DESCRIPTOR, product: "CONUS/FLASH_QPE_FFG03H_00.00", slug: "mrms-flash-ffg-3h", description: "Three-hour rainfall divided by current flash-flood guidance" },
    CatalogProduct { descriptor: &FLASH_FFG06H_DESCRIPTOR, product: "CONUS/FLASH_QPE_FFG06H_00.00", slug: "mrms-flash-ffg-6h", description: "Six-hour rainfall divided by current flash-flood guidance" },
    CatalogProduct { descriptor: &FLASH_FFGMAX_DESCRIPTOR, product: "CONUS/FLASH_QPE_FFGMAX_00.00", slug: "mrms-flash-ffg-max", description: "Largest rainfall-to-guidance ratio across the published durations" },
    CatalogProduct { descriptor: &FLASH_CREST_UNIT_FLOW_DESCRIPTOR, product: "CONUS/FLASH_CREST_MAXUNITSTREAMFLOW_00.00", slug: "mrms-flash-crest-unit-flow", description: "Maximum CREST streamflow normalized by upstream basin area" },
    CatalogProduct { descriptor: &FLASH_CREST_SOIL_SAT_DESCRIPTOR, product: "CONUS/FLASH_CREST_MAXSOILSAT_00.00", slug: "mrms-flash-crest-soil-saturation", description: "Maximum CREST modeled soil saturation" },
    CatalogProduct { descriptor: &COMPOSITE_HEIGHT_DESCRIPTOR, product: "CONUS/HeightCompositeReflectivity_00.50", slug: "mrms-composite-reflectivity-height", description: "Altitude MSL of the strongest reflectivity in each column" },
    CatalogProduct { descriptor: &LOW_LEVEL_HEIGHT_DESCRIPTOR, product: "CONUS/HeightLowLevelCompositeReflectivity_00.50", slug: "mrms-low-level-reflectivity-height", description: "Altitude MSL of the strongest reflectivity below 4 km" },
    CatalogProduct { descriptor: &SEAMLESS_HSR_HEIGHT_DESCRIPTOR, product: "CONUS/SeamlessHSRHeight_00.00", slug: "mrms-seamless-hsr-height", description: "Height AGL sampled by the seamless hybrid-scan reflectivity" },
    CatalogProduct { descriptor: &BREF_1H_MAX_DESCRIPTOR, product: "CONUS/BREF_1HR_MAX_00.50", slug: "mrms-base-reflectivity-max-1h", description: "Largest base reflectivity observed during the past hour" },
    CatalogProduct { descriptor: &CREF_1H_MAX_DESCRIPTOR, product: "CONUS/CREF_1HR_MAX_00.50", slug: "mrms-composite-reflectivity-max-1h", description: "Largest composite reflectivity observed during the past hour" },
    CatalogProduct { descriptor: &BRIGHT_BAND_BOTTOM_DESCRIPTOR, product: "CONUS/BrightBandBottomHeight_00.00", slug: "mrms-bright-band-bottom-height", description: "Analyzed bottom of the radar bright band above ground" },
    CatalogProduct { descriptor: &BRIGHT_BAND_TOP_DESCRIPTOR, product: "CONUS/BrightBandTopHeight_00.00", slug: "mrms-bright-band-top-height", description: "Analyzed top of the radar bright band above ground" },
    CatalogProduct { descriptor: &MODEL_FREEZING_HEIGHT_DESCRIPTOR, product: "CONUS/Model_0degC_Height_00.50", slug: "mrms-model-freezing-level-height", description: "Model-analyzed altitude of the freezing level" },
    CatalogProduct { descriptor: &RADAR_QPE_15M_DESCRIPTOR, product: "CONUS/RadarOnly_QPE_15M_00.00", slug: "mrms-radar-qpe-15m", description: "Fifteen-minute precipitation from radar without gauge correction" },
    CatalogProduct { descriptor: &REFLECTIVITY_MINUS5C_DESCRIPTOR, product: "CONUS/Reflectivity_-5C_00.50", slug: "mrms-reflectivity-minus-5c", description: "Reflectivity intersecting the -5 °C level" },
    CatalogProduct { descriptor: &REFLECTIVITY_MINUS15C_DESCRIPTOR, product: "CONUS/Reflectivity_-15C_00.50", slug: "mrms-reflectivity-minus-15c", description: "Reflectivity intersecting the -15 °C hail-growth layer" },
    CatalogProduct { descriptor: &SEAMLESS_HSR_DESCRIPTOR, product: "CONUS/SeamlessHSR_00.00", slug: "mrms-seamless-hsr", description: "Lowest usable hybrid-scan reflectivity with vertical-profile correction" },
    CatalogProduct { descriptor: &REFLECTIVITY_00_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_00.50", slug: "mrms-reflectivity-0-5-km", description: "Quality-controlled reflectivity at 0.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_00_75_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_00.75", slug: "mrms-reflectivity-0-75-km", description: "Quality-controlled reflectivity at 0.75 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_01_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_01.00", slug: "mrms-reflectivity-1-km", description: "Quality-controlled reflectivity at 1.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_01_25_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_01.25", slug: "mrms-reflectivity-1-25-km", description: "Quality-controlled reflectivity at 1.25 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_01_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_01.50", slug: "mrms-reflectivity-1-5-km", description: "Quality-controlled reflectivity at 1.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_01_75_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_01.75", slug: "mrms-reflectivity-1-75-km", description: "Quality-controlled reflectivity at 1.75 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_02_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_02.00", slug: "mrms-reflectivity-2-km", description: "Quality-controlled reflectivity at 2.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_02_25_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_02.25", slug: "mrms-reflectivity-2-25-km", description: "Quality-controlled reflectivity at 2.25 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_02_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_02.50", slug: "mrms-reflectivity-2-5-km", description: "Quality-controlled reflectivity at 2.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_02_75_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_02.75", slug: "mrms-reflectivity-2-75-km", description: "Quality-controlled reflectivity at 2.75 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_03_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_03.00", slug: "mrms-reflectivity-3-km", description: "Quality-controlled reflectivity at 3.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_03_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_03.50", slug: "mrms-reflectivity-3-5-km", description: "Quality-controlled reflectivity at 3.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_04_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_04.00", slug: "mrms-reflectivity-4-km", description: "Quality-controlled reflectivity at 4.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_04_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_04.50", slug: "mrms-reflectivity-4-5-km", description: "Quality-controlled reflectivity at 4.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_05_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_05.00", slug: "mrms-reflectivity-5-km", description: "Quality-controlled reflectivity at 5.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_05_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_05.50", slug: "mrms-reflectivity-5-5-km", description: "Quality-controlled reflectivity at 5.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_06_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_06.00", slug: "mrms-reflectivity-6-km", description: "Quality-controlled reflectivity at 6.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_06_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_06.50", slug: "mrms-reflectivity-6-5-km", description: "Quality-controlled reflectivity at 6.5 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_07_00_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_07.00", slug: "mrms-reflectivity-7-km", description: "Quality-controlled reflectivity at 7.0 km MSL" },
    CatalogProduct { descriptor: &REFLECTIVITY_07_50_KM_DESCRIPTOR, product: "CONUS/MergedReflectivityQC_07.50", slug: "mrms-reflectivity-7-5-km", description: "Quality-controlled reflectivity at 7.5 km MSL" },
    // Append regional entries to preserve existing MrmsCatalog indices in saved workspaces.
    CatalogProduct { descriptor: &ALASKA_REFLECTIVITY_DESCRIPTOR, product: "ALASKA/MergedReflectivityQCComposite_00.50", slug: "mrms-alaska-reflectivity", description: "NOAA MRMS composite reflectivity over Alaska" },
    CatalogProduct { descriptor: &HAWAII_REFLECTIVITY_DESCRIPTOR, product: "HAWAII/MergedReflectivityQCComposite_00.50", slug: "mrms-hawaii-reflectivity", description: "NOAA MRMS composite reflectivity over Hawaii" },
    CatalogProduct { descriptor: &GUAM_REFLECTIVITY_DESCRIPTOR, product: "GUAM/MergedReflectivityQCComposite_00.50", slug: "mrms-guam-reflectivity", description: "NOAA MRMS composite reflectivity over Guam" },
    CatalogProduct { descriptor: &CARIB_REFLECTIVITY_DESCRIPTOR, product: "CARIB/MergedReflectivityQCComposite_00.50", slug: "mrms-caribbean-reflectivity", description: "NOAA MRMS composite reflectivity over the Caribbean" },
    CatalogProduct { descriptor: &ALASKA_PRECIP_RATE_DESCRIPTOR, product: "ALASKA/PrecipRate_00.00", slug: "mrms-alaska-precip-rate", description: "Instantaneous NOAA MRMS precipitation rate over Alaska" },
    CatalogProduct { descriptor: &HAWAII_PRECIP_RATE_DESCRIPTOR, product: "HAWAII/PrecipRate_00.00", slug: "mrms-hawaii-precip-rate", description: "Instantaneous NOAA MRMS precipitation rate over Hawaii" },
    CatalogProduct { descriptor: &GUAM_PRECIP_RATE_DESCRIPTOR, product: "GUAM/PrecipRate_00.00", slug: "mrms-guam-precip-rate", description: "Instantaneous NOAA MRMS precipitation rate over Guam" },
    CatalogProduct { descriptor: &CARIB_PRECIP_RATE_DESCRIPTOR, product: "CARIB/PrecipRate_00.00", slug: "mrms-caribbean-precip-rate", description: "Instantaneous NOAA MRMS precipitation rate over the Caribbean" },
    CatalogProduct { descriptor: &ALASKA_RADAR_QPE_01H_DESCRIPTOR, product: "ALASKA/RadarOnly_QPE_01H_00.00", slug: "mrms-alaska-radar-qpe-1h", description: "One-hour radar-only precipitation over Alaska" },
    CatalogProduct { descriptor: &HAWAII_RADAR_QPE_01H_DESCRIPTOR, product: "HAWAII/RadarOnly_QPE_01H_00.00", slug: "mrms-hawaii-radar-qpe-1h", description: "One-hour radar-only precipitation over Hawaii" },
    CatalogProduct { descriptor: &GUAM_RADAR_QPE_01H_DESCRIPTOR, product: "GUAM/RadarOnly_QPE_01H_00.00", slug: "mrms-guam-radar-qpe-1h", description: "One-hour radar-only precipitation over Guam" },
    CatalogProduct { descriptor: &CARIB_RADAR_QPE_01H_DESCRIPTOR, product: "CARIB/RadarOnly_QPE_01H_00.00", slug: "mrms-caribbean-radar-qpe-1h", description: "One-hour radar-only precipitation over the Caribbean" },
];
descriptor!(ROTATION_DESCRIPTOR, "mrms.rotation-track", "Rotation track", "Rotation Track", "s⁻¹", Accumulation, "rotation", Nearest, false, ["rotation", "azimuthal shear"]);
descriptor!(QPE_01H_DESCRIPTOR, "mrms.qpe-1h", "One-hour quantitative precipitation estimate", "QPE 1h", "mm", Accumulation, "qpe-1h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_03H_DESCRIPTOR, "mrms.qpe-3h", "Three-hour quantitative precipitation estimate", "QPE 3h", "mm", Accumulation, "qpe-3h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_06H_DESCRIPTOR, "mrms.qpe-6h", "Six-hour quantitative precipitation estimate", "QPE 6h", "mm", Accumulation, "qpe-6h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_12H_DESCRIPTOR, "mrms.qpe-12h", "12-hour quantitative precipitation estimate", "QPE 12h", "mm", Accumulation, "qpe-12h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_24H_DESCRIPTOR, "mrms.qpe-24h", "24-hour quantitative precipitation estimate", "QPE 24h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_48H_DESCRIPTOR, "mrms.qpe-48h", "48-hour quantitative precipitation estimate", "QPE 48h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation"]);
descriptor!(QPE_72H_DESCRIPTOR, "mrms.qpe-72h", "72-hour quantitative precipitation estimate", "QPE 72h", "mm", Accumulation, "qpe-24h", Nearest, false, ["rain", "precipitation"]);
descriptor!(PRECIP_RATE_DESCRIPTOR, "mrms.precip-rate", "Surface precipitation rate", "Precip Rate", "mm/hr", Scalar, "precip-rate", Bilinear, true, ["rain rate"]);
descriptor!(PRECIP_TYPE_DESCRIPTOR, "mrms.precip-type", "Surface precipitation type", "Precip Type", "category", Categorical, "precip-type", Nearest, false, ["rain", "snow", "sleet"]);
descriptor!(FLASH_ARI30_DESCRIPTOR, "mrms.flash-ari30", "30-minute flash-flood recurrence interval", "FLASH ARI", "yr", Scalar, "flash-flood", Bilinear, false, ["flood", "ari"]);

pub static DESCRIPTORS: [&FieldDescriptor; 94] = [
    &REFLECTIVITY_DESCRIPTOR,
    &LOW_LEVEL_REFLECTIVITY_DESCRIPTOR,
    &LIGHTNING_DESCRIPTOR,
    &MESH_DESCRIPTOR,
    &HAIL_SWATH_DESCRIPTOR,
    &AZSHEAR_DESCRIPTOR,
    &AZSHEAR_MID_DESCRIPTOR,
    &POSH_DESCRIPTOR,
    &ECHO_TOP_18_DESCRIPTOR,
    &VIL_DESCRIPTOR,
    &ECHO_TOP_30_DESCRIPTOR,
    &ECHO_TOP_50_DESCRIPTOR,
    &ECHO_TOP_60_DESCRIPTOR,
    &VIL_DENSITY_DESCRIPTOR,
    &RADAR_QPE_01H_DESCRIPTOR,
    &RADAR_QPE_03H_DESCRIPTOR,
    &RADAR_QPE_06H_DESCRIPTOR,
    &RADAR_QPE_12H_DESCRIPTOR,
    &RADAR_QPE_24H_DESCRIPTOR,
    &RADAR_QPE_48H_DESCRIPTOR,
    &RADAR_QPE_72H_DESCRIPTOR,
    &LAYER_REFLECTIVITY_LOW_DESCRIPTOR,
    &LAYER_REFLECTIVITY_HIGH_DESCRIPTOR,
    &LAYER_REFLECTIVITY_SUPER_DESCRIPTOR,
    &REFLECTIVITY_0C_DESCRIPTOR,
    &REFLECTIVITY_MINUS10C_DESCRIPTOR,
    &REFLECTIVITY_MINUS20C_DESCRIPTOR,
    &FLASH_ARI01H_DESCRIPTOR,
    &FLASH_ARI03H_DESCRIPTOR,
    &FLASH_ARI06H_DESCRIPTOR,
    &FLASH_ARI12H_DESCRIPTOR,
    &FLASH_ARI24H_DESCRIPTOR,
    &FLASH_ARIMAX_DESCRIPTOR,
    &FLASH_FFG01H_DESCRIPTOR,
    &FLASH_FFG03H_DESCRIPTOR,
    &FLASH_FFG06H_DESCRIPTOR,
    &FLASH_FFGMAX_DESCRIPTOR,
    &FLASH_CREST_UNIT_FLOW_DESCRIPTOR,
    &FLASH_CREST_SOIL_SAT_DESCRIPTOR,
    &COMPOSITE_HEIGHT_DESCRIPTOR,
    &LOW_LEVEL_HEIGHT_DESCRIPTOR,
    &SEAMLESS_HSR_HEIGHT_DESCRIPTOR,
    &BREF_1H_MAX_DESCRIPTOR,
    &CREF_1H_MAX_DESCRIPTOR,
    &BRIGHT_BAND_BOTTOM_DESCRIPTOR,
    &BRIGHT_BAND_TOP_DESCRIPTOR,
    &MODEL_FREEZING_HEIGHT_DESCRIPTOR,
    &RADAR_QPE_15M_DESCRIPTOR,
    &REFLECTIVITY_MINUS5C_DESCRIPTOR,
    &REFLECTIVITY_MINUS15C_DESCRIPTOR,
    &SEAMLESS_HSR_DESCRIPTOR,
    &REFLECTIVITY_00_50_KM_DESCRIPTOR,
    &REFLECTIVITY_00_75_KM_DESCRIPTOR,
    &REFLECTIVITY_01_00_KM_DESCRIPTOR,
    &REFLECTIVITY_01_25_KM_DESCRIPTOR,
    &REFLECTIVITY_01_50_KM_DESCRIPTOR,
    &REFLECTIVITY_01_75_KM_DESCRIPTOR,
    &REFLECTIVITY_02_00_KM_DESCRIPTOR,
    &REFLECTIVITY_02_25_KM_DESCRIPTOR,
    &REFLECTIVITY_02_50_KM_DESCRIPTOR,
    &REFLECTIVITY_02_75_KM_DESCRIPTOR,
    &REFLECTIVITY_03_00_KM_DESCRIPTOR,
    &REFLECTIVITY_03_50_KM_DESCRIPTOR,
    &REFLECTIVITY_04_00_KM_DESCRIPTOR,
    &REFLECTIVITY_04_50_KM_DESCRIPTOR,
    &REFLECTIVITY_05_00_KM_DESCRIPTOR,
    &REFLECTIVITY_05_50_KM_DESCRIPTOR,
    &REFLECTIVITY_06_00_KM_DESCRIPTOR,
    &REFLECTIVITY_06_50_KM_DESCRIPTOR,
    &REFLECTIVITY_07_00_KM_DESCRIPTOR,
    &REFLECTIVITY_07_50_KM_DESCRIPTOR,
    &ROTATION_DESCRIPTOR,
    &QPE_01H_DESCRIPTOR,
    &QPE_03H_DESCRIPTOR,
    &QPE_06H_DESCRIPTOR,
    &QPE_12H_DESCRIPTOR,
    &QPE_24H_DESCRIPTOR,
    &QPE_48H_DESCRIPTOR,
    &QPE_72H_DESCRIPTOR,
    &PRECIP_RATE_DESCRIPTOR,
    &PRECIP_TYPE_DESCRIPTOR,
    &FLASH_ARI30_DESCRIPTOR,
    &ALASKA_REFLECTIVITY_DESCRIPTOR,
    &HAWAII_REFLECTIVITY_DESCRIPTOR,
    &GUAM_REFLECTIVITY_DESCRIPTOR,
    &CARIB_REFLECTIVITY_DESCRIPTOR,
    &ALASKA_PRECIP_RATE_DESCRIPTOR,
    &HAWAII_PRECIP_RATE_DESCRIPTOR,
    &GUAM_PRECIP_RATE_DESCRIPTOR,
    &CARIB_PRECIP_RATE_DESCRIPTOR,
    &ALASKA_RADAR_QPE_01H_DESCRIPTOR,
    &HAWAII_RADAR_QPE_01H_DESCRIPTOR,
    &GUAM_RADAR_QPE_01H_DESCRIPTOR,
    &CARIB_RADAR_QPE_01H_DESCRIPTOR,
];

/// Source object path for a registered MRMS field.
pub fn product_for_id(
    id: &str,
    lightning_minutes: u16,
    hail_minutes: u16,
    rotation_minutes: u16,
) -> Option<&'static str> {
    Some(match id {
        "mrms.composite-reflectivity" => REFLECTIVITY,
        "mrms.low-level-composite-reflectivity" => LOW_LEVEL_REFLECTIVITY,
        "mrms.nldn-cg-density" => lightning_density(lightning_minutes),
        "mrms.mesh" => MESH,
        "mrms.mesh-max" => hail_swath(hail_minutes),
        "mrms.azshear-0-2km" => AZSHEAR,
        "mrms.azshear-3-6km" => AZSHEAR_MID,
        "mrms.posh" => POSH,
        "mrms.echo-top-18" => ECHO_TOP_18,
        "mrms.vil" => VIL,
        "mrms.rotation-track" => rotation_track(rotation_minutes),
        "mrms.qpe-1h" => QPE_01H,
        "mrms.qpe-3h" => QPE_03H,
        "mrms.qpe-6h" => QPE_06H,
        "mrms.qpe-12h" => QPE_12H,
        "mrms.qpe-24h" => QPE_24H,
        "mrms.precip-rate" => PRECIP_RATE,
        "mrms.precip-type" => PRECIP_TYPE,
        "mrms.flash-ari30" => FLASH_ARI30,
        _ => return CATALOG.iter().find(|entry| entry.descriptor.id.0 == id).map(|entry| entry.product),
    })
}

/// Cloud-to-ground lightning strike density, 5-minute average (strikes/km²/min).
pub const LIGHTNING: &str = "CONUS/NLDN_CG_005min_AvgDensity_00.00";

/// NLDN cloud-to-ground strike-density product for an averaging window in minutes
/// (1/5/15/30 published; anything else falls back to 5).
pub fn lightning_density(minutes: u16) -> &'static str {
    match minutes {
        1 => "CONUS/NLDN_CG_001min_AvgDensity_00.00",
        15 => "CONUS/NLDN_CG_015min_AvgDensity_00.00",
        30 => "CONUS/NLDN_CG_030min_AvgDensity_00.00",
        _ => LIGHTNING,
    }
}
/// Max Estimated Size of Hail (mm).
pub const MESH: &str = "CONUS/MESH_00.50";
/// 24-hour running max of MESH (mm) — hail swaths / damage tracks.
pub const MESH_1440: &str = "CONUS/MESH_Max_1440min_00.50";

/// Running-max MESH (hail swath) product for an accumulation window in minutes.
///
/// MRMS publishes the accumulation itself, so the swath is a fetch rather than a grid the client
/// keeps a history of and maxes frame by frame. 30/60/120/240/360/1440 are published; 720 is not
/// (checked against the bucket listing), and anything else falls back to the 24-hour swath.
pub fn hail_swath(minutes: u16) -> &'static str {
    match minutes {
        30 => "CONUS/MESH_Max_30min_00.50",
        60 => "CONUS/MESH_Max_60min_00.50",
        120 => "CONUS/MESH_Max_120min_00.50",
        240 => "CONUS/MESH_Max_240min_00.50",
        360 => "CONUS/MESH_Max_360min_00.50",
        _ => MESH_1440,
    }
}
/// Instantaneous 0–2 km AGL azimuthal shear (s⁻¹).
pub const AZSHEAR: &str = "CONUS/MergedAzShear_0-2kmAGL_00.50";
/// Instantaneous 3–6 km AGL azimuthal shear (s⁻¹).
pub const AZSHEAR_MID: &str = "CONUS/MergedAzShear_3-6kmAGL_00.50";
/// Probability of severe hail (%).
pub const POSH: &str = "CONUS/POSH_00.50";
/// Composite reflectivity from the lowest available radar observations (dBZ).
pub const LOW_LEVEL_REFLECTIVITY: &str = "CONUS/LowLevelCompositeReflectivity_00.50";
/// Height of the 18 dBZ echo top (km AGL).
pub const ECHO_TOP_18: &str = "CONUS/EchoTop_18_00.50";
/// High-resolution vertically integrated liquid (kg/m²).
pub const VIL: &str = "CONUS/LVL3_HighResVIL_00.50";
/// Multi-sensor 1-hour QPE accumulation, Pass-2 gauge-corrected (mm).
pub const QPE_01H: &str = "CONUS/MultiSensor_QPE_01H_Pass2_00.00";
/// Multi-sensor 3-hour QPE accumulation, Pass-2 gauge-corrected (mm).
pub const QPE_03H: &str = "CONUS/MultiSensor_QPE_03H_Pass2_00.00";
/// Multi-sensor 6-hour QPE accumulation, Pass-2 gauge-corrected (mm).
pub const QPE_06H: &str = "CONUS/MultiSensor_QPE_06H_Pass2_00.00";
/// Multi-sensor 12-hour QPE accumulation, Pass-2 gauge-corrected (mm).
pub const QPE_12H: &str = "CONUS/MultiSensor_QPE_12H_Pass2_00.00";
/// Multi-sensor 24-hour QPE accumulation, Pass-2 gauge-corrected (mm; storm-total scale).
pub const QPE_24H: &str = "CONUS/MultiSensor_QPE_24H_Pass2_00.00";
/// Instantaneous surface precipitation rate (mm/hr), 2-minute cadence.
pub const PRECIP_RATE: &str = "CONUS/PrecipRate_00.00";
/// Surface precipitation type flag (categorical: rain/snow/hail/convective).
pub const PRECIP_TYPE: &str = "CONUS/PrecipFlag_00.00";
/// FLASH flash-flood average recurrence interval over the 30-min QPE window (years).
pub const FLASH_ARI30: &str = "CONUS/FLASH_QPE_ARI30M_00.00";

/// Low-level rotation-track (accumulated azimuthal-shear max) product path for `minutes`.
pub fn rotation_track(minutes: u16) -> &'static str {
    match minutes {
        60 => "CONUS/RotationTrack60min_00.50",
        120 => "CONUS/RotationTrack120min_00.50",
        240 => "CONUS/RotationTrack240min_00.50",
        360 => "CONUS/RotationTrack360min_00.50",
        1440 => "CONUS/RotationTrack1440min_00.50",
        _ => "CONUS/RotationTrack30min_00.50",
    }
}

/// A decoded MRMS reflectivity field: a regular lat/lon grid of dBZ (`NaN` = no data).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct MrmsField {
    /// Row-major `ny × nx` dBZ values; row 0 is the northernmost latitude.
    #[cfg_attr(any(target_arch = "wasm32", test), serde(with = "crate::worker_array"))]
    pub values: Vec<f32>,
    pub nx: usize,
    pub ny: usize,
    /// Grid corner longitudes/latitudes (degrees, lon in −180..180).
    pub lon_west: f64,
    pub lon_east: f64,
    pub lat_north: f64,
    pub lat_south: f64,
    pub time: chrono::DateTime<chrono::Utc>,
}

/// Great-circle distance in km between two lat/lon points (haversine).
fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

impl MrmsField {
    /// Value from the cell containing `(lon, lat)`, or `None` outside the grid/missing data.
    pub fn sample_nearest(&self, lon: f64, lat: f64) -> Option<f32> {
        if self.nx == 0
            || self.ny == 0
            || lon < self.lon_west
            || lon > self.lon_east
            || lat < self.lat_south
            || lat > self.lat_north
        {
            return None;
        }
        let x = (((lon - self.lon_west) / (self.lon_east - self.lon_west) * self.nx as f64)
            .floor() as usize)
            .min(self.nx - 1);
        let y = (((self.lat_north - lat) / (self.lat_north - self.lat_south) * self.ny as f64)
            .floor() as usize)
            .min(self.ny - 1);
        let value = self.values[y * self.nx + x];
        value.is_finite().then_some(value)
    }

    /// Largest non-NaN grid value within `radius_km` of `(lon, lat)`, or 0.0 if none. Scans a
    /// lat/lon window sized to the radius and haversine-filters. Used for point proximity checks
    /// (e.g. lightning density near a saved location) against a density/intensity grid.
    pub fn max_within_km(&self, lon: f64, lat: f64, radius_km: f64) -> f32 {
        if self.nx == 0 || self.ny == 0 {
            return 0.0;
        }
        let dlon = (self.lon_east - self.lon_west) / self.nx as f64;
        let dlat = (self.lat_north - self.lat_south) / self.ny as f64; // rows go north→south
                                                                       // Degrees covering the radius (latitude ~111 km/deg; widen longitude by 1/cos lat).
        let dlat_deg = radius_km / 111.0;
        let dlon_deg = radius_km / (111.0 * lat.to_radians().cos().abs().max(0.05));
        let cx = ((lon - self.lon_west) / dlon).round() as isize;
        let cy = ((self.lat_north - lat) / dlat).round() as isize;
        let wx = (dlon_deg / dlon.abs()).ceil() as isize + 1;
        let wy = (dlat_deg / dlat.abs()).ceil() as isize + 1;
        let mut best = f32::NEG_INFINITY;
        for iy in (cy - wy).max(0)..=(cy + wy).min(self.ny as isize - 1) {
            for ix in (cx - wx).max(0)..=(cx + wx).min(self.nx as isize - 1) {
                let v = self.values[iy as usize * self.nx + ix as usize];
                if v.is_nan() || v <= best {
                    continue;
                }
                let clon = self.lon_west + (ix as f64 + 0.5) * dlon;
                let clat = self.lat_north - (iy as f64 + 0.5) * dlat;
                if haversine_km(lat, lon, clat, clon) <= radius_km {
                    best = v;
                }
            }
        }
        if best.is_finite() {
            best
        } else {
            0.0
        }
    }

    /// Value at `(lon, lat)` by bilinear interpolation of the four surrounding cell centres, or
    /// `None` outside the grid. Point sampling for things that walk the field continuously rather
    /// than drawing it as pixels (wind advection); [`max_within_km`](Self::max_within_km) answers a
    /// different question and answers it over a radius.
    ///
    /// NaN-aware: HRRR's scatter regrid leaves holes, so the weights of whichever corners are
    /// finite are renormalised over the corners that survive. That makes an isolated empty cell
    /// invisible and softens the domain edge by half a cell, instead of punching a hole through
    /// every sample that touches one. All four NaN → `None`, same as being off the grid.
    pub fn sample_bilinear(&self, lon: f64, lat: f64) -> Option<f32> {
        if self.nx == 0 || self.ny == 0 {
            return None;
        }
        if lon < self.lon_west
            || lon > self.lon_east
            || lat < self.lat_south
            || lat > self.lat_north
        {
            return None;
        }
        let dlon = (self.lon_east - self.lon_west) / self.nx as f64;
        let dlat = (self.lat_north - self.lat_south) / self.ny as f64; // rows go north→south
                                                                       // Cell *centres* sit half a cell in from the corners, as max_within_km also assumes.
        let fx = (lon - self.lon_west) / dlon - 0.5;
        let fy = (self.lat_north - lat) / dlat - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = ((fx - x0) as f32, (fy - y0) as f32);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let mut acc = 0.0f32;
        let mut wsum = 0.0f32;
        for (dx, dy, w) in [
            (0, 0, (1.0 - tx) * (1.0 - ty)),
            (1, 0, tx * (1.0 - ty)),
            (0, 1, (1.0 - tx) * ty),
            (1, 1, tx * ty),
        ] {
            let (x, y) = (x0 + dx, y0 + dy);
            if x < 0 || y < 0 || x >= self.nx as isize || y >= self.ny as isize {
                continue;
            }
            let v = self.values[y as usize * self.nx + x as usize];
            if !v.is_finite() {
                continue;
            }
            acc += v * w;
            wsum += w;
        }
        if wsum > 0.0 { Some(acc / wsum) } else { None }
    }

    /// Max-pool the grid down so both dimensions are `<= max_dim` (GPU texture limits). Some MRMS
    /// products (rotation tracks, AzShear) are 14000×7000 — larger than the 8192 texture cap.
    /// Max-pooling keeps the strongest signal in each block (right for shear/reflectivity).
    /// Every `n`-th cell, so the result is the largest grid no wider or taller than `max_dim`.
    ///
    /// Unlike [`decimated`](Self::decimated), which max-pools, this keeps whole grid points. A
    /// profile has to stay a profile: the max dewpoint of a block, over the max wind of the same
    /// block, is a column that exists nowhere.
    pub fn subsampled(&self, max_dim: usize) -> MrmsField {
        let factor = self.nx.max(self.ny).div_ceil(max_dim).max(1);
        if factor <= 1 {
            return self.clone();
        }
        let nx = self.nx.div_ceil(factor);
        let ny = self.ny.div_ceil(factor);
        let mut values = Vec::with_capacity(nx * ny);
        for oy in 0..ny {
            for ox in 0..nx {
                values.push(self.values[(oy * factor) * self.nx + ox * factor]);
            }
        }
        MrmsField {
            values,
            nx,
            ny,
            // The kept cells span the same corners minus whatever the last step overshoots.
            lon_west: self.lon_west,
            lon_east: self.lon_west
                + (nx - 1) as f64 * (self.lon_east - self.lon_west) / (self.nx - 1).max(1) as f64
                    * factor as f64,
            lat_north: self.lat_north,
            lat_south: self.lat_north
                - (ny - 1) as f64 * (self.lat_north - self.lat_south) / (self.ny - 1).max(1) as f64
                    * factor as f64,
            time: self.time,
        }
    }

    pub fn decimated(self, max_dim: usize) -> MrmsField {
        self.decimated_display(max_dim).unwrap_or(self)
    }

    /// Max-pool an oversized display grid while borrowing its native values.
    pub fn decimated_display(&self, max_dim: usize) -> Option<MrmsField> {
        let factor = self.nx.max(self.ny).div_ceil(max_dim);
        if factor <= 1 {
            return None;
        }
        let nx = self.nx.div_ceil(factor);
        let ny = self.ny.div_ceil(factor);
        let mut values = vec![f32::NAN; nx * ny];
        // One output row per task: rows are disjoint slices of `values`, so the result is
        // identical to the serial scan.
        let pool_row = |oy: usize, row: &mut [f32]| {
            for (ox, out) in row.iter_mut().enumerate() {
                let mut best = f32::NAN;
                for dy in 0..factor {
                    let sy = oy * factor + dy;
                    if sy >= self.ny {
                        break;
                    }
                    for dx in 0..factor {
                        let sx = ox * factor + dx;
                        if sx >= self.nx {
                            break;
                        }
                        let v = self.values[sy * self.nx + sx];
                        if v.is_finite() && (best.is_nan() || v > best) {
                            best = v;
                        }
                    }
                }
                *out = best;
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            values
                .par_chunks_mut(nx)
                .enumerate()
                .for_each(|(oy, row)| pool_row(oy, row));
        }
        #[cfg(target_arch = "wasm32")]
        for (oy, row) in values.chunks_mut(nx).enumerate() {
            pool_row(oy, row);
        }
        Some(MrmsField {
            values,
            nx,
            ny,
            lon_west: self.lon_west,
            lon_east: self.lon_east,
            lat_north: self.lat_north,
            lat_south: self.lat_south,
            time: self.time,
        })
    }
}

/// Fetch + decode the latest CONUS mosaic for `product` (see [`REFLECTIVITY`], [`LIGHTNING`]).
pub async fn fetch_latest(http: &reqwest::Client, product: &str) -> anyhow::Result<MrmsField> {
    let key = latest_available_key(http, product).await?;
    fetch_key(http, product, &key).await.map(|fetched| fetched.0)
}

/// Fetch composite reflectivity through the common metadata path.
pub async fn fetch_latest_frame(
    http: &reqwest::Client,
    product: &str,
) -> anyhow::Result<FieldFrame> {
    fetch_latest_frame_display(http, product, usize::MAX)
        .await
        .map(|(frame, _)| frame)
}

/// Fetch the latest native field and, when needed, a grid prepared for the display texture limit.
pub async fn fetch_latest_frame_display(
    http: &reqwest::Client,
    product: &str,
    max_dim: usize,
) -> anyhow::Result<(FieldFrame, Option<MrmsField>)> {
    anyhow::ensure!(max_dim > 0, "MRMS display dimension must be positive");
    anyhow::ensure!(
        descriptor_for_product(product).is_some(),
        "unregistered MRMS product {product}"
    );
    let key = latest_available_key(http, product).await?;
    fetch_frame_key_display(http, product, &key, max_dim).await
}

/// List the most recent public objects for a product, oldest to newest.
///
/// MRMS publishes timestamped objects under a UTC day prefix. A normal day has fewer than the
/// 2,000 keys requested here. Include yesterday around midnight so the loop does not collapse
/// to a single frame when the date changes. This deliberately performs a full listing rather
/// than using the incremental latest-key cursor, which would omit earlier loop frames.
pub async fn recent_keys(
    http: &reqwest::Client,
    product: &str,
    count: usize,
) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(descriptor_for_product(product).is_some(), "unregistered MRMS product {product}");
    anyhow::ensure!(count <= 32, "MRMS history is limited to 32 frames");
    if count == 0 {
        return Ok(Vec::new());
    }
    let today = chrono::Utc::now().date_naive();
    let yesterday = today.pred_opt().unwrap_or(today);
    let mut keys = Vec::new();
    for day in [today, yesterday] {
        let prefix = format!("{product}/{}/", day.format("%Y%m%d"));
        let url = format!("{BUCKET}/?list-type=2&prefix={prefix}&max-keys=2000");
        let xml = http
            .get(crate::net::fetch_url(&url))
            .timeout(crate::net::FEED_TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        keys.extend(listed_keys(&xml).into_iter().filter(|key| {
            key.starts_with(&prefix) && key.ends_with(".grib2.gz")
        }));
        if keys.len() >= count {
            break;
        }
    }
    keys.sort_unstable();
    keys.dedup();
    anyhow::ensure!(!keys.is_empty(), "no MRMS history found for {product}");
    Ok(keys.into_iter().rev().take(count).collect::<Vec<_>>().into_iter().rev().collect())
}

/// Return up to `count` objects at or before a selected UTC instant, oldest first.
///
/// Listing is bounded to the selected UTC day and its predecessor. A request near midnight can
/// therefore still build a complete short loop, without scanning the bucket's full archive.
pub async fn history_keys_before(
    http: &reqwest::Client,
    product: &str,
    at: chrono::DateTime<chrono::Utc>,
    count: usize,
) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(descriptor_for_product(product).is_some(), "unregistered MRMS product {product}");
    anyhow::ensure!(count <= 32, "MRMS history is limited to 32 frames");
    if count == 0 { return Ok(Vec::new()); }
    let day = at.date_naive();
    let yesterday = day.pred_opt().unwrap_or(day);
    let mut keys = Vec::new();
    for day in [day, yesterday] {
        let prefix = format!("{product}/{}/", day.format("%Y%m%d"));
        let url = format!("{BUCKET}/?list-type=2&prefix={prefix}&max-keys=2000");
        let xml = http.get(crate::net::fetch_url(&url))
            .timeout(crate::net::FEED_TIMEOUT).send().await?.error_for_status()?.text().await?;
        keys.extend(listed_keys(&xml).into_iter().filter(|key| {
            key.starts_with(&prefix) && key.ends_with(".grib2.gz")
                && key_time(key).is_some_and(|time| time <= at)
        }));
        if keys.len() >= count { break; }
    }
    keys.sort_unstable();
    keys.dedup();
    anyhow::ensure!(!keys.is_empty(), "no MRMS frames found before {} for {product}", at.to_rfc3339());
    Ok(keys.into_iter().rev().take(count).collect::<Vec<_>>().into_iter().rev().collect())
}

/// Timestamped MRMS objects in a short historical window. Callers still verify the decoded time.
pub async fn observation_keys(
    http: &reqwest::Client,
    product: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> anyhow::Result<Vec<(DateTime<Utc>, String)>> {
    Ok(history_keys_before(http, product, end, 32).await?
        .into_iter()
        .filter_map(|key| key_time(&key).filter(|time| *time >= start).map(|time| (time, key)))
        .collect())
}

/// Return only a native-grid point sample to the app so a history does not transfer whole grids
/// from the decoder worker or fill the browser's object cache with one-off measurements.
pub async fn sample_precip_rate_key(
    http: &reqwest::Client,
    key: &str,
    lon: f64,
    lat: f64,
) -> anyhow::Result<(DateTime<Utc>, Option<f32>)> {
    sample_point_key(http, PRECIP_RATE, key, lon, lat).await
}

pub async fn sample_point_key(
    http: &reqwest::Client, product: &str, key: &str, lon: f64, lat: f64,
) -> anyhow::Result<(DateTime<Utc>, Option<f32>)> {
    anyhow::ensure!(matches!(product, PRECIP_RATE | REFLECTIVITY)
        && key.starts_with(&format!("{product}/")) && key.ends_with(".grib2.gz") && key_time(key).is_some(),
        "invalid MRMS point sample key");
    let gz = match crate::object_cache::get("mrms", key).await {
        Some(cached) => cached.bytes,
        None => crate::opera::bounded_get(http, &format!("{BUCKET}/{key}"), MAX_COMPRESSED_BYTES).await?,
    };
    #[cfg(not(target_arch = "wasm32"))]
    { let product = product.to_owned();
      crate::task::blocking(move || sample_point(&product, &gz, lon, lat)).await? }
    #[cfg(target_arch = "wasm32")]
    {
        let request = postcard::to_allocvec(&(product, &gz, lon, lat))?;
        let wire = crate::wasm_worker::sample_mrms_precip_rate(request, key).await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(postcard::from_bytes(&wire)?)
    }
}

fn sample_point(product: &str, gz: &[u8], lon: f64, lat: f64) -> anyhow::Result<(DateTime<Utc>, Option<f32>)> {
    let (field, _) = decode_gz(product, gz, None)?;
    let value = field.sample_bilinear(lon, lat).filter(|value|
        value.is_finite() && (product != PRECIP_RATE || *value >= 0.0));
    Ok((field.time, value))
}

#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub fn sample_precip_rate_worker(bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let (product, gz, lon, lat): (&str, &[u8], f64, f64) = postcard::from_bytes(&bytes)?;
    anyhow::ensure!(matches!(product, PRECIP_RATE | REFLECTIVITY), "unsupported MRMS point product");
    Ok(postcard::to_allocvec(&sample_point(product, gz, lon, lat)?)?)
}

/// Fetch one object selected from [`recent_keys`] through the same decoder and cache as live MRMS.
pub async fn fetch_frame_key(
    http: &reqwest::Client,
    product: &str,
    key: &str,
) -> anyhow::Result<FieldFrame> {
    fetch_frame_key_display(http, product, key, usize::MAX)
        .await
        .map(|(frame, _)| frame)
}

/// Decode a selected object and prepare any smaller display grid away from the interface thread.
pub async fn fetch_frame_key_display(
    http: &reqwest::Client,
    product: &str,
    key: &str,
    max_dim: usize,
) -> anyhow::Result<(FieldFrame, Option<MrmsField>)> {
    let descriptor = descriptor_for_product(product)
        .ok_or_else(|| anyhow::anyhow!("unregistered MRMS product {product}"))?;
    anyhow::ensure!(max_dim > 0, "MRMS display dimension must be positive");
    anyhow::ensure!(
        key.starts_with(&format!("{product}/")) && key.ends_with(".grib2.gz"),
        "MRMS key does not belong to {product}"
    );
    let (field, display, received_time) =
        fetch_key_display(http, product, key, Some(max_dim)).await?;
    let valid_time = field.time;
    let frame = FieldFrame::new(
        descriptor,
        field,
        DataStamp {
            source_identity: key.to_owned(),
            issue_time: None,
            run_time: None,
            valid_time,
            received_time,
            class: DataClass::Analysis,
            quality: QualitySummary::Unknown,
            available_members: None,
        },
    );
    Ok((frame, display))
}

/// Registry metadata for a currently supported MRMS object path.
pub fn descriptor_for_product(product: &str) -> Option<&'static FieldDescriptor> {
    Some(match product {
        REFLECTIVITY => &REFLECTIVITY_DESCRIPTOR,
        LOW_LEVEL_REFLECTIVITY => &LOW_LEVEL_REFLECTIVITY_DESCRIPTOR,
        LIGHTNING
        | "CONUS/NLDN_CG_001min_AvgDensity_00.00"
        | "CONUS/NLDN_CG_015min_AvgDensity_00.00"
        | "CONUS/NLDN_CG_030min_AvgDensity_00.00" => &LIGHTNING_DESCRIPTOR,
        MESH => &MESH_DESCRIPTOR,
        MESH_1440
        | "CONUS/MESH_Max_30min_00.50"
        | "CONUS/MESH_Max_60min_00.50"
        | "CONUS/MESH_Max_120min_00.50"
        | "CONUS/MESH_Max_240min_00.50"
        | "CONUS/MESH_Max_360min_00.50" => &HAIL_SWATH_DESCRIPTOR,
        AZSHEAR => &AZSHEAR_DESCRIPTOR,
        AZSHEAR_MID => &AZSHEAR_MID_DESCRIPTOR,
        POSH => &POSH_DESCRIPTOR,
        ECHO_TOP_18 => &ECHO_TOP_18_DESCRIPTOR,
        VIL => &VIL_DESCRIPTOR,
        "CONUS/RotationTrack30min_00.50"
        | "CONUS/RotationTrack60min_00.50"
        | "CONUS/RotationTrack120min_00.50"
        | "CONUS/RotationTrack240min_00.50"
        | "CONUS/RotationTrack360min_00.50"
        | "CONUS/RotationTrack1440min_00.50" => &ROTATION_DESCRIPTOR,
        QPE_01H => &QPE_01H_DESCRIPTOR,
        QPE_03H => &QPE_03H_DESCRIPTOR,
        QPE_06H => &QPE_06H_DESCRIPTOR,
        QPE_12H => &QPE_12H_DESCRIPTOR,
        QPE_24H => &QPE_24H_DESCRIPTOR,
        PRECIP_RATE => &PRECIP_RATE_DESCRIPTOR,
        PRECIP_TYPE => &PRECIP_TYPE_DESCRIPTOR,
        FLASH_ARI30 => &FLASH_ARI30_DESCRIPTOR,
        _ => {
            return CATALOG
                .iter()
                .find(|entry| entry.product == product)
                .map(|entry| entry.descriptor)
        }
    })
}

fn normalize_product_missing(product: &str, field: &mut MrmsField) {
    if descriptor_for_product(product).is_some_and(|descriptor| {
        matches!(descriptor.palette_key, "reflectivity" | "azshear")
    }) {
        return;
    }
    field
        .values
        .iter_mut()
        .filter(|value| value.is_finite() && **value < 0.0)
        .for_each(|value| *value = f32::NAN);
}

async fn fetch_key(
    http: &reqwest::Client,
    product: &str,
    key: &str,
) -> anyhow::Result<(MrmsField, chrono::DateTime<chrono::Utc>)> {
    let (field, _, received_time) = fetch_key_display(http, product, key, None).await?;
    Ok((field, received_time))
}

async fn fetch_key_display(
    http: &reqwest::Client,
    product: &str,
    key: &str,
    max_dim: Option<usize>,
) -> anyhow::Result<(MrmsField, Option<MrmsField>, chrono::DateTime<chrono::Utc>)> {
    if let Some(cached) = crate::object_cache::get("mrms", key).await {
        crate::stats::radar_event("cache_hit", key, serde_json::json!({"source":"MRMS", "bytes":cached.bytes.len()}));
        let (field, display) = decode_gz_async(product, key, cached.bytes, max_dim).await?;
        return Ok((field, display, cached.received_at));
    }
    let url = format!("{BUCKET}/{key}");
    crate::stats::radar_event("request_start", key, serde_json::json!({"source":"MRMS"}));
    let gz = crate::opera::bounded_get(http, &url, MAX_COMPRESSED_BYTES).await?;
    let received_at = chrono::Utc::now();
    crate::stats::radar_event("download_complete", key, serde_json::json!({"source":"MRMS", "bytes":gz.len()}));
    let (field, display) = decode_gz_async(product, key, gz.clone(), max_dim).await?;
    if let Err(error) = crate::object_cache::put("mrms", key, &gz, received_at).await {
        log::warn!("MRMS browser cache write failed: {error}");
    }
    Ok((field, display, received_at))
}

async fn decode_gz_async(
    product: &str,
    key: &str,
    gz: Vec<u8>,
    max_dim: Option<usize>,
) -> anyhow::Result<(MrmsField, Option<MrmsField>)> {
    crate::stats::radar_event("decode_queued", key, serde_json::json!({"source":"MRMS", "bytes":gz.len()}));
    #[cfg(not(target_arch = "wasm32"))]
    let result = {
        let product = product.to_owned();
        let key = key.to_owned();
        crate::task::blocking(move || {
            crate::stats::radar_event("decode_started", &key, serde_json::json!({"source":"MRMS"}));
            decode_gz(&product, &gz, max_dim)
        }).await?
    };
    #[cfg(target_arch = "wasm32")]
    let result = {
        let request = postcard::to_allocvec(&(product, &gz, max_dim))?;
        match crate::wasm_worker::decode_mrms(request, key).await {
            Ok(wire) => postcard::from_bytes(&wire).map_err(Into::into),
            Err(crate::wasm_worker::Error::Unavailable) => decode_gz(product, &gz, max_dim),
            Err(error) => anyhow::bail!("{error}"),
        }
    };
    crate::stats::radar_event("decode_complete", key, serde_json::json!({"source":"MRMS", "ok":result.is_ok()}));
    result
}

fn decode_gz(
    product: &str,
    gz: &[u8],
    max_dim: Option<usize>,
) -> anyhow::Result<(MrmsField, Option<MrmsField>)> {
    anyhow::ensure!(
        max_dim != Some(0),
        "MRMS display dimension must be positive"
    );
    anyhow::ensure!(gz.len() <= MAX_COMPRESSED_BYTES, "MRMS compressed object exceeds byte limit");
    // Some GRIB packings panic; contain both decoding and preparation on every execution path.
    crate::task::guarded(|| {
        let raw = gunzip(gz, MAX_GRIB_BYTES)?;
        let mut field = decode_grib2(&raw)?;
        normalize_product_missing(product, &mut field);
        let display = prepare_display(product, &field, max_dim);
        Ok((field, display))
    })
    .unwrap_or_else(|_| anyhow::bail!("grib decode panicked for {product}"))
}

fn prepare_display(product: &str, field: &MrmsField, max_dim: Option<usize>) -> Option<MrmsField> {
    let max_dim = max_dim?;
    match descriptor_for_product(product).map(|descriptor| descriptor.value_kind) {
        Some(ValueKind::Categorical | ValueKind::Mask) =>
            (field.nx.max(field.ny) > max_dim).then(|| field.subsampled(max_dim)),
        _ => field.decimated_display(max_dim),
    }
}

/// Decode an MRMS worker request while preserving the native field for sampling and analysis.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub fn decode_worker(bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let (product, gz, max_dim): (&str, &[u8], Option<usize>) = postcard::from_bytes(&bytes)?;
    let decoded = decode_gz(product, gz, max_dim)?;
    postcard::to_allocvec(&decoded).map_err(Into::into)
}

/// Newest key seen per product, so refreshes can ask S3 only for what came after it.
static LAST_SEEN: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
    std::sync::Mutex::new(None);

/// Find the newest object key (list today's UTC folder, with a yesterday fallback).
///
/// A full day can hold hundreds of keys. For the live composite we first ask for only the
/// last ten minutes. After the first call we remember the newest key and pass it as `start-after`, which is
/// lexicographically ordered the same way the timestamps in the names are: the refresh listing
/// then contains only the handful of files written since. An empty result means nothing new, and
/// the remembered key is still the answer.
async fn latest_key(http: &reqwest::Client, product: &str) -> anyhow::Result<String> {
    let known = LAST_SEEN
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|m| m.get(product).cloned()));
    let listed = latest_key_at(product, chrono::Utc::now(), known, |url, current| async move {
        fetch_listing(http, &url, current.as_deref()).await
    }).await;
    let Ok(mut seen) = LAST_SEEN.lock() else { return listed; };
    let keys = seen.get_or_insert_with(Default::default);
    let current = keys.get(product);
    match listed {
        Ok(key) => {
            if let Some(current) = current.filter(|current| key_time(current) >= key_time(&key)) {
                return Ok(current.clone());
            }
            keys.insert(product.to_owned(), key.clone());
            Ok(key)
        }
        Err(error) => current.cloned().ok_or(error),
    }
}

async fn latest_key_at<F, Fut>(
    product: &str,
    now: chrono::DateTime<chrono::Utc>,
    known: Option<String>,
    mut fetch: F,
) -> anyhow::Result<String>
where
    F: FnMut(String, Option<String>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Option<String>>>,
{
    let today = now.date_naive();
    for day in [today, today.pred_opt().unwrap_or(today)] {
        let prefix = format!("{product}/{}/", day.format("%Y%m%d"));
        let listing = format!("{BUCKET}/?list-type=2&prefix={prefix}&max-keys=2000");
        if known.is_none() && product == REFLECTIVITY && day == today {
            // This is only a lexical lower bound, never a candidate for display. If the
            // feed is delayed or the naming changes, retain the full listing below.
            let cutoff = now - chrono::Duration::minutes(10);
            if cutoff.date_naive() == today {
                let name = product.trim_start_matches("CONUS/");
                let url = format!("{listing}&start-after={prefix}MRMS_{name}_{}", cutoff.format("%Y%m%d-%H%M"));
                if let Ok(Some(key)) = fetch(url, None).await {
                    if key.starts_with(&prefix) && key_time(&key).is_some() {
                        return Ok(key);
                    }
                }
            }
        }
        // `start-after` only helps within the folder the known key belongs to.
        let after = match &known {
            Some(k) if k.starts_with(&prefix) => format!("&start-after={k}"),
            _ => String::new(),
        };
        let url = format!("{listing}{after}");
        let current = known.as_ref().filter(|key| key.starts_with(&prefix));
        let Ok(result) = fetch(url, current.cloned()).await else {
            continue;
        };
        if let Some(key) = result.filter(|key| key.starts_with(&prefix) && key_time(key).is_some()) {
            if let Some(current) = known.filter(|current| key_time(current) > key_time(&key)) {
                return Ok(current);
            }
            return Ok(key);
        }
        // Nothing newer than what we already have.
        if !after.is_empty() {
            if let Some(k) = &known {
                return Ok(k.clone());
            }
        }
    }
    if let Some(key) = known {
        log::warn!("MRMS listing failed; reusing last known object {key}");
        return Ok(key);
    }
    anyhow::bail!("no MRMS objects found for today or yesterday")
}

async fn fetch_listing(
    http: &reqwest::Client,
    url: &str,
    current: Option<&str>,
) -> anyhow::Result<Option<String>> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(current) = current {
        let remembered = crate::net::validators::get(url);
        let response = crate::net::validators::apply(
            http.get(crate::net::fetch_url(url)).timeout(crate::net::FEED_TIMEOUT),
            url,
        )
        .send()
        .await?;
        if response.status() == reqwest::StatusCode::NOT_MODIFIED {
            if remembered.and_then(|entry| entry.tag).as_deref() == Some(current) {
                crate::stats::bump(crate::stats::Counter::NetNotModified);
                return Ok(Some(current.to_string()));
            }
        } else {
            return finish_listing(url, response, Some(current)).await;
        }
    }
    let response = http
        .get(crate::net::fetch_url(url))
        .timeout(crate::net::FEED_TIMEOUT)
        .send()
        .await?;
    finish_listing(url, response, current).await
}

async fn finish_listing(
    _url: &str,
    response: reqwest::Response,
    current: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let response = response.error_for_status()?;
    #[cfg(not(target_arch = "wasm32"))]
    let headers = response.headers().clone();
    let xml = response.text().await?;
    let result = listing_result(&xml, current);
    #[cfg(not(target_arch = "wasm32"))]
    crate::net::validators::remember_headers(_url, &headers, result.clone());
    Ok(result)
}

fn listing_result(xml: &str, current: Option<&str>) -> Option<String> {
    last_key(xml).or_else(|| current.map(str::to_string))
}

async fn latest_available_key(http: &reqwest::Client, product: &str) -> anyhow::Result<String> {
    match latest_key(http, product).await {
        Ok(key) => Ok(key),
        Err(error) => match crate::object_cache::latest_key("mrms", &format!("{product}/")).await {
            Some(key) => {
                log::warn!("MRMS listing failed; using cached object {key}: {error}");
                Ok(key)
            }
            None => Err(error),
        },
    }
}

fn gunzip(bytes: &[u8], limit: usize) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes).take(limit as u64 + 1).read_to_end(&mut out)?;
    anyhow::ensure!(out.len() <= limit, "MRMS expanded object exceeds byte limit");
    Ok(out)
}

/// Decode a single-message GRIB2 into a [`MrmsField`].
///
/// Shared with [`crate::nohrsc`]: NOHRSC's snowfall analysis is the same plate-carrée single
/// message with the same very-negative missing convention, so it decodes the same way.
// `pub` for the fuzz target only (fuzz/fuzz_targets/grib_decode.rs), which calls it without the
// production `catch_unwind` — hidden from the docs because it is not part of the API.
#[doc(hidden)]
pub fn decode_grib2(raw: &[u8]) -> anyhow::Result<MrmsField> {
    // Section 0 is 16 bytes: "GRIB", two reserved, discipline, edition, then the total message
    // length. A length that disagrees with what we hold means the message is truncated or forged,
    // and the decoder grinds through the whole claimed length looking for sections that are not
    // there — a 28-byte input took minutes (fuzz/fuzz_targets/grib_decode.rs).
    const SECTION_0_LEN: u64 = 16;
    if raw.len() < SECTION_0_LEN as usize || !raw.starts_with(b"GRIB") {
        anyhow::bail!("not a GRIB2 message");
    }
    let declared = u64::from_be_bytes(raw[8..16].try_into().unwrap_or_default());
    if declared < SECTION_0_LEN || declared > raw.len() as u64 {
        anyhow::bail!(
            "GRIB2 message claims {declared} bytes; {} are present",
            raw.len()
        );
    }
    let msg = read_message(raw, 0).ok_or_else(|| anyhow::anyhow!("no GRIB2 message"))?;
    let time = msg.forecast_date().map_err(|error| anyhow::anyhow!("GRIB valid time unavailable: {error:?}"))?;
    let shape = msg.grid_dimensions().map_err(|error| anyhow::anyhow!("GRIB grid dimensions unavailable: {error:?}"))?;
    let cells = checked_grid_cells(shape)?;
    let declared_cells = msg.sections().find_map(|section| match section {
        gribberish::sections::section::Section::GridDefinition(grid) => Some(grid.data_point_count()),
        _ => None,
    });
    anyhow::ensure!(declared_cells == Some(cells), "GRIB point count disagrees with grid dimensions");
    anyhow::ensure!(msg.data_point_count().is_ok_and(|points| points <= cells), "GRIB packed point count exceeds grid dimensions");
    for section in msg.sections() {
        if let gribberish::sections::section::Section::Bitmap(bitmap) = section {
            if bitmap.has_bitmap() {
                anyhow::ensure!(bitmap.raw_bitmap_data().len() == cells.div_ceil(8), "GRIB bitmap size disagrees with grid dimensions");
            }
        }
    }
    let dm = DataMessage::try_from(&msg).map_err(|e| anyhow::anyhow!("grib decode: {e:?}"))?;
    let (ny, nx) = dm.metadata.grid_shape;
    let (lat0, lon0) = dm.metadata.projector.latlng_start();
    let (lat1, lon1) = dm.metadata.projector.latlng_end();

    // MRMS encodes missing as -999 and no-coverage as -99; treat anything very negative as NaN.
    let mask = |&v: &f64| if v < -90.0 { f32::NAN } else { v as f32 };
    // 7000x3500 elements on the CONUS mosaics — worth the split. `map` is order-preserving in
    // rayon, so the output is identical to the serial version.
    #[cfg(not(target_arch = "wasm32"))]
    let values: Vec<f32> = {
        use rayon::prelude::*;
        dm.data.par_iter().map(mask).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let values: Vec<f32> = dm.data.iter().map(mask).collect();
    anyhow::ensure!(
        (ny, nx) == shape && values.len() == cells,
        "grid size {}x{} != {} values",
        nx,
        ny,
        values.len()
    );

    Ok(MrmsField {
        values,
        nx,
        ny,
        lon_west: wrap_lon(lon0.min(lon1)),
        lon_east: wrap_lon(lon0.max(lon1)),
        lat_north: lat0.max(lat1),
        lat_south: lat0.min(lat1),
        time,
    })
}

fn checked_grid_cells((ny, nx): (usize, usize)) -> anyhow::Result<usize> {
    nx.checked_mul(ny).filter(|cells| *cells > 0 && *cells <= MAX_GRID_CELLS)
        .ok_or_else(|| anyhow::anyhow!("GRIB grid dimensions exceed limit: {nx} × {ny}"))
}

/// Wrap a 0..360 longitude into −180..180.
fn wrap_lon(lon: f64) -> f64 {
    if lon > 180.0 {
        lon - 360.0
    } else {
        lon
    }
}

/// The last `<Key>` in an S3 list-objects-v2 XML response (ascending sort → newest last).
fn last_key(xml: &str) -> Option<String> {
    xml.rmatch_indices("<Key>").next().and_then(|(i, _)| {
        let rest = &xml[i + 5..];
        rest.find("</Key>").map(|e| rest[..e].to_string())
    })
}

fn listed_keys(xml: &str) -> Vec<String> {
    xml.split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</Key>").map(|(key, _)| key.to_owned()))
        .collect()
}

/// Read the advertised UTC timestamp from a public MRMS object key.
pub fn key_time(key: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let suffix = key.rsplit_once('_')?.1.strip_suffix(".grib2.gz")?;
    chrono::NaiveDateTime::parse_from_str(suffix, "%Y%m%d-%H%M%S")
        .ok()
        .map(|time| time.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cold_mrms_uses_recent_objects_then_falls_back_to_the_same_day() {
        let now = "2026-11-30T19:05:00Z".parse().unwrap();
        let prefix = format!("{REFLECTIVITY}/20261130/");
        let base = format!("{prefix}MRMS_MergedReflectivityQCComposite_00.50_20261130-");
        for recent in [true, false] {
            let time = if recent { "190236" } else { "175836" };
            let key = format!("{base}{time}.grib2.gz");
            let mut requests = Vec::new();
            let result = latest_key_at(REFLECTIVITY, now, None, |url, current| {
                assert!(current.is_none());
                let limited = url.contains("start-after=");
                requests.push(url);
                std::future::ready(Ok((recent || !limited).then(|| key.clone())))
            }).await.unwrap();
            assert_eq!(result, key);
            assert!(requests[0].ends_with(&format!("&start-after={base}1855")));
            assert_eq!(requests.len(), if recent { 1 } else { 2 });
            if !recent {
                assert!(requests[1].contains(&format!("prefix={prefix}")));
                assert!(!requests[1].contains("start-after="));
            }
        }
    }

    #[tokio::test]
    async fn current_day_listing_failure_keeps_the_freshest_known_mrms_key() {
        let yesterday = format!("{REFLECTIVITY}/20261129/MRMS_Reflectivity_20261129-235800.grib2.gz");
        let current = format!("{REFLECTIVITY}/20261130/MRMS_Reflectivity_20261130-000200.grib2.gz");
        let date = "2026-11-30T00:02:00Z".parse().unwrap();
        let listing = |url: String, _: Option<String>| {
            std::future::ready(if url.contains("/20261130/") {
                Err(anyhow::anyhow!("HTTP 503"))
            } else {
                Ok(Some(yesterday.clone()))
            })
        };
        assert_eq!(latest_key_at(REFLECTIVITY, date, Some(current.clone()), listing).await.unwrap(), current);
        assert_eq!(latest_key_at(REFLECTIVITY, date, None, listing).await.unwrap(), yesterday);
    }

    /// A message that declares more bytes than it carries used to send the decoder scanning for
    /// sections that were never there — minutes of CPU on 28 bytes (found by fuzzing).
    #[test]
    fn a_grib_message_that_lies_about_its_length_is_refused_immediately() {
        let mut raw = b"GRIB\0\0\0\x02".to_vec();
        raw.extend_from_slice(&1_000_000u64.to_be_bytes());
        raw.extend_from_slice(&[0u8; 8]);
        assert!(decode_grib2(&raw).is_err());
        // Neither is a buffer too short to hold section 0, or one that isn't GRIB at all.
        assert!(decode_grib2(b"GRIB").is_err());
        assert!(decode_grib2(&[0u8; 64]).is_err());
    }

    #[test]
    fn wrap_and_last_key() {
        assert!((wrap_lon(230.005) - -129.995).abs() < 1e-6);
        assert!((wrap_lon(-60.0) - -60.0).abs() < 1e-6);
        let xml =
            "<x><Key>a/20260717-000000.grib2.gz</Key><Key>a/20260717-000200.grib2.gz</Key></x>";
        assert_eq!(last_key(xml).unwrap(), "a/20260717-000200.grib2.gz");
        assert_eq!(
            listing_result("<ListBucketResult/>", Some("a/current.grib2.gz")).as_deref(),
            Some("a/current.grib2.gz")
        );
        assert_eq!(listing_result("<ListBucketResult/>", None), None);
    }

    #[test]
    fn history_listing_extracts_keys_in_order() {
        let xml = "<ListBucketResult><Contents><Key>p/20261015/a.grib2.gz</Key></Contents><Contents><Key>p/20261015/b.grib2.gz</Key></Contents></ListBucketResult>";
        assert_eq!(listed_keys(xml), ["p/20261015/a.grib2.gz", "p/20261015/b.grib2.gz"]);
        assert!(listed_keys("<ListBucketResult/>").is_empty());
        assert_eq!(key_time("p/MRMS_x_20261015-171258.grib2.gz")
            .unwrap().format("%Y-%m-%d %H:%M:%S").to_string(), "2026-10-15 17:12:58");
        assert!(key_time("p/unexpected.grib2.gz").is_none());
    }

    #[test]
    fn max_within_km_haversine_filters() {
        // 3×3 grid over a 2°×2° box centered near 35N; ~0.67° cells (~74 km lat).
        // Values: center cell high, a far corner higher — the corner is outside 30 km.
        let mut vals = vec![0.0f32; 9];
        vals[4] = 5.0; // center cell
        vals[0] = 9.0; // NW corner (far)
        let f = MrmsField {
            values: vals,
            nx: 3,
            ny: 3,
            lon_west: -98.0,
            lon_east: -96.0,
            lat_north: 36.0,
            lat_south: 34.0,
            time: chrono::Utc::now(),
        };
        // Query the center: only the center cell is within 30 km → 5.0, not the far 9.0 corner.
        assert_eq!(f.max_within_km(-97.0, 35.0, 30.0), 5.0);
        // A wide radius reaches the 9.0 corner.
        assert_eq!(f.max_within_km(-97.0, 35.0, 500.0), 9.0);
        // A point far from the grid sees nothing.
        assert_eq!(f.max_within_km(-80.0, 40.0, 20.0), 0.0);
    }

    /// 4×4 grid of 1° cells; each cell holds its own centre longitude, so the field is exactly
    /// linear and bilinear interpolation has an analytic answer everywhere.
    fn linear_field() -> MrmsField {
        let mut values = vec![0.0f32; 16];
        for j in 0..4 {
            for i in 0..4 {
                values[j * 4 + i] = -100.0 + i as f32 + 0.5;
            }
        }
        MrmsField {
            values,
            nx: 4,
            ny: 4,
            lon_west: -100.0,
            lon_east: -96.0,
            lat_north: 40.0,
            lat_south: 36.0,
            time: chrono::Utc::now(),
        }
    }

    #[test]
    fn sample_bilinear_is_exact_on_a_linear_field() {
        let f = linear_field();
        // On a cell centre, and halfway between two — both reproduce the underlying line.
        assert!((f.sample_bilinear(-98.5, 38.5).unwrap() - -98.5).abs() < 1e-4);
        assert!((f.sample_bilinear(-98.0, 38.0).unwrap() - -98.0).abs() < 1e-4);
        // Outside the box in either axis is None, not a clamped edge value.
        assert_eq!(f.sample_bilinear(-90.0, 38.0), None);
        assert_eq!(f.sample_bilinear(-98.0, 10.0), None);
    }

    #[test]
    fn sample_bilinear_renormalises_over_nan_corners() {
        let mut f = linear_field();
        // Midpoint of the four centres around (-98.0, 38.0): all corners weigh 0.25.
        f.values[5] = f32::NAN; // row 1, col 1 — one of the four; the other three carry the sample
        let v = f.sample_bilinear(-98.0, 38.0).unwrap();
        // Surviving corners are -97.5 (twice, at x=2) and -98.5 (once), weights 0.25 each.
        assert!((v - (-97.5 * 2.0 + -98.5) / 3.0).abs() < 1e-4, "got {v}");
        // Every corner gone → None, indistinguishable from off-grid, which is what callers want.
        for v in f.values.iter_mut() {
            *v = f32::NAN;
        }
        assert_eq!(f.sample_bilinear(-98.0, 38.0), None);
    }

    #[test]
    fn decimate_maxpools_to_fit() {
        // 4×4 grid, cap 2 → factor 2 → 2×2 grid, each cell = max of its 2×2 block.
        let f = MrmsField {
            values: (0..16).map(|i| i as f32).collect(),
            nx: 4,
            ny: 4,
            lon_west: -100.0,
            lon_east: -96.0,
            lat_north: 40.0,
            lat_south: 36.0,
            time: chrono::Utc::now(),
        };
        let d = f.clone().decimated(2);
        assert_eq!((d.nx, d.ny), (2, 2));
        // Top-left block {0,1,4,5} → max 5; bottom-right {10,11,14,15} → max 15.
        assert_eq!(d.values[0], 5.0);
        assert_eq!(d.values[3], 15.0);
        // Corners preserved (no reprojection).
        assert_eq!(d.lon_west, -100.0);
        // Already-small grids pass straight back with no copy: same allocation, same values.
        let ptr = f.values.as_ptr();
        let passthrough = f.decimated(8192);
        assert_eq!(passthrough.nx, 4);
        assert_eq!(passthrough.values.as_ptr(), ptr);
    }

    #[test]
    fn hail_swath_windows_map_to_published_products_and_fall_back_to_the_day() {
        assert_eq!(hail_swath(60), "CONUS/MESH_Max_60min_00.50");
        assert_eq!(hail_swath(360), "CONUS/MESH_Max_360min_00.50");
        // 720 is not published, so it lands on the 24-hour swath rather than a 404.
        assert_eq!(hail_swath(720), MESH_1440);
        assert_eq!(hail_swath(1440), MESH_1440);
    }

    #[test]
    fn rotation_windows_map_to_every_published_low_level_product() {
        for (minutes, suffix) in [
            (30, "30min"),
            (60, "60min"),
            (120, "120min"),
            (240, "240min"),
            (360, "360min"),
            (1440, "1440min"),
        ] {
            let product = rotation_track(minutes);
            assert!(product.contains(suffix), "{minutes}: {product}");
            assert_eq!(
                descriptor_for_product(product).map(|descriptor| descriptor.id),
                Some(ROTATION_DESCRIPTOR.id),
            );
        }
    }

    #[test]
    fn supported_products_have_unique_stable_descriptors() {
        let mut ids: Vec<_> = DESCRIPTORS
            .into_iter()
            .map(|descriptor| {
                let product = product_for_id(descriptor.id.0, 30, 60, 120).unwrap();
                assert_eq!(descriptor_for_product(product).unwrap().id, descriptor.id);
                descriptor.id.0
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), DESCRIPTORS.len());
    }

    #[test]
    fn regional_products_preserve_saved_catalog_indices() {
        assert_eq!(CATALOG[62].slug, "mrms-reflectivity-7-5-km");
        for (index, region) in ["ALASKA", "HAWAII", "GUAM", "CARIB"].iter().enumerate() {
            let entry = &CATALOG[63 + index];
            assert!(entry.product.starts_with(&format!("{region}/")));
            assert_eq!(product_for_id(entry.descriptor.id.0, 30, 60, 120), Some(entry.product));
        }
        for (offset, suffix) in [(0, "PrecipRate_00.00"), (4, "RadarOnly_QPE_01H_00.00")] {
            for (index, region) in ["ALASKA", "HAWAII", "GUAM", "CARIB"].iter().enumerate() {
                let entry = &CATALOG[67 + offset + index];
                assert_eq!(entry.product, format!("{region}/{suffix}"));
                assert_eq!(product_for_id(entry.descriptor.id.0, 30, 60, 120), Some(entry.product));
                assert_eq!(descriptor_for_product(entry.product).map(|descriptor| descriptor.id), Some(entry.descriptor.id));
            }
        }
    }

    #[test]
    fn constant_altitude_stack_has_ordered_unique_levels() {
        let levels: Vec<_> = CATALOG
            .iter()
            .filter_map(CatalogProduct::height_msl_km)
            .collect();
        assert_eq!(levels.len(), 20);
        assert_eq!(levels.first(), Some(&0.5));
        assert_eq!(levels.last(), Some(&7.5));
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn product_missing_values_do_not_reach_sampling() {
        let mut field = MrmsField {
            values: vec![-99.0, -3.0, -1.0, 0.0, 2.0],
            nx: 5,
            ny: 1,
            lon_west: 0.0,
            lon_east: 5.0,
            lat_north: 1.0,
            lat_south: 0.0,
            time: chrono::Utc::now(),
        };
        normalize_product_missing(QPE_01H, &mut field);
        assert!(field.values[..3].iter().all(|value| value.is_nan()));
        assert_eq!(&field.values[3..], &[0.0, 2.0]);

        let mut signed = field.clone();
        signed.values = vec![-20.0, 10.0];
        normalize_product_missing(AZSHEAR, &mut signed);
        assert_eq!(signed.values, [-20.0, 10.0]);
        normalize_product_missing(
            product_for_id("mrms.layer-reflectivity-low", 30, 60, 120).unwrap(),
            &mut signed,
        );
        assert_eq!(signed.values, [-20.0, 10.0]);
    }

    #[test]
    fn prepared_display_keeps_native_data_and_missing_blocks() {
        let mut field = linear_field();
        field.values = vec![
            f32::NAN,
            f32::NAN,
            2.0,
            8.0,
            f32::NAN,
            f32::NAN,
            5.0,
            6.0,
            -20.0,
            -10.0,
            4.0,
            3.0,
            -15.0,
            -12.0,
            2.0,
            1.0,
        ];
        let display = prepare_display(REFLECTIVITY, &field, Some(2)).unwrap();
        assert_eq!((display.nx, display.ny), (2, 2));
        assert!(display.values[0].is_nan());
        assert_eq!(&display.values[1..], &[8.0, -10.0, 4.0]);
        assert!(field.values[0].is_nan());
        assert!(field.values[4].is_nan());
        assert_eq!(field.values[8], -20.0);
        assert_eq!((field.nx, field.ny), (4, 4));
        assert!(prepare_display(REFLECTIVITY, &field, None).is_none());
        assert!(prepare_display(REFLECTIVITY, &field, Some(4)).is_none());
    }

    #[test]
    fn categorical_display_samples_original_categories() {
        let mut field = linear_field();
        field.values = vec![
            1.0, 9.0, 2.0, 8.0, 9.0, 9.0, 8.0, 8.0, 3.0, 7.0, 4.0, 6.0, 7.0, 7.0, 6.0, 6.0,
        ];
        let display = prepare_display(PRECIP_TYPE, &field, Some(2)).unwrap();
        assert_eq!(display.values, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(field.values.len(), 16);
        assert_eq!(display.time, field.time);
        assert!(display.lon_east < field.lon_east);
    }

    #[test]
    fn decoder_rejects_bad_gzip_grib_and_display_limits() {
        use std::io::Write;
        assert!(decode_gz(REFLECTIVITY, b"not gzip", None).is_err());
        assert!(decode_gz(REFLECTIVITY, b"", Some(0)).is_err());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(b"not a GRIB message").unwrap();
        assert!(decode_gz(REFLECTIVITY, &gz.finish().unwrap(), Some(2)).is_err());
    }

    #[test]
    fn radar_resource_limits_preserve_supported_grids_and_reject_expansion() {
        use std::io::Write;
        assert_eq!(checked_grid_cells((7000, 14000)).unwrap(), 98_000_000);
        assert!(checked_grid_cells((0, 7000)).is_err());
        assert!(checked_grid_cells((usize::MAX, 2)).is_err());
        assert!(checked_grid_cells((100_001, 1000)).is_err());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&[42; 64]).unwrap();
        let bytes = gz.finish().unwrap();
        assert_eq!(gunzip(&bytes, 64).unwrap(), [42; 64]);
        assert!(gunzip(&bytes, 63).is_err(), "compressed size cannot bypass the expanded bound");
    }

    #[test]
    fn decoder_rejects_inconsistent_point_counts_before_unpacking() {
        let fixture = include_bytes!("../tests/data/rap-shear-pair.grib2");
        let length = u64::from_be_bytes(fixture[8..16].try_into().unwrap()) as usize;
        let raw = &fixture[..length];
        let original = decode_grib2(raw).expect("unchanged real GRIB remains decodable");
        let cells = u32::try_from(original.nx * original.ny).unwrap();
        let mut grid_count = None;
        let mut packed_count = None;
        let mut offset = 16;
        while &raw[offset..offset + 4] != b"7777" {
            let section_length = u32::from_be_bytes(raw[offset..offset + 4].try_into().unwrap()) as usize;
            match raw[offset + 4] {
                3 if grid_count.is_none() => grid_count = Some(offset + 6),
                5 if packed_count.is_none() => packed_count = Some(offset + 5),
                _ => {}
            }
            offset += section_length;
        }
        for (position, expected) in [
            (grid_count.unwrap(), "GRIB point count disagrees with grid dimensions"),
            (packed_count.unwrap(), "GRIB packed point count exceeds grid dimensions"),
        ] {
            let mut malformed = raw.to_vec();
            // A small disagreement exercises the same pre-allocation rejection without risking
            // an enormous allocation if this regression is accidentally reintroduced.
            malformed[position..position + 4].copy_from_slice(&(cells + 1).to_be_bytes());
            let error = decode_grib2(&malformed).err().expect("inconsistent point count accepted");
            assert_eq!(error.to_string(), expected);
        }
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn worker_wire_preserves_nan_fields_and_rejects_invalid_requests() {
        let mut field = linear_field();
        field.values[0] = f32::NAN;
        let display = prepare_display(REFLECTIVITY, &field, Some(2));
        let wire = postcard::to_allocvec(&(field, display)).unwrap();
        let (field, display): (MrmsField, Option<MrmsField>) = postcard::from_bytes(&wire).unwrap();
        assert!(field.values[0].is_nan());
        assert_eq!(display.unwrap().nx, 2);
        let request =
            postcard::to_allocvec(&(REFLECTIVITY, Vec::<u8>::new(), Some(0usize))).unwrap();
        assert!(decode_worker(request).is_err());
        assert!(decode_worker(vec![255]).is_err());
    }
}
