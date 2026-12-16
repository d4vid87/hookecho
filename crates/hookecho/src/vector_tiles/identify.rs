//! Query a fine tile only on an explicit tap. The small overview tile fills in
//! nearby communities whose labels are omitted on street tiles.
use super::*;
use geo_types::{Geometry, LineString};

pub(crate) struct Match {
    pub kind: &'static str,
    pub name: String,
    pub km: f64,
}

fn segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(f64::EPSILON))
        .clamp(0., 1.);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn distance(g: &Geometry<f32>, p: [f64; 2]) -> f64 {
    let line = |line: &LineString<f32>| {
        line.0
            .windows(2)
            .map(|pair| {
                let xy = |i: usize| [pair[i].x as f64, pair[i].y as f64];
                segment(p, xy(0), xy(1))
            })
            .fold(f64::INFINITY, f64::min)
    };
    let d = |pt: &geo_types::Point<f32>| (p[0] - pt.x() as f64).hypot(p[1] - pt.y() as f64);
    match g {
        Geometry::Point(pt) => d(pt),
        Geometry::MultiPoint(pts) => pts.0.iter().map(d).fold(f64::INFINITY, f64::min),
        Geometry::LineString(l) => line(l),
        Geometry::MultiLineString(ls) => ls.0.iter().map(line).fold(f64::INFINITY, f64::min),
        _ => f64::INFINITY,
    }
}

fn decode(bytes: &[u8], id: TileId, point: [f64; 2]) -> anyhow::Result<Vec<Match>> {
    let reader = Reader::new(maybe_gunzip(bytes)?)?;
    let (z, x, y) = id;
    let n = (1u32 << z) as f64;
    let (wx, wy) = crate::render::mercator::lonlat_to_world(point[0], point[1]);
    let mut matches = vec![];
    for (index, layer) in reader.get_layer_metadata()?.iter().enumerate() {
        let kind = match layer.name.as_str() {
            "transportation_name" if z == MAX_VECTOR_Z => "Road",
            "waterway" | "water_name" => "Water",
            "place" => "Place",
            "poi" | "aerodrome_label" if z == MAX_VECTOR_Z => "Landmark",
            _ => continue,
        };
        let extent = f64::from(layer.extent);
        if extent <= 0. {
            continue;
        }
        let p = [(wx * n - x as f64) * extent, (wy * n - y as f64) * extent];
        let km_per_unit = 40075. * point[1].to_radians().cos() / n / extent;
        for f in reader.get_features(index)? {
            let km = distance(&f.geometry, p) * km_per_unit;
            if !km.is_finite()
                || km
                    > match kind {
                        "Place" => 20.,
                        "Water" => 4.,
                        _ => 1.5,
                    }
            {
                continue;
            }
            let get = |key| prop(&f.properties, key);
            let mut name = get("name:en");
            if name.is_empty() {
                name = get("name");
            }
            if kind == "Road" {
                let route = get("ref");
                if name.is_empty() {
                    name = route;
                } else if !route.is_empty() && route != name {
                    name = format!("{route} · {name}");
                }
            }
            if !name.trim().is_empty() {
                matches.push(Match { kind, name, km });
            }
        }
    }
    Ok(matches)
}

fn shortlist(mut rows: Vec<Match>) -> Vec<Match> {
    rows.sort_by(|a, b| a.km.total_cmp(&b.km));
    let mut out: Vec<Match> = vec![];
    for row in rows {
        if out.iter().any(|m| m.name == row.name) {
            continue;
        }
        let count = out.iter().filter(|m| m.kind == row.kind).count();
        if count == 0 || (row.kind == "Road" && count == 1 && row.km < 0.2) {
            out.push(row);
        }
        if out.len() == 5 {
            break;
        }
    }
    out
}

pub(crate) async fn nearby(
    http: reqwest::Client,
    template: Option<String>,
    point: [f64; 2],
) -> anyhow::Result<(Vec<Match>, bool)> {
    let cache = crate::paths::cache_dir().map(|dir| dir.join("vector"));
    let template = match template {
        Some(url) => url,
        None => fetch_tilejson(&http, cache.as_deref())
            .await
            .ok_or_else(|| anyhow::anyhow!("Map catalog unavailable"))?,
    };
    let (wx, wy) = crate::render::mercator::lonlat_to_world(point[0], point[1]);
    let mut loaded = 0;
    let mut all = vec![];
    for z in [MAX_VECTOR_Z, 10] {
        let n = 1u32 << z;
        let idx = |v: f64| ((v * n as f64) as u32).min(n - 1);
        let id @ (_, x, y) = (z, idx(wx), idx(wy));
        let path = cache
            .as_ref()
            .map(|root| root.join(format!("{z}/{x}/{y}.pbf")));
        let url = fill_template(&template, z, x, y);
        if let Ok(rows) =
            crate::tiles::load_tile_decoded(&http, &url, path.as_deref(), move |bytes| async move {
                wxdata::task::blocking(move || decode(&bytes, id, point)).await?
            })
            .await
        {
            loaded += 1;
            all.extend(rows);
        }
    }
    anyhow::ensure!(loaded > 0, "Map data unavailable");
    Ok((shortlist(all), loaded < 2))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_to_segment_not_infinite_road() {
        assert_eq!(segment([3., 2.], [0., 0.], [6., 0.]), 2.);
        assert_eq!(segment([9., 4.], [0., 0.], [6., 0.]), 5.);
        assert_eq!(segment([9., 4.], [6., 0.], [6., 0.]), 5.);
    }
    #[test]
    fn junction_includes_two_distinct_road_names_and_the_nearest_town() {
        let rows = [
            ("Road", "FM 36", 0.05),
            ("Road", "FM 36", 0.01),
            ("Place", "Hunt", 2.),
            ("Road", "I 30", 0.07),
            ("Road", "Elm", 0.18),
        ];
        let found = shortlist(
            rows.map(|(kind, name, km)| Match {
                kind,
                name: name.into(),
                km,
            })
            .into(),
        );
        assert_eq!(
            found.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["FM 36", "I 30", "Hunt"]
        );
    }
}
