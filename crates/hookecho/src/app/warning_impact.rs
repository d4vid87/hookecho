use chrono::{DateTime, Utc};
use i_overlay::{core::{fill_rule::FillRule, overlay_rule::OverlayRule}, float::{simplify::SimplifyShape, single::SingleFloatOverlay}};
use serde::Deserialize;
use std::{io::Read, sync::{mpsc, Arc, OnceLock}};
use wxdata::overlay::GeoFeature;

type Shapes = Vec<Vec<Vec<[f64; 2]>>>;
type Bounds = [f64; 4];

#[derive(Deserialize)]
struct Bundle {
    schema: u8,
    bounds: Bounds,
    population_vintage: String,
    school_vintage: String,
    hospital_vintage: String,
    unmatched_hospital_ids: Vec<String>,
    blocks: Vec<Block>,
    schools: Vec<Facility>,
    hospitals: Vec<Facility>,
}

#[derive(Deserialize)]
struct Block(#[allow(dead_code)] String, u32, Shapes);

#[derive(Deserialize)]
struct Facility(#[allow(dead_code)] String, String, [f64; 2]);

#[derive(Clone, Default)]
pub(crate) struct Exposure {
    pub estimate: u64,
    pub lower: u64,
    pub upper: u64,
    pub partial: bool,
    pub population_vintage: String,
    pub school_vintage: String,
    pub hospital_vintage: String,
    pub unmatched_hospitals: usize,
    pub schools: Vec<(String, [f64; 2])>,
    pub hospitals: Vec<(String, [f64; 2])>,
}

pub(super) struct ImpactRequest {
    pub key: (String, Option<DateTime<Utc>>),
    pub receiver: Option<mpsc::Receiver<Result<Exposure, &'static str>>>,
    pub result: Option<Result<Arc<Exposure>, &'static str>>,
}

#[cfg(not(target_arch = "wasm32"))]
const DATA: &[u8] = include_bytes!("../../../../web/warning-impact-wichita-v1.json.gz");
#[cfg(target_arch = "wasm32")]
const ASSET_PATH: &str = "/warning-impact-wichita-v1.json.gz";
static ASSET: OnceLock<Bundle> = OnceLock::new();
const PILOT_BOUNDS: Bounds = [-99.10, 33.78, -98.39, 34.25];
pub(crate) const COVERAGE: &str = "Coverage · Wichita Falls–Burkburnett area, Texas and Oklahoma";

fn decode_bundle(bytes: &[u8]) -> Option<Bundle> {
    let bounded = flate2::read::GzDecoder::new(bytes).take(8 * 1024 * 1024);
    serde_json::from_reader::<_, Bundle>(bounded).ok().filter(|asset| asset.schema == 1 && asset.bounds == PILOT_BOUNDS)
}

#[cfg(not(target_arch = "wasm32"))]
fn bundle() -> Option<&'static Bundle> {
    if ASSET.get().is_none() { let _ = ASSET.set(decode_bundle(DATA)?); }
    ASSET.get()
}

#[cfg(target_arch = "wasm32")]
async fn bundle(http: &reqwest::Client) -> Option<&'static Bundle> {
    if ASSET.get().is_none() {
        let origin = web_sys::window()?.location().origin().ok()?;
        let bytes = wxdata::task::timeout(std::time::Duration::from_secs(12), async {
            let response = http.get(format!("{origin}{ASSET_PATH}")).send().await?.error_for_status()?;
            if response.content_length().is_some_and(|len| len > 1024 * 1024) {
                anyhow::bail!("warning impact asset exceeded its compressed size bound");
            }
            Ok(response.bytes().await?)
        }).await.ok()?.ok()?;
        if bytes.len() > 1024 * 1024 { return None; }
        let _ = ASSET.set(decode_bundle(&bytes)?);
    }
    ASSET.get()
}

const OUTSIDE: &str = "Warning is outside the Wichita Falls–Burkburnett data region.";
const NO_FOOTPRINT: &str = "Warning footprint unavailable for this bulletin.";
const UNAVAILABLE: &str = "The regional exposure data could not be loaded.";

pub(super) async fn calculate(_http: reqwest::Client, features: Vec<GeoFeature>) -> Result<Exposure, &'static str> {
    let bounds = footprint_bounds(&features)?;
    if !overlaps(bounds, PILOT_BOUNDS) { return Err(OUTSIDE); }
    #[cfg(not(target_arch = "wasm32"))]
    {
        wxdata::task::blocking(move || {
            let data = bundle().ok_or(UNAVAILABLE)?;
            let mut query = query(&features, bounds, data)?;
            query.count(&data.blocks);
            Ok(query.result)
        }).await.map_err(|_| "Warning exposure calculation unavailable.")?
    }
    #[cfg(target_arch = "wasm32")]
    {
        let data = bundle(&_http).await.ok_or(UNAVAILABLE)?;
        let mut query = query(&features, bounds, data)?;
        for chunk in data.blocks.chunks(96) {
            query.count(chunk);
            wxdata::task::yield_now().await;
        }
        Ok(query.result)
    }
}

fn footprint_bounds(features: &[GeoFeature]) -> Result<Bounds, &'static str> {
    features.iter().filter_map(GeoFeature::bbox).map(|(w, s, e, n)| [w, s, e, n])
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).ok_or(NO_FOOTPRINT)
}

pub(super) fn covers(features: &[GeoFeature]) -> bool {
    footprint_bounds(features).is_ok_and(|bounds| overlaps(bounds, PILOT_BOUNDS))
        && !clip_footprint(features, PILOT_BOUNDS).2.is_empty()
}

fn clip_footprint(features: &[GeoFeature], [w, s, e, n]: Bounds) -> (Shapes, Shapes, Shapes) {
    let warning = features.iter().flat_map(|feature| projected(std::slice::from_ref(&feature.rings))).collect::<Shapes>();
    let region = projected(&[vec![vec![[w, s], [e, s], [e, n], [w, n], [w, s]]]]);
    let footprint = warning.overlay(&region, OverlayRule::Intersect, FillRule::NonZero);
    (warning, region, footprint)
}

fn query(features: &[GeoFeature], bounds: Bounds, data: &Bundle) -> Result<Query, &'static str> {
    if !overlaps(bounds, data.bounds) { return Err(OUTSIDE); }
    let (warning, region, footprint) = clip_footprint(features, data.bounds);
    if footprint.is_empty() { return Err(OUTSIDE); }
    let partial = !warning.overlay(&region, OverlayRule::Difference, FillRule::NonZero).is_empty();
    let listed = |sites: &[Facility]| -> Vec<_> {
        let mut rows = sites.iter().filter(|site| features.iter().any(|feature| feature.contains(site.2[0], site.2[1])))
            .map(|site| (site.1.clone(), site.2)).collect::<Vec<_>>();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    let result = Exposure {
        partial, population_vintage: data.population_vintage.clone(), school_vintage: data.school_vintage.clone(),
        hospital_vintage: data.hospital_vintage.clone(), unmatched_hospitals: data.unmatched_hospital_ids.len(),
        schools: listed(&data.schools), hospitals: listed(&data.hospitals), ..Default::default()
    };
    Ok(Query { footprint, bounds, result, estimate: 0.0 })
}

struct Query {
    footprint: Shapes,
    bounds: Bounds,
    result: Exposure,
    estimate: f64,
}

impl Query {
    fn count(&mut self, blocks: &[Block]) {
        for Block(_, pop, geometry) in blocks {
            let bbox = geometry.iter().flatten().flatten().fold(
                [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
                |[w, s, e, n], &[x, y]| [w.min(x), s.min(y), e.max(x), n.max(y)]);
            if !overlaps(self.bounds, bbox) { continue; }
            let block = projected(geometry);
            let inside = block.overlay(&self.footprint, OverlayRule::Intersect, FillRule::NonZero);
            if inside.is_empty() { continue; }
            self.result.upper += u64::from(*pop);
            if block.overlay(&self.footprint, OverlayRule::Difference, FillRule::NonZero).is_empty() {
                self.result.lower += u64::from(*pop);
                self.estimate += f64::from(*pop);
            } else {
                let fraction = (area(&inside) / area(&block)).clamp(0.0, 1.0);
                if fraction.is_finite() { self.estimate += f64::from(*pop) * fraction; }
            }
        }
        self.result.estimate = (self.estimate.round() as u64).clamp(self.result.lower, self.result.upper);
    }
}

fn overlaps(a: Bounds, b: Bounds) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

// Cylindrical equal-area coordinates preserve ratios between blocks and clipped block area.
fn projected(input: &[Vec<Vec<[f64; 2]>>]) -> Shapes {
    input.iter().flat_map(|polygon| {
        let projected: Vec<Vec<_>> = polygon.iter().map(|ring| ring.iter()
            .map(|&[lon, lat]| [lon.to_radians(), lat.to_radians().sin()]).collect()).collect();
        projected.simplify_shape(FillRule::EvenOdd)
    }).collect()
}

fn area(shapes: &Shapes) -> f64 {
    shapes.iter().map(|polygon| polygon.iter().enumerate().map(|(index, ring)| {
        let size = ring.iter().zip(ring.iter().cycle().skip(1)).take(ring.len())
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>().abs() / 2.0;
        if index == 0 { size } else { -size }
    }).sum::<f64>()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(west: f64, east: f64) -> Shapes {
        vec![vec![vec![[west, 33.0], [east, 33.0], [east, 34.0], [west, 34.0]]]]
    }

    #[test]
    fn partly_covered_census_blocks_contribute_a_range() {
        let mut query = Query { footprint: projected(&rect(-99.0, -98.0)), bounds: [-99.0, 33.0, -98.0, 34.0],
            result: Exposure::default(), estimate: 0.0 };
        let blocks = [Block("full".into(), 60, rect(-98.8, -98.6)),
            Block("partial".into(), 20, rect(-98.1, -97.9)), Block("outside".into(), 2_000, rect(-97.8, -97.7))];
        query.count(&blocks);
        assert_eq!((query.result.lower, query.result.estimate, query.result.upper), (60, 70, 80));
    }

    #[test]
    fn real_pilot_data_covers_wichita_falls_and_has_matched_facilities() {
        let asset = bundle().expect("A readable published regional dataset");
        let mut feature: GeoFeature = serde_json::from_value(serde_json::json!({
            "rings": [[[-98.65, 33.81], [-98.40, 33.81], [-98.40, 34.11], [-98.65, 34.11]]],
            "fill": [0,0,0,0], "stroke":[0,0,0,0], "kind":"Warning", "title":"Fixture", "detail":""
        })).unwrap();
        let features = std::slice::from_ref(&feature);
        let mut exposure = query(features, footprint_bounds(features).unwrap(), asset).unwrap();
        exposure.count(&asset.blocks);
        assert!(exposure.result.lower > 50_000 && exposure.result.upper - exposure.result.lower < 50_000);
        assert!(exposure.result.schools.iter().any(|(name, _)| name.contains("Burkburnett")));
        assert!(exposure.result.hospitals.iter().any(|(name, _)| name.contains("United Regional")));
        for point in feature.rings.iter_mut().flatten() { point[0] += 10.0; }
        let features = &[feature];
        assert!(matches!(query(features, footprint_bounds(features).unwrap(), asset), Err(OUTSIDE)));
    }
}
