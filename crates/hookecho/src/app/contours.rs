/// HRRR model field drawn as contour lines over the radar (surface `f00`). SB-CAPE / 0-3 km SRH
/// are fixed here — `// ponytail: not wired to the env suite's env_cape_ml / env_srh_km toggles.`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum ContourKind {
    #[default]
    Off,
    Mslp,
    T2m,
    Td2m,
    AnalysisT2m,
    AnalysisTd2m,
    AnalysisPressure,
    AnalysisThetaE,
    Cape,
    Srh,
    /// Significant Tornado Parameter (composite of several HRRR fields — see `wxdata::severe`).
    Stp,
    /// Supercell Composite Parameter.
    Scp,
    /// Energy-Helicity Index, 0-1 km.
    Ehi,
    /// 700–500 hPa lapse rate (°C/km).
    Lapse700500,
    /// 850–500 hPa lapse rate (°C/km).
    Lapse850500,
    /// Effective bulk wind difference (kt).
    EffShear,
    /// Effective storm-relative helicity (m²/s²).
    EffSrh,
    /// STP in its effective-layer form — the one SPC mesoanalysis draws.
    StpEff,
}

impl ContourKind {
    pub(crate) const ALL: [ContourKind; 18] = [
        ContourKind::Off,
        ContourKind::Mslp,
        ContourKind::T2m,
        ContourKind::Td2m,
        ContourKind::AnalysisT2m,
        ContourKind::AnalysisTd2m,
        ContourKind::AnalysisPressure,
        ContourKind::AnalysisThetaE,
        ContourKind::Cape,
        ContourKind::Srh,
        ContourKind::Stp,
        ContourKind::Scp,
        ContourKind::Ehi,
        ContourKind::Lapse700500,
        ContourKind::Lapse850500,
        ContourKind::EffShear,
        ContourKind::EffSrh,
        ContourKind::StpEff,
    ];

    pub(crate) fn analysis_field(self) -> Option<wxdata::rtma::SurfaceField> {
        Some(match self {
            Self::AnalysisT2m => wxdata::rtma::SurfaceField::Temperature2m,
            Self::AnalysisTd2m => wxdata::rtma::SurfaceField::Dewpoint2m,
            Self::AnalysisPressure => wxdata::rtma::SurfaceField::Pressure,
            _ => return None,
        })
    }

    pub(crate) fn is_analysis(self) -> bool {
        self.analysis_field().is_some() || self == Self::AnalysisThetaE
    }

    /// The composite parameters, which combine several GRIB fields instead of drawing one.
    pub(crate) fn severe(self) -> Option<wxdata::severe::SevereKind> {
        use wxdata::severe::SevereKind as S;
        Some(match self {
            ContourKind::Stp => S::Stp,
            ContourKind::Scp => S::Scp,
            ContourKind::Ehi => S::Ehi,
            ContourKind::Lapse700500 => S::Lapse700500,
            ContourKind::Lapse850500 => S::Lapse850500,
            ContourKind::EffShear => S::EffShear,
            ContourKind::EffSrh => S::EffSrh,
            ContourKind::StpEff => S::StpEff,
            _ => return None,
        })
    }

    /// Contour interval in display units (composites only; single fields carry theirs in `params`).
    pub(crate) fn severe_interval(self) -> f32 {
        match self {
            ContourKind::Stp | ContourKind::StpEff => 0.5,
            ContourKind::Scp => 2.0,
            // °C/km: 0.5 resolves the 7-8 °C/km band steep-lapse-rate plumes live in.
            ContourKind::Lapse700500 | ContourKind::Lapse850500 => 0.5,
            ContourKind::EffShear => 10.0, // kt
            ContourKind::EffSrh => 100.0,  // m²/s²
            _ => 1.0,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            ContourKind::Off => "Off",
            ContourKind::Mslp => "MSLP",
            ContourKind::T2m => "2 m temp",
            ContourKind::Td2m => "2 m dewpoint",
            ContourKind::AnalysisT2m => "Analysis 2 m temp",
            ContourKind::AnalysisTd2m => "Analysis 2 m dewpoint",
            ContourKind::AnalysisPressure => "Analysis surface pressure",
            ContourKind::AnalysisThetaE => "Analysis 2 m θe",
            ContourKind::Cape => "SB-CAPE",
            ContourKind::Srh => "0-3 km SRH",
            ContourKind::Stp => "STP (fixed)",
            ContourKind::Scp => "SCP",
            ContourKind::Ehi => "EHI 0-1 km",
            ContourKind::Lapse700500 => "700-500 lapse",
            ContourKind::Lapse850500 => "850-500 lapse",
            ContourKind::EffShear => "Eff. bulk shear",
            ContourKind::EffSrh => "Eff. SRH",
            ContourKind::StpEff => "STP (effective)",
        }
    }

    /// Parse a headless CLI token (`mslp|t2m|td2m|cape|srh`) into a kind.
    pub(crate) fn from_token(s: &str) -> Option<ContourKind> {
        Some(match s {
            "mslp" => ContourKind::Mslp,
            "t2m" => ContourKind::T2m,
            "td2m" => ContourKind::Td2m,
            "analysis-t2m" => ContourKind::AnalysisT2m,
            "analysis-td2m" => ContourKind::AnalysisTd2m,
            "analysis-pressure" => ContourKind::AnalysisPressure,
            "analysis-thetae" => ContourKind::AnalysisThetaE,
            "cape" => ContourKind::Cape,
            "srh" => ContourKind::Srh,
            "stp" => ContourKind::Stp,
            "scp" => ContourKind::Scp,
            "ehi" => ContourKind::Ehi,
            "lapse700" => ContourKind::Lapse700500,
            "lapse850" => ContourKind::Lapse850500,
            "ebwd" => ContourKind::EffShear,
            "esrh" => ContourKind::EffSrh,
            "stpeff" => ContourKind::StpEff,
            _ => return None,
        })
    }

    /// GRIB `(var, level, contour interval)` in display units, or `None` for `Off`.
    pub(crate) fn params(self) -> Option<(&'static str, &'static str, f32)> {
        match self {
            ContourKind::Off | ContourKind::AnalysisT2m | ContourKind::AnalysisTd2m | ContourKind::AnalysisPressure | ContourKind::AnalysisThetaE => None,
            ContourKind::Mslp => Some(("MSLMA", "mean sea level", 2.0)), // hPa
            ContourKind::T2m => Some(("TMP", "2 m above ground", 5.0)),  // °F
            ContourKind::Td2m => Some(("DPT", "2 m above ground", 5.0)), // °F
            ContourKind::Cape => Some(("CAPE", "surface", 500.0)),       // J/kg
            ContourKind::Srh => Some(("HLCY", "3000-0 m above ground", 100.0)), // m²/s²
            // Composites are built from several fields — see `severe()` / `severe_interval()`.
            ContourKind::Stp
            | ContourKind::Scp
            | ContourKind::Ehi
            | ContourKind::Lapse700500
            | ContourKind::Lapse850500
            | ContourKind::EffShear
            | ContourKind::EffSrh
            | ContourKind::StpEff => None,
        }
    }

    pub(crate) fn interval(self, temp_unit: crate::settings::TempUnit) -> f32 {
        match (self, temp_unit) {
            (ContourKind::T2m | ContourKind::Td2m | ContourKind::AnalysisT2m | ContourKind::AnalysisTd2m, crate::settings::TempUnit::Celsius) => 2.0,
            (ContourKind::AnalysisT2m | ContourKind::AnalysisTd2m, _) => 5.0,
            (ContourKind::AnalysisPressure, _) => 2.0,
            (ContourKind::AnalysisThetaE, _) => 5.0,
            _ => self.params().map_or_else(|| self.severe_interval(), |(_, _, interval)| interval),
        }
    }

    /// Convert a raw GRIB value to the display unit the interval is expressed in.
    pub(crate) fn to_display(self, raw: f32, temp_unit: crate::settings::TempUnit) -> f32 {
        match self {
            ContourKind::Mslp | ContourKind::AnalysisPressure => raw / 100.0, // Pa → hPa
            ContourKind::T2m | ContourKind::Td2m | ContourKind::AnalysisT2m | ContourKind::AnalysisTd2m => temp_unit.from_c(raw - 273.15), // K → selected unit
            _ => raw, // CAPE / SRH as-is
        }
    }

    pub(super) fn unit(self, temp_unit: crate::settings::TempUnit) -> Option<&'static str> {
        match self {
            ContourKind::AnalysisPressure => Some("hPa"),
            ContourKind::AnalysisThetaE => Some("K"),
            ContourKind::T2m | ContourKind::Td2m | ContourKind::AnalysisT2m | ContourKind::AnalysisTd2m => Some(temp_unit.label()),
            _ => None,
        }
    }

    pub(super) fn display_label(self, temp_unit: crate::settings::TempUnit) -> String {
        match self.unit(temp_unit) {
            Some(unit) => format!("{} {unit}", self.label()),
            None => self.label().into(),
        }
    }

    pub(super) fn color(self) -> egui::Color32 {
        match self {
            ContourKind::Mslp | ContourKind::AnalysisPressure => egui::Color32::from_rgb(235, 235, 235),
            ContourKind::T2m | ContourKind::AnalysisT2m => egui::Color32::from_rgb(240, 120, 60),
            ContourKind::Td2m | ContourKind::AnalysisTd2m => egui::Color32::from_rgb(90, 200, 120),
            ContourKind::AnalysisThetaE => egui::Color32::from_rgb(130, 225, 205),
            ContourKind::Cape => egui::Color32::from_rgb(240, 160, 40),
            ContourKind::Srh => egui::Color32::from_rgb(190, 110, 230),
            ContourKind::Stp => egui::Color32::from_rgb(230, 60, 90),
            ContourKind::Scp => egui::Color32::from_rgb(250, 120, 50),
            ContourKind::Ehi => egui::Color32::from_rgb(150, 110, 235),
            ContourKind::Lapse700500 => egui::Color32::from_rgb(240, 200, 90),
            ContourKind::Lapse850500 => egui::Color32::from_rgb(210, 170, 70),
            ContourKind::EffShear => egui::Color32::from_rgb(120, 190, 250),
            ContourKind::EffSrh => egui::Color32::from_rgb(200, 130, 240),
            ContourKind::StpEff => egui::Color32::from_rgb(250, 70, 110),
            ContourKind::Off => egui::Color32::WHITE,
        }
    }
}
