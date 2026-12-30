//! GRLevelX `.pal` color tables and LUT baking.
//!
//! A [`ColorTable`] is parsed from a GRLevelX `.pal` v2 file (`Product/Units/Scale/Offset/
//! Step`, `Color:/Color4:/SolidColor[4]:/RF:/ND:`, `;` comments). [`bake_lut`] turns a table
//! into a 256-entry RGBA LUT the radar shader indexes by the sweep's `u8`: index 0 =
//! transparent (below floor / below threshold), 1 = range-folded (`RF` color), 2..=255 = the
//! value band. The legend (`ui::legend`) samples the SAME table, so map and legend agree.
//!
//! The built-in tables live as real `.pal` files in `data/colortables/` and go through
//! the exact same parser, so there is one color-table code path. User files replace them via
//! the Palettes settings tab (U3).

use std::sync::LazyLock;
use wxdata::level2::Moment;

const FOLD_ALPHA: u8 = 179; // ~0.70
const DEFAULT_RF: [u8; 3] = [128, 128, 128];

/// One color stop, values already converted to the moment's INTERNAL units (see
/// [`parse_pal`] — `Scale`/`Offset` are applied at parse time so downstream is unit-agnostic).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PalStop {
    /// Lowest physical value (internal units) this stop covers.
    pub value: f32,
    /// Primary color (sRGB, alpha 255 unless the file gave one).
    pub rgba: [u8; 4],
    /// Second color for a two-color `Color:` line: a hard break reached at the next stop.
    pub end: Option<[u8; 4]>,
    /// `SolidColor` line: flat fill across the band, no interpolation.
    pub solid: bool,
}

/// A parsed GRLevelX color table.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorTable {
    pub product: Option<String>,
    pub units: Option<String>,
    /// Legend tick spacing (internal units), if the file declared `Step:`.
    pub step: Option<f32>,
    /// Range-fold color (`RF:` line) — LUT index 1.
    pub rf: [u8; 3],
    /// Stops sorted ascending by value.
    pub stops: Vec<PalStop>,
}

impl ColorTable {
    /// Color for a physical value (internal units), or `None` below the lowest stop.
    ///
    /// GR semantics: the lowest stop is the display floor. `SolidColor` stops are flat; a
    /// plain `Color:` stop interpolates toward its second color (hard break) or the next
    /// stop's color across the band. Above the top stop clamps to the top color.
    pub fn sample(&self, v: f32) -> Option<[u8; 4]> {
        if self.stops.is_empty() || v < self.stops[0].value {
            return None;
        }
        // Last stop whose value is <= v.
        let idx = self.stops.partition_point(|s| s.value <= v) - 1;
        let s = &self.stops[idx];
        if s.solid {
            return Some(s.rgba);
        }
        // A second color describes the ramp to the next stop. The last stop
        // has no such interval, so its primary color applies from here on.
        let Some(next) = self.stops.get(idx + 1) else {
            return Some(s.rgba);
        };
        let span = (next.value - s.value).max(f32::EPSILON);
        let t = ((v - s.value) / span).clamp(0.0, 1.0);
        Some(lerp_rgba(s.rgba, s.end.unwrap_or(next.rgba), t))
    }
}

/// Bake a 256×1 RGBA LUT (row-major, 4 bytes/entry) for `table` over the data `range`.
///
/// `range` is the moment's fixed `value_range` (data quantization is set at bin time); each
/// raw index 2..=255 maps linearly into it, then through `table.sample`. `threshold`
/// (internal units) forces sub-cutoff entries transparent. Index 0 stays transparent, index
/// 1 is the range-fold color.
pub fn bake_lut(table: &ColorTable, range: (f32, f32), threshold: Option<f32>) -> [u8; 1024] {
    bake_lut_width(table, range, threshold, 256).try_into().expect("256 RGBA colors")
}

pub fn bake_lut_width(table: &ColorTable, range: (f32, f32), threshold: Option<f32>, width: usize) -> Vec<u8> {
    let width = width.clamp(4, 4096);
    let (vmin, vmax) = range;
    let span = (vmax - vmin).max(f32::EPSILON);
    let cutoff = threshold.unwrap_or(f32::NEG_INFINITY);

    let mut lut = vec![0u8; width * 4];
    lut[4..8].copy_from_slice(&[table.rf[0], table.rf[1], table.rf[2], FOLD_ALPHA]);
    for raw in 2..width {
        let t = (raw as f32 - 2.0) / (width - 3) as f32;
        let value = vmin + t * span;
        let Some(mut rgba) = table.sample(value) else {
            continue;
        }; // below floor -> transparent
        // Preserve the author's alpha. The pane or field applies user opacity once.
        if value < cutoff {
            rgba[3] = 0;
        }
        let base = raw * 4;
        lut[base..base + 4].copy_from_slice(&rgba);
    }
    lut
}

/// Serialize a color table back to GRLevelX `.pal` text (identity scale/offset — values are
/// already internal units). Round-trips through [`parse_pal`] for the editor's Save.
pub fn to_pal_string(t: &ColorTable) -> String {
    let mut out = String::new();
    if let Some(p) = &t.product {
        out.push_str(&format!("Product: {p}\n"));
    }
    if let Some(u) = &t.units {
        out.push_str(&format!("Units: {u}\n"));
    }
    if let Some(s) = t.step {
        out.push_str(&format!("Step: {s}\n"));
    }
    out.push_str(&format!("RF: {} {} {}\n", t.rf[0], t.rf[1], t.rf[2]));
    let rgba = |c: [u8; 4], alpha: bool| {
        if alpha { format!("{} {} {} {}", c[0], c[1], c[2], c[3]) }
        else { format!("{} {} {}", c[0], c[1], c[2]) }
    };
    for s in &t.stops {
        let alpha = s.rgba[3] != 255 || s.end.is_some_and(|c| c[3] != 255);
        let suffix = if alpha { "4" } else { "" };
        if s.solid {
            out.push_str(&format!("SolidColor{suffix}: {} {}\n", s.value, rgba(s.rgba, alpha)));
        } else if let Some(end) = s.end {
            out.push_str(&format!("Color{suffix}: {} {} {}\n", s.value, rgba(s.rgba, alpha), rgba(end, alpha)));
        } else {
            out.push_str(&format!("Color{suffix}: {} {}\n", s.value, rgba(s.rgba, alpha)));
        }
    }
    out
}

fn lerp_rgba(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
}

/// Parse a GRLevelX `.pal` v2 file. Lenient: `;` comments, whitespace/comma-separated
/// tokens, case-insensitive keys; malformed lines are warned and skipped. Errors only if the
/// result has zero stops.
///
/// `Scale`/`Offset` are applied here so every downstream value is in the moment's internal
/// units. GRLevelX convention: the *data* value is mapped through `data * scale + offset`
/// before lookup, so a file threshold converts to internal units via
/// `internal = (file - offset) / scale` (e.g. a velocity table authored in knots carries
/// `Scale: 1.9426` and its stops divide back to m/s).
pub fn parse_pal(text: &str) -> anyhow::Result<ColorTable> {
    let mut product = None;
    let mut units = None;
    let mut step: Option<f32> = None;
    let mut scale = 1.0f32;
    let mut offset = 0.0f32;
    let mut rf = DEFAULT_RF;
    let mut stops: Vec<PalStop> = Vec::new();

    for (lineno, raw_line) in text.lines().enumerate() {
        let line = raw_line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        // Some authors omit the space after the colon (e.g. Viper HD's "product:BR").
        let mut toks = line.split([' ', '\t', ',', ':']).filter(|t| !t.is_empty());
        let Some(key) = toks.next() else { continue };
        let key = key.to_ascii_lowercase();
        let rest: Vec<&str> = toks.collect();
        let nums = |slice: &[&str]| -> Vec<f32> {
            slice.iter().filter_map(|t| t.parse::<f32>().ok()).collect()
        };
        let byte = |f: f32| f.round().clamp(0.0, 255.0) as u8;
        let warn =
            |what: &str| log::warn!(".pal line {}: malformed {} — {:?}", lineno + 1, what, line);

        match key.as_str() {
            "product" => product = Some(rest.join(" ")),
            "units" => units = Some(rest.join(" ")),
            "scale" => {
                if let Some(&v) = nums(&rest).first() {
                    scale = v;
                }
            }
            "offset" => {
                if let Some(&v) = nums(&rest).first() {
                    offset = v;
                }
            }
            "step" => step = nums(&rest).first().copied(),
            "rf" => {
                let n = nums(&rest);
                if n.len() >= 3 {
                    rf = [byte(n[0]), byte(n[1]), byte(n[2])];
                } else {
                    warn("RF");
                }
            }
            "nd" => { /* no-data: index 0 stays transparent; parsed and ignored */ }
            "color" | "solidcolor" | "color4" | "solidcolor4" => {
                let solid = key.starts_with("solid");
                let has_alpha = key.ends_with('4');
                let n = nums(&rest);
                let cw = if has_alpha { 4 } else { 3 }; // color width
                if n.len() < 1 + cw {
                    warn("color");
                    continue;
                }
                let value = n[0];
                let read = |off: usize| -> Option<[u8; 4]> {
                    if n.len() < off + cw {
                        return None;
                    }
                    Some(if has_alpha {
                        [
                            byte(n[off]),
                            byte(n[off + 1]),
                            byte(n[off + 2]),
                            byte(n[off + 3]),
                        ]
                    } else {
                        [byte(n[off]), byte(n[off + 1]), byte(n[off + 2]), 255]
                    })
                };
                let rgba = read(1).unwrap();
                let end = if solid { None } else { read(1 + cw) };
                stops.push(PalStop {
                    value,
                    rgba,
                    end,
                    solid,
                });
            }
            _ => { /* unknown key (incl. v3-only) ignored */ }
        }
    }

    if stops.is_empty() {
        anyhow::bail!(
            "no color stops: this file has no Color/SolidColor lines the .pal parser recognizes"
        );
    }
    // Apply Scale/Offset, then sort ascending (files are often authored high-to-low).
    if scale == 0.0 {
        scale = 1.0; // lenient: a zero Scale would divide by zero
    }
    for s in &mut stops {
        s.value = (s.value - offset) / scale;
    }
    stops.sort_by(|a, b| a.value.total_cmp(&b.value));
    let step = step.map(|s| (s / scale).abs());

    Ok(ColorTable {
        product,
        units,
        step,
        rf,
        stops,
    })
}

// --- Built-in defaults: real .pal files parsed through the one code path above ---

pub const CLASSIC_GRLEVELX: &str = "Classic GRLevelX";
pub(crate) const CLASSIC_ZDR: &str = "Classic ZDR";

/// Named defaults can also be selected explicitly in a pane, saved settings or snapshot URL.
pub(crate) fn named_default(moment: Moment) -> Option<&'static str> {
    match moment {
        Moment::Reflectivity => Some("Ben's BR"),
        Moment::Velocity => Some("SamBV"),
        Moment::CorrelationCoefficient => Some("Russian CC"),
        Moment::DifferentialReflectivity => Some("WDT CU ZDR"),
        _ => None,
    }
}

pub fn default_name(moment: Moment, theme: crate::settings::Theme) -> &'static str {
    if crate::theme::is_high_contrast(theme) && crate::theme::high_contrast_alt_name(moment).is_some() {
        "Default"
    } else {
        named_default(moment).unwrap_or("Default")
    }
}

const BUILTIN_SRC: [(&str, &str); Moment::ALL.len()] = [
    ("REF", include_str!("../data/colortables/wxtools/reflectivity-bens-br.pal")),
    ("VEL", include_str!("../data/colortables/wxtools/velocity-sambv.pal")),
    ("SW", include_str!("../data/colortables/SW.pal")),
    ("ZDR", include_str!("../data/colortables/wxtools/zdr-wdt-cu-zdr.pal")),
    ("PHI", include_str!("../data/colortables/PHI.pal")),
    ("KDP", include_str!("../data/colortables/KDP.pal")),
    ("CC", include_str!("../data/colortables/wxtools/cc-russian-cc.pal")),
];

static BUILTINS: LazyLock<[ColorTable; Moment::ALL.len()]> = LazyLock::new(|| {
    BUILTIN_SRC
        .map(|(name, src)| parse_pal(src).unwrap_or_else(|e| panic!("built-in {name}.pal: {e}")))
});

/// Names are scoped to the product: several WxTools authors use the same name
/// for different tables. Dual-pol defaults lead the Most loved lists, so
/// their alternatives start with the second-ranked table.
fn presets(moment: Moment) -> &'static [(&'static str, &'static str)] {
    match moment {
        Moment::Reflectivity => &[
            ("Colorblind-safe (viridis)", include_str!("../data/colortables/REF-CVD.pal")),
            ("High contrast (reflectivity)", include_str!("../data/colortables/REF-HC.pal")),
            (
                CLASSIC_GRLEVELX,
                include_str!("../data/colortables/wxtools/reflectivity-classic-grlevelx.pal"),
            ),
            ("RadarScope", include_str!("../data/colortables/wxtools/reflectivity-radarscope.pal")),
            ("SparkRadar", include_str!("../data/colortables/wxtools/reflectivity-sparkradar.pal")),
            ("DOW", include_str!("../data/colortables/wxtools/reflectivity-dow.pal")),
            ("Apoc's BR", include_str!("../data/colortables/wxtools/reflectivity-apocs-br.pal")),
            ("GR2Analyst", include_str!("../data/colortables/wxtools/reflectivity-gr2analyst.pal")),
            ("Viper HD", include_str!("../data/colortables/wxtools/reflectivity-viper-hd.pal")),
            ("Custom Baron", include_str!("../data/colortables/wxtools/reflectivity-custom-baron.pal")),
            ("RadarOmega", include_str!("../data/colortables/REF.pal")),
            ("AgustBr", include_str!("../data/colortables/wxtools/reflectivity-agustbrv1.pal")),
        ],
        Moment::Velocity => &[
            ("Colorblind-safe (blue/orange)", include_str!("../data/colortables/VEL-CVD.pal")),
            ("High contrast (velocity)", include_str!("../data/colortables/VEL-HC.pal")),
            ("ALPHA-Velo", include_str!("../data/colortables/VEL.pal")),
            ("KWTV News 9", include_str!("../data/colortables/wxtools/velocity-kwtv-news-9-bv.pal")),
            ("VORTEX", include_str!("../data/colortables/wxtools/velocity-vortex.pal")),
            (
                "Baron Max Velocity",
                include_str!("../data/colortables/wxtools/velocity-baron-max-velocity.pal"),
            ),
            (
                "SRRadarLoopsSRV",
                include_str!("../data/colortables/wxtools/velocity-srradarloopssrv.pal"),
            ),
            ("SatSquatch", include_str!("../data/colortables/wxtools/velocity-satsquatch.pal")),
            (
                "Russian Velocity",
                include_str!("../data/colortables/wxtools/velocity-russian-velocity.pal"),
            ),
            ("RadarOmega BV", include_str!("../data/colortables/wxtools/velocity-radaromega-bv.pal")),
            ("NWS BV", include_str!("../data/colortables/wxtools/velocity-nws-bv.pal")),
            ("NWS Birmingham", include_str!("../data/colortables/wxtools/velocity-nws-birmingham.pal")),
        ],
        Moment::CorrelationCoefficient => &[
            ("NWS St. Louis CC", include_str!("../data/colortables/RHO.pal")),
            ("AWIPS RHO CC", include_str!("../data/colortables/wxtools/cc-awips-rho-cc.pal")),
            ("WKRN Nashville", include_str!("../data/colortables/wxtools/cc-wkrn-nashville.pal")),
            ("tiv2guy", include_str!("../data/colortables/wxtools/cc-tiv2guy.pal")),
            ("Thomas Kauzlarich", include_str!("../data/colortables/wxtools/cc-thomas-kauzlarich.pal")),
            (
                "Stony Brook University",
                include_str!("../data/colortables/wxtools/cc-stony-brook-university.pal"),
            ),
            ("Rose", include_str!("../data/colortables/wxtools/cc-rose.pal")),
            ("RWB", include_str!("../data/colortables/wxtools/cc-rwb.pal")),
            ("Pink", include_str!("../data/colortables/wxtools/cc-pink.pal")),
        ],
        Moment::DifferentialReflectivity => &[
            ("ROC ZDR MOD", include_str!("../data/colortables/wxtools/zdr-roc-zdr-mod.pal")),
            ("CustomZDR", include_str!("../data/colortables/wxtools/zdr-customzdr.pal")),
            ("CMRmap", include_str!("../data/colortables/wxtools/zdr-cmrmap.pal")),
            ("samZDR", include_str!("../data/colortables/wxtools/zdr-samzdr.pal")),
            ("Russian", include_str!("../data/colortables/wxtools/zdr-russian.pal")),
            ("GR2Analyst", include_str!("../data/colortables/wxtools/zdr-gr2analyst.pal")),
            (
                "Stony Brook University",
                include_str!("../data/colortables/wxtools/zdr-stony-brook-university.pal"),
            ),
            ("NWS Omaha", include_str!("../data/colortables/wxtools/zdr-nws-omaha.pal")),
            ("NWS Grand Rapids", include_str!("../data/colortables/wxtools/zdr-nws-grand-rapids.pal")),
            (CLASSIC_ZDR, include_str!("../data/colortables/ZDR.pal")),
        ],
        _ => &[],
    }
}

/// The `settings.palettes` value that selects built-in alternate `name`.
pub const BUILTIN_PREFIX: &str = "builtin:";

/// A "path" that is really the file's own content. The browser has nowhere to put an imported
/// `.pal`, so `Settings::palette_paths` inlines it behind this and the loader parses it directly.
/// The marker is a prefix no real path starts with, same trick as [`BUILTIN_PREFIX`].
pub const INLINE_PREFIX: &str = "inline:";

// Each @@ record contains a product code, a tab, a stable name, then a .pal body.
// Index once and parse only requested tables, just like the original presets.
#[cfg(target_arch = "wasm32")]
include!(concat!(env!("OUT_DIR"), "/palette_catalog.rs"));

type Preset = (&'static str, &'static str);

static CATALOG: LazyLock<std::collections::BTreeMap<&'static str, Vec<Preset>>> = LazyLock::new(|| {
    #[cfg(target_arch = "wasm32")]
    static PACK: LazyLock<String> = LazyLock::new(radar_palette_catalog);
    #[cfg(target_arch = "wasm32")]
    let pack = PACK.as_str();
    #[cfg(not(target_arch = "wasm32"))]
    let pack = include_str!("../data/colortables/wxtools/catalog.txt");

    let mut products = std::collections::BTreeMap::new();
    for entry in pack.split("@@ ").skip(1) {
        let (header, body) = entry.split_once('\n').expect("palette header");
        let (code, name) = header.trim_end().split_once('\t').expect("palette name");
        products.entry(code).or_insert_with(Vec::new).push((name, body));
    }
    products
});

fn catalog(code: &str) -> &'static [Preset] {
    CATALOG.get(code).map_or(&[], Vec::as_slice)
}

fn alternatives(moment: Moment) -> impl Iterator<Item = Preset> {
    presets(moment).iter().chain(catalog(moment.short_name())).copied()
}

pub(crate) struct LayerPalette {
    pub name: &'static str,
    pub source: &'static str,
    pub table: ColorTable,
}

pub(crate) fn layer_palettes(code: &str) -> &'static [LayerPalette] {
    static LAYERS: LazyLock<[Vec<LayerPalette>; 5]> = LazyLock::new(|| {
        LAYER_CODES.map(|key| catalog(key).iter().filter_map(|&(name, source)| {
            Some(LayerPalette { name, source, table: parse_pal(source).ok()? })
        }).collect())
    });
    LAYER_CODES.iter().position(|&key| key == code).map_or(&[], |i| LAYERS[i].as_slice())
}

pub(crate) const LAYER_CODES: [&str; 5] = ["MEHS", "ET", "VIL", "NROT", "PTDS"];

pub(crate) fn layer_code(layer: crate::render::FieldLayer) -> Option<&'static str> {
    use crate::render::FieldLayer as FL;
    match layer {
        FL::Vil | FL::VilLocal | FL::MrmsVil => Some("VIL"),
        FL::Mesh | FL::HailMehs | FL::HailSwath => Some("MEHS"),
        FL::EchoTops | FL::EtopLocal | FL::MrmsEchoTop18 => Some("ET"),
        FL::MrmsCatalog(i) if wxdata::mrms::CATALOG.get(i as usize)?.descriptor.palette_key == "echo-tops" => Some("ET"),
        // Azimuthal shear and a debris marker are not NROT or PTDS grids.
        _ => None,
    }
}

pub(crate) fn layer_selection<'a>(settings: &'a crate::settings::Settings, code: &str) -> Option<&'a str> {
    settings.palettes.get(code)?.strip_prefix(BUILTIN_PREFIX)
}

/// Both the grid and its legend use the same native index range. Echo-top
/// tables parse into km, while the local and Level III ramps encode kft.
pub(crate) fn layer_palette(
    layer: crate::render::FieldLayer, settings: &crate::settings::Settings,
) -> Option<(&'static LayerPalette, (f32, f32))> {
    use crate::render::field_ramps::{ramp_for, FieldScale};
    let code = layer_code(layer)?;
    let name = layer_selection(settings, code)?;
    let palette = layer_palettes(code).iter().find(|p| p.name == name)?;
    let ramp = ramp_for(layer)?;
    let FieldScale::Ramp { lo, hi, .. } = ramp.scale else { return None };
    let factor = if ramp.units == "kft" { 3.281 } else { 1.0 };
    Some((palette, (lo / factor, hi / factor)))
}

/// Names of the built-in alternates offered for `moment`, in menu order.
pub fn alt_names(moment: Moment) -> impl Iterator<Item = &'static str> {
    alternatives(moment).map(|(name, _)| name)
}

/// Show the theme default first. Keep the regular colors selectable in high contrast.
pub fn palette_names(moment: Moment, theme: crate::settings::Theme) -> impl Iterator<Item = &'static str> {
    let default = default_name(moment, theme);
    let regular = named_default(moment).filter(|&name| name != default);
    std::iter::once(default).chain(alt_names(moment)).chain(regular)
}

/// Resolve a named built-in table, including explicitly saved defaults.
pub fn builtin_alt(moment: Moment, name: &str) -> Option<ColorTable> {
    if named_default(moment) == Some(name) {
        return Some(default_table(moment).clone());
    }
    let (_, src) = alternatives(moment).find(|(n, _)| *n == name)?;
    parse_pal(src).ok()
}

/// The built-in default table for `moment`.
pub fn default_table(moment: Moment) -> &'static ColorTable {
    &BUILTINS[moment.index()]
}

/// High-contrast-aware table selection: when `theme` is `HighContrast` and the user has not
/// chosen a custom palette for `moment`, return the high-contrast alternate (if one exists);
/// otherwise return the active table. Driven from `crate::theme::high_contrast_alt_name` so
/// `theme.rs` remains the single source of which moments have a high-contrast ramp.
pub fn effective_table(
    palettes: &Palettes,
    moment: Moment,
    theme: crate::settings::Theme,
) -> ColorTable {
    if crate::theme::is_high_contrast(theme) && !palettes.explicit[moment.index()] {
        if let Some(name) = crate::theme::high_contrast_alt_name(moment) {
            if let Some(hc) = builtin_alt(moment, name) {
                return hc;
            }
        }
    }
    palettes.table(moment).clone()
}

/// App-owned color-table registry: one active table per moment, plus per-moment load errors.
///
/// `gen` bumps on every reload so the render sync can detect a table change and re-bake LUTs.
pub struct Palettes {
    pub tables: [ColorTable; Moment::ALL.len()],
    pub errors: [Option<String>; Moment::ALL.len()],
    // A saved palette can match today's default and still be a deliberate choice.
    explicit: [bool; Moment::ALL.len()],
    pub gen: u64,
}

impl Default for Palettes {
    fn default() -> Self {
        Self {
            tables: BUILTINS.clone(),
            errors: [const { None }; Moment::ALL.len()],
            explicit: [false; Moment::ALL.len()],
            gen: 0,
        }
    }
}

impl Palettes {
    /// Table for `moment` (the loaded custom table or the built-in default).
    pub fn table(&self, moment: Moment) -> &ColorTable {
        &self.tables[moment.index()]
    }

    /// Reload each moment's table from `paths` (`None` = built-in default). A parse/read
    /// failure keeps the built-in and records the error. Bumps `gen`.
    pub fn reload(&mut self, paths: &[Option<std::path::PathBuf>; Moment::ALL.len()]) {
        for (i, moment) in Moment::ALL.into_iter().enumerate() {
            let (table, err) = match &paths[i] {
                None => (default_table(moment).clone(), None),
                // `.pal3` goes through the same parser: v3 is v2 plus directives this one
                // already ignores, so a v3 table loads as its common subset rather than not at
                // all. A file that shares nothing with v2 falls out as "no color stops".
                // A `builtin:` token names a compiled-in alternate rather than a file. An
                // unknown name falls through to the default with an error, same as a bad file.
                Some(path) if path.to_string_lossy().starts_with(BUILTIN_PREFIX) => {
                    let name = path.to_string_lossy()[BUILTIN_PREFIX.len()..].to_string();
                    match builtin_alt(moment, &name) {
                        Some(t) => (t, None),
                        None => (
                            default_table(moment).clone(),
                            Some(format!("unknown built-in palette {name:?}")),
                        ),
                    }
                }
                Some(path) if path.to_string_lossy().starts_with(INLINE_PREFIX) => {
                    let text = path.to_string_lossy()[INLINE_PREFIX.len()..].to_string();
                    match parse_pal(&text) {
                        Ok(t) => (t, None),
                        Err(e) => (default_table(moment).clone(), Some(e.to_string())),
                    }
                }
                Some(path) => match std::fs::read_to_string(path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| parse_pal(&s).map_err(|e| e.to_string()))
                {
                    Ok(t) => (t, None),
                    Err(e) => (default_table(moment).clone(), Some(e)),
                },
            };
            self.tables[i] = table;
            self.explicit[i] = paths[i].is_some() && err.is_none();
            self.errors[i] = err;
        }
        self.gen = self.gen.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inline_table_loads_without_a_file() {
        let mut p = Palettes::default();
        let mut paths: [Option<std::path::PathBuf>; Moment::ALL.len()] = Default::default();
        paths[0] = Some(format!("{INLINE_PREFIX}Color: 5 255 0 0\nColor: 70 255 255 255").into());
        paths[1] = Some(format!("{INLINE_PREFIX}not a palette").into());
        p.reload(&paths);
        assert_eq!(p.tables[0].stops.len(), 2);
        assert!(p.errors[0].is_none());
        assert!(
            p.errors[1].is_some(),
            "bad inline content reports, not panics"
        );
    }

    #[test]
    fn all_builtins_parse() {
        for (name, src) in BUILTIN_SRC {
            let t = parse_pal(src).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!t.stops.is_empty(), "{name} has stops");
        }
        // And the LazyLock array builds without panicking.
        assert_eq!(default_table(Moment::Reflectivity).stops.len(), 49);
    }

    #[test]
    fn dual_pol_presets_follow_wxtools_order_and_use_radar_units() {
        use crate::settings::Theme;
        let cc = Moment::CorrelationCoefficient;
        let zdr = Moment::DifferentialReflectivity;
        let cc_names = [
            "Russian CC", "NWS St. Louis CC", "AWIPS RHO CC", "WKRN Nashville", "tiv2guy",
            "Thomas Kauzlarich", "Stony Brook University", "Rose", "RWB", "Pink",
        ];
        let zdr_names = [
            "WDT CU ZDR", "ROC ZDR MOD", "CustomZDR", "CMRmap", "samZDR", "Russian",
            "GR2Analyst", "Stony Brook University", "NWS Omaha", "NWS Grand Rapids",
        ];
        for theme in [crate::settings::Settings::default().theme, Theme::HighContrast] {
            assert_eq!(default_name(cc, theme), "Russian CC");
            assert_eq!(default_name(zdr, theme), "WDT CU ZDR");
            assert!(palette_names(cc, theme).take(cc_names.len()).eq(cc_names));
            assert!(palette_names(zdr, theme).take(zdr_names.len() + 1).eq(zdr_names.into_iter().chain(["Classic ZDR"])));
        }
        for (moment, names) in [(cc, cc_names), (zdr, zdr_names)] {
            let mut ramps = std::collections::HashSet::new();
            for name in names {
                let table = builtin_alt(moment, name).unwrap();
                assert_eq!(table.product.as_deref(), Some(moment.short_name()), "{name}");
                let ramp = bake_lut(&table, moment.value_range(), None);
                assert!(ramps.insert(ramp), "duplicate colors for {name}");
            }
        }
        // CC files can express the same value as 90 percent or a 0.90 ratio.
        assert_eq!(default_table(cc).sample(0.90), Some([0, 224, 234, 255]));
        assert_eq!(builtin_alt(cc, "AWIPS RHO CC").unwrap().sample(0.90), Some([255, 255, 0, 255]));
        assert_eq!(builtin_alt(cc, "NWS St. Louis CC").unwrap().sample(0.96), Some([255, 11, 0, 255]));
        let wdt = default_table(zdr);
        assert_eq!(wdt.sample(0.0), Some([185, 184, 214, 255]));
        assert_eq!(wdt.sample(7.0), Some([117, 0, 117, 0]));
        assert_eq!(wdt.rf, [117, 0, 117]);
    }

    #[test]
    fn dual_pol_defaults_apply_on_first_use_and_after_reset() {
        let mut settings = crate::settings::Settings::default();
        let mut palettes = Palettes::default();
        let cc = Moment::CorrelationCoefficient;
        let zdr = Moment::DifferentialReflectivity;
        for (moment, current, previous) in [
            (cc, include_str!("../data/colortables/wxtools/cc-russian-cc.pal"), "NWS St. Louis CC"),
            (zdr, include_str!("../data/colortables/wxtools/zdr-wdt-cu-zdr.pal"), "Classic ZDR"),
        ] {
            let expected = parse_pal(current).unwrap();
            assert_eq!(palettes.table(moment), &expected);
            settings.set_palette_for(moment, Some(format!("{BUILTIN_PREFIX}{previous}")));
            palettes.reload(&settings.palette_paths());
            assert_eq!(palettes.table(moment), &builtin_alt(moment, previous).unwrap());
            assert_ne!(palettes.table(moment), &expected);
            settings.set_palette_for(moment, None);
            palettes.reload(&settings.palette_paths());
            assert_eq!(palettes.table(moment), &expected);
        }
    }

    #[test]
    fn shared_palette_names_and_legacy_cc_settings_are_product_specific() {
        let cc = Moment::CorrelationCoefficient;
        let zdr = Moment::DifferentialReflectivity;
        let mut settings = crate::settings::Settings::default();
        let mut palettes = Palettes::default();
        settings.palettes.insert("RHO".into(), "builtin:Stony Brook University".into());
        settings.set_palette_for(zdr, Some("builtin:Stony Brook University".into()));
        palettes.reload(&settings.palette_paths());
        assert_eq!(palettes.table(cc).sample(0.96), Some([243, 10, 0, 255]));
        assert_eq!(palettes.table(zdr).sample(0.0), Some([6, 8, 61, 255]));
        settings.set_palette_for(cc, None);
        palettes.reload(&settings.palette_paths());
        assert_eq!(palettes.table(cc), default_table(cc));
        assert_eq!(palettes.table(zdr).sample(0.0), Some([6, 8, 61, 255]));
        assert!(builtin_alt(zdr, "Russian CC").is_none());
        assert!(builtin_alt(cc, "WDT CU ZDR").is_none());
        assert_eq!(builtin_alt(zdr, "GR2Analyst").unwrap().sample(0.0), Some([140, 120, 180, 255]));
        assert_ne!(builtin_alt(Moment::Reflectivity, "GR2Analyst"), builtin_alt(zdr, "GR2Analyst"));
    }

    #[test]
    fn wxtools_catalog_matches_the_source_list_and_saved_selections() {
        use crate::settings::{Settings, Theme};
        let mut seen = std::collections::HashSet::new();
        let mut settings = Settings::default();
        let mut loaded = Palettes::default();
        let sources = include_str!("../data/colortables/wxtools/SOURCES.md");
        for row in sources.lines().filter_map(|line| line.strip_prefix("- ")) {
            let (code, link) = row.split_once(" [").unwrap();
            let (name, _) = link.split_once("](").unwrap();
            assert!(seen.insert((code, name)), "{code} {name} listed twice");
            if LAYER_CODES.contains(&code) {
                let choices = layer_palettes(code);
                assert_eq!(choices.iter().filter(|p| p.name == name).count(), 1, "{row}");
                if !matches!(code, "NROT" | "PTDS") {
                    settings.palettes.insert(code.into(), format!("{BUILTIN_PREFIX}{name}"));
                    assert_eq!(layer_selection(&settings, code), Some(name));
                }
                continue;
            }
            let moment = Moment::ALL.into_iter().find(|m| m.short_name() == code).unwrap();
            for theme in [settings.theme, Theme::HighContrast] {
                assert_eq!(palette_names(moment, theme).filter(|&n| n == name).count(), 1, "{row}");
            }
            settings.set_palette_for(moment, Some(format!("{BUILTIN_PREFIX}{name}")));
            loaded.reload(&settings.palette_paths());
            assert_eq!(loaded.errors[moment.index()], None, "{row}");
            assert_eq!(loaded.table(moment), &builtin_alt(moment, name).unwrap(), "{row}");
        }
        assert_eq!(seen.len(), 369);
        assert_eq!(settings.palettes.len(), 10);
        let restored = Settings::import_bundle(&settings.export_bundle().unwrap()).unwrap();
        assert_eq!(restored.palettes, settings.palettes);
    }

    #[test]
    fn builtin_alternates_parse_and_load() {
        // REF, VEL (also used for SRV), SW, ZDR, PHI, KDP and CC.
        assert_eq!(Moment::ALL.map(|m| alt_names(m).count()), [242, 50, 9, 11, 5, 3, 29]);
        for moment in Moment::ALL {
            let mut names = std::collections::HashSet::new();
            for name in alt_names(moment) {
                assert!(names.insert(name), "duplicate palette name: {name}");
                let table = builtin_alt(moment, name).unwrap_or_else(|| panic!("{name} must parse"));
                assert!(table.stops.len() > 1 && table.stops.iter().all(|stop| stop.value.is_finite()));
                assert!(bake_lut(&table, moment.value_range(), None)[8..]
                    .as_chunks::<4>().0.iter().any(|color| color[3] > 0), "{name} must color radar values");
            }
        }

        let mut p = Palettes::default();
        let mut paths: [Option<std::path::PathBuf>; Moment::ALL.len()] = Default::default();
        let name = alt_names(Moment::Reflectivity).next().unwrap();
        paths[0] = Some(format!("{BUILTIN_PREFIX}{name}").into());
        paths[1] = Some(format!("{BUILTIN_PREFIX}nope").into());
        p.reload(&paths);
        assert_eq!(p.errors[0], None);
        assert_ne!(
            p.table(Moment::Reflectivity),
            default_table(Moment::Reflectivity)
        );
        // Viridis is monotone in brightness — that is the whole point of the table.
        let lum = |v: f32| {
            let c = p.table(Moment::Reflectivity).sample(v).unwrap();
            c[0] as u32 + c[1] as u32 + c[2] as u32
        };
        assert!(lum(20.0) < lum(40.0) && lum(40.0) < lum(60.0));
        // An unknown name keeps the default and says so rather than blanking the moment.
        assert!(p.errors[1].is_some());
        assert_eq!(p.table(Moment::Velocity), default_table(Moment::Velocity));
    }

    /// A v3-flavoured table: v3-only directives the parser does not know, around ordinary
    /// `Color:` stops. Loading it as its common subset is the whole feature.
    #[test]
    fn a_pal3_table_loads_as_its_common_subset() {
        let src = "\
Product: BR
Units: dBZ
ColorTableVersion: 3
Scale: 1.0
Offset: 0.0
Step: 5
Blend: true
Color: 5 100 100 100
Color: 40 255 255 0
SolidColorRange: 60 70 255 0 0
";
        let dir = std::env::temp_dir().join("hookecho-pal3-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v3.pal3");
        std::fs::write(&path, src).unwrap();

        let mut p = Palettes::default();
        let mut paths: [Option<std::path::PathBuf>; Moment::ALL.len()] = Default::default();
        paths[Moment::Reflectivity.index()] = Some(path.clone());
        p.reload(&paths);

        assert_eq!(
            p.errors[Moment::Reflectivity.index()],
            None,
            ".pal3 must load, not be rejected on its extension"
        );
        assert_eq!(p.table(Moment::Reflectivity).stops.len(), 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn pal_string_roundtrips() {
        // Serialize a built-in table and re-parse: the stops must survive.
        let orig = default_table(Moment::Reflectivity);
        let text = to_pal_string(orig);
        let back = parse_pal(&text).expect("reparse");
        assert_eq!(back.stops, orig.stops, "stops round-trip through .pal text");
        assert_eq!(back.rf, orig.rf);
    }

    #[test]
    fn lut_layout_and_threshold() {
        let table = default_table(Moment::Reflectivity);
        let range = Moment::Reflectivity.value_range();
        let lut = bake_lut(table, range, None);
        assert_eq!(&lut[0..4], &[0, 0, 0, 0], "index 0 transparent");
        assert_eq!(
            &lut[4..8],
            &[128, 128, 128, FOLD_ALPHA],
            "index 1 range-fold"
        );
        assert_eq!(lut[255 * 4 + 3], 255, "top opaque");

        let lut = bake_lut(table, range, Some(40.0));
        assert_eq!(lut[2 * 4 + 3], 0, "below-threshold entry transparent");
        assert_eq!(lut[255 * 4 + 3], 255, "top still opaque");
    }

    #[test]
    fn radar_defaults_follow_the_theme_and_preserve_explicit_colors() {
        use crate::settings::{Settings, Theme};
        let rain = Moment::Reflectivity;
        let wind = Moment::Velocity;
        let pane = crate::radar_appearance::RadarAppearance::default();
        let mut settings = Settings::default();
        let mut palettes = Palettes::default();
        let bens = parse_pal(include_str!("../data/colortables/wxtools/reflectivity-bens-br.pal")).unwrap();
        let sam = parse_pal(include_str!("../data/colortables/wxtools/velocity-sambv.pal")).unwrap();
        for (moment, name, expected, previous) in [
            (rain, "Ben's BR", &bens, "Classic GRLevelX"),
            (wind, "SamBV", &sam, "ALPHA-Velo"),
        ] {
            let choices: Vec<_> = palette_names(moment, settings.theme).collect();
            assert_eq!(choices[0], name);
            assert_eq!(choices.iter().filter(|&&n| n == name).count(), 1);
            assert!(choices.contains(&previous));
            assert_eq!(palettes.table(moment), expected);
            assert!(palette_names(moment, Theme::HighContrast).any(|n| n == name));
            settings.palettes.insert(moment.short_name().into(), format!("builtin:{name}"));
        }
        palettes.reload(&settings.palette_paths());
        assert_eq!(pane.table(&palettes, rain, Theme::HighContrast), bens);
        assert_eq!(pane.table(&palettes, wind, Theme::HighContrast), sam);

        let classic = parse_pal(include_str!("../data/colortables/wxtools/reflectivity-classic-grlevelx.pal")).unwrap();
        assert_eq!(classic.sample(20.0), Some([0, 255, 0, 255]));
        assert_eq!(classic.sample(54.9), Some([255, 0, 0, 255]));
        assert_eq!(classic.sample(55.0), Some([215, 0, 0, 255]));

        settings.palettes.insert("REF".into(), "builtin:Classic GRLevelX".into());
        settings.palettes.insert("VEL".into(), "builtin:ALPHA-Velo".into());
        palettes.reload(&settings.palette_paths());
        assert!(palettes.errors[rain.index()].is_none());
        assert_eq!(pane.table(&palettes, rain, Theme::HighContrast), classic);
        assert_eq!(palettes.table(wind), &parse_pal(include_str!("../data/colortables/VEL.pal")).unwrap());
        settings.palettes.insert("REF".into(), "builtin:RadarScope".into());
        settings.palettes.insert("VEL".into(), "builtin:VORTEX".into());
        palettes.reload(&settings.palette_paths());
        assert_eq!(pane.table(&palettes, rain, settings.theme), builtin_alt(rain, "RadarScope").unwrap());
        settings.palettes.remove("REF");
        palettes.reload(&settings.palette_paths());
        assert_eq!(pane.table(&palettes, rain, settings.theme), bens);
        assert_eq!(pane.table(&palettes, rain, Theme::HighContrast), builtin_alt(rain, "High contrast (reflectivity)").unwrap());
        assert_eq!(palettes.table(wind), &builtin_alt(wind, "VORTEX").unwrap());
        settings.palettes.remove("VEL");
        palettes.reload(&settings.palette_paths());
        assert_eq!(pane.table(&palettes, wind, settings.theme), sam);
    }

    #[test]
    fn sparkradar_preserves_fractional_stops_and_alpha() {
        let table = builtin_alt(Moment::Reflectivity, "SparkRadar").unwrap();
        assert_eq!(table.stops.len(), 12);
        for (dbz, rgba) in [
            (0.0, [0, 126, 168, 0]),
            (1.0, [0, 171, 219, 89]),
            (1.71447, [0, 204, 255, 153]),
            (16.0, [0, 94, 19, 255]),
            (20.0, [170, 195, 6, 255]),
            (30.0, [255, 131, 0, 255]),
            (31.0756, [255, 115, 0, 255]),
            (35.0, [241, 75, 0, 255]),
        ] {
            assert_eq!(table.sample(dbz), Some(rgba), "{dbz} dBZ");
        }
    }

    #[test]
    fn all_bundled_palettes_preserve_stops_and_match_both_lut_resolutions() {
        for moment in Moment::ALL {
            let default = BUILTIN_SRC[moment.index()];
            let (lo, hi) = moment.value_range();
            for (name, src) in std::iter::once(default).chain(alternatives(moment)) {
                let table = parse_pal(src).unwrap();
                assert!(table.product.is_some(), "{name} missing product");
                // Some tables specify a hard edge with two colors at the same value.
                for stops in table.stops.chunk_by(|a, b| a.value == b.value) {
                    let stop = stops.last().unwrap();
                    assert_eq!(table.sample(stop.value), Some(stop.rgba), "{name} at {}", stop.value);
                }
                for width in [256, 1024] {
                    let lut = bake_lut_width(&table, (lo, hi), None, width);
                    for (i, &rgba) in lut[8..].as_chunks::<4>().0.iter().enumerate() {
                        let value = lo + i as f32 / (width - 3) as f32 * (hi - lo);
                        assert_eq!(rgba, table.sample(value).unwrap_or_default(), "{name} at {value}");
                    }
                }
            }
        }
    }

    #[test]
    fn radaromega_alternate_preserves_user_stops_and_alpha() {
        let table = builtin_alt(Moment::Reflectivity, "RadarOmega").unwrap();
        assert_eq!(table.sample(-10.0), Some([7, 59, 71, 0]));
        assert_eq!(table.sample(0.0), Some([62, 69, 71, 255]));
        assert_eq!(table.sample(20.0), Some([135, 229, 125, 255]));
        assert_eq!(table.sample(35.0), Some([253, 227, 0, 255]));
        assert_eq!(table.sample(50.0), Some([254, 26, 0, 255]));
        assert_eq!(table.sample(85.0), Some([255, 231, 188, 255]));
        assert_eq!(table.sample(-100.0), None);
    }

    #[test]
    fn parses_community_style_table() {
        // Descending order, six-value Color line (gradient to second color), a Color4 with
        // alpha, a SolidColor, RF, comments, and Scale/Offset.
        let src = "\
; a community table
Product: BR
Units: dBZ
Step: 10
Scale: 1
Offset: 0
RF: 100 100 100
Color: 70 255 0 255 255 255 255
Color4: 50 255 0 0 200
SolidColor: 20 0 255 0
";
        let t = parse_pal(src).unwrap();
        assert_eq!(t.rf, [100, 100, 100]);
        assert_eq!(t.step, Some(10.0));
        assert_eq!(t.stops.len(), 3);
        // Sorted ascending: 20, 50, 70.
        assert_eq!(t.stops[0].value, 20.0);
        assert!(t.stops[0].solid);
        assert_eq!(t.stops[2].value, 70.0);
        assert_eq!(t.stops[2].end, Some([255, 255, 255, 255]));
        // Color4 alpha preserved.
        assert_eq!(t.stops[1].rgba, [255, 0, 0, 200]);
    }

    #[test]
    fn interpolates_midpoint() {
        // Two-color Color line 0..10 blending black->white; midpoint ~= gray.
        let src = "Color: 0 0 0 0 255 255 255\nColor: 10 255 255 255\n";
        let t = parse_pal(src).unwrap();
        let mid = t.sample(5.0).unwrap();
        assert!(
            (mid[0] as i16 - 128).abs() <= 2,
            "midpoint ~gray, got {mid:?}"
        );
    }

    #[test]
    fn scale_offset_applied() {
        // File authored in knots, Scale 2 (data*2 = file units) -> stop at 100 kt -> 50 m/s.
        let src = "Scale: 2\nOffset: 0\nSolidColor: 100 1 2 3\nSolidColor: 0 4 5 6\n";
        let t = parse_pal(src).unwrap();
        assert_eq!(t.stops.last().unwrap().value, 50.0);
        assert_eq!(t.sample(60.0), Some([1, 2, 3, 255]));
    }

    #[test]
    fn empty_table_errors() {
        assert!(parse_pal("; only a comment\nUnits: dBZ\n").is_err());
    }
}

/// Which precipitation the tinted reflectivity row is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrecipTint {
    /// The user's own reflectivity table, untouched.
    Rain,
    Snow,
    /// Freezing rain, sleet, and the melting layer — anything that is neither cleanly.
    Mix,
}

/// Recolour a baked reflectivity LUT for a precipitation type.
///
/// The point is to keep the structure the user already reads — where the bands fall, how hard
/// the gradient is, their own `.pal` choices — and change only the hue, so a snow band is
/// obviously snow at a glance without becoming a different chart. So this takes each entry's
/// luminance as the intensity it encodes and re-ramps that through a single-hue scale, rather
/// than substituting an unrelated palette.
///
/// ponytail: two fixed destination hues. A user-supplied snow `.pal` is the upgrade path if
/// anyone asks for one.
pub fn tint_lut(lut: &[u8; 1024], tint: PrecipTint) -> [u8; 1024] {
    tint_lut_width(lut, tint).try_into().expect("256 RGBA colors")
}

pub fn tint_lut_width(lut: &[u8], tint: PrecipTint) -> Vec<u8> {
    if tint == PrecipTint::Rain { return lut.to_vec(); }
    let mut out = lut.to_vec();
    // Index 0 (transparent) and 1 (range fold) are not values and are left alone.
    for raw in 2..lut.len() / 4 {
        let b = raw * 4;
        let (r, g, bl, a) = (lut[b], lut[b + 1], lut[b + 2], lut[b + 3]);
        if a == 0 {
            continue;
        }
        // Rec. 601 luma: close enough to perceived intensity for a colour ramp.
        let y = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * bl as f32) / 255.0;
        let t = y.clamp(0.0, 1.0);
        let rgb = match tint {
            // Pale blue into deep blue, then white at the very top — heavy snow reads bright.
            PrecipTint::Snow => [
                (210.0 - 190.0 * t + 200.0 * (t * t * t)).clamp(0.0, 255.0) as u8,
                (235.0 - 150.0 * t + 150.0 * (t * t * t)).clamp(0.0, 255.0) as u8,
                255.0_f32.clamp(0.0, 255.0) as u8,
            ],
            // Pink into magenta: the conventional "this is not simply rain or snow" colour.
            PrecipTint::Mix => [
                (245.0 - 30.0 * t).clamp(0.0, 255.0) as u8,
                (200.0 - 170.0 * t).clamp(0.0, 255.0) as u8,
                (230.0 - 40.0 * t).clamp(0.0, 255.0) as u8,
            ],
            PrecipTint::Rain => [r, g, bl],
        };
        out[b] = rgb[0];
        out[b + 1] = rgb[1];
        out[b + 2] = rgb[2];
    }
    out
}

#[cfg(test)]
mod tint_tests {
    use super::*;

    fn a_lut() -> [u8; 1024] {
        let mut l = [0u8; 1024];
        for raw in 2usize..=255 {
            let b = raw * 4;
            l[b..b + 4].copy_from_slice(&[raw as u8, 60, 20, 255]);
        }
        l
    }

    /// Rain is the user's own table and must come back byte-identical.
    #[test]
    fn rain_is_untouched() {
        let l = a_lut();
        assert_eq!(tint_lut(&l, PrecipTint::Rain), l);
    }

    /// The two sentinel codes are not values and must survive any tint.
    #[test]
    fn the_sentinels_survive() {
        let mut l = a_lut();
        l[4..8].copy_from_slice(&[128, 128, 128, 200]);
        for t in [PrecipTint::Snow, PrecipTint::Mix] {
            let o = tint_lut(&l, t);
            assert_eq!(&o[0..4], &[0, 0, 0, 0], "index 0");
            assert_eq!(&o[4..8], &[128, 128, 128, 200], "range fold");
        }
    }

    /// Transparency carries the threshold the user set, so a tint must not make hidden gates
    /// visible.
    #[test]
    fn alpha_is_preserved() {
        let mut l = a_lut();
        l[40 * 4 + 3] = 0;
        for t in [PrecipTint::Snow, PrecipTint::Mix] {
            assert_eq!(tint_lut(&l, t)[40 * 4 + 3], 0);
        }
    }

    /// Snow must actually read as blue, not as the reflectivity colours it came from.
    #[test]
    fn snow_is_blue() {
        let o = tint_lut(&a_lut(), PrecipTint::Snow);
        for raw in [10usize, 120, 200] {
            let b = raw * 4;
            assert!(o[b + 2] >= o[b], "raw {raw} should be blue-dominant");
        }
    }
}
