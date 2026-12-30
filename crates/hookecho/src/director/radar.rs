//! Native radar queries for the desktop broadcast desk.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use wxdata::{level2 as l2, mrms};

pub(super) struct Request {
    object: String,
    product: String,
    tilt: usize,
    lon: f64,
    lat: f64,
}
pub(super) fn station(site: &str) -> bool {
    wxdata::sites::sites().iter().any(|entry| entry.id == site)
}

pub(super) fn valid_object(name: &str) -> bool {
    let raw = name.strip_suffix(".gz").unwrap_or(name);
    raw.is_ascii()
        && raw.len() == 23
        && station(&raw[..4])
        && raw.as_bytes()[12] == b'_'
        && &raw[19..22] == "_V0"
        && matches!(raw.as_bytes()[22], b'1'..=b'9')
        && l2::Identifier::new(raw.to_owned()).date_time().is_some()
}

impl Request {
    pub(super) fn parse(arg: impl Fn(&str) -> String) -> Result<Self> {
        let object = arg("object");
        let product = arg("product");
        ensure!(valid_object(&object), "Invalid volume");
        ensure!(
            matches!(
                product.as_str(),
                "VEL"
                    | "REF"
                    | "SW"
                    | "CC"
                    | "KDP"
                    | "ZDR"
                    | "MOSAIC"
                    | "ROT"
                    | "HAIL"
                    | "TYPE"
                    | "VOLUME"
            ),
            "Invalid product"
        );
        let tilt = arg("tilt").parse::<usize>()?;
        ensure!(tilt <= 40, "Invalid tilt");
        let (lon, lat) = if product == "VOLUME" {
            let lon = arg("lon").parse::<f64>()?;
            let lat = arg("lat").parse::<f64>()?;
            ensure!(lon.abs() <= 180. && lat.abs() < 86., "Invalid coordinates");
            (lon, lat)
        } else {
            (0., 0.)
        };
        Ok(Self {
            object,
            product,
            tilt,
            lon,
            lat,
        })
    }
}

pub(super) type Cache = std::collections::VecDeque<(String, l2::Scan)>;
pub(super) async fn query(req: Request, cache: &mut Cache) -> Result<(Value, Vec<u8>)> {
    let Request {
        object,
        product,
        tilt,
        lon,
        lat,
    } = req;
    if let Some(key) = match product.as_str() {
        "MOSAIC" => Some(mrms::REFLECTIVITY),
        "HAIL" => Some(mrms::hail_swath(30)),
        "ROT" => Some(mrms::rotation_track(30)),
        "TYPE" => Some(mrms::PRECIP_TYPE),
        _ => None,
    } {
        let grid = mrms::fetch_latest(&reqwest::Client::new(), key).await?;
        // Precipitation flags are categorical. A numerical maximum has no physical meaning.
        let f = if product == "TYPE" {
            grid.subsampled(3200)
        } else {
            grid.decimated(3200)
        };
        return Ok((
            json!({"key":key,"nx":f.nx,"ny":f.ny,"west":f.lon_west,"east":f.lon_east,"north":f.lat_north,"south":f.lat_south,"time":f.time.timestamp_millis()}),
            f.values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ));
    }
    let site = object
        .get(..4)
        .ok_or_else(|| anyhow::anyhow!("Invalid station"))?;
    let id = l2::Identifier::new(object.clone());
    let start = id
        .date_time()
        .ok_or_else(|| anyhow::anyhow!("Invalid scan"))?
        .timestamp_millis();
    if !cache.iter().any(|(k, _)| k == &object) {
        let scan = l2::download_scan(id, None).await?;
        cache.truncate(2);
        cache.push_front((object.clone(), scan));
    }
    let scan = &cache.iter().find(|(k, _)| k == &object).unwrap().1;
    if product == "VOLUME" {
        #[cfg(feature = "storm-volume")]
        return wxdata::volume3d::native::snapshot::completed(scan, site, start, lon, lat);
        #[cfg(not(feature = "storm-volume"))]
        {
            let _ = (start, lon, lat);
            anyhow::bail!("This custom build omits storm volumes");
        }
    }
    let m = l2::Moment::from_code(&product).ok_or_else(|| anyhow::anyhow!("Unknown moment"))?;
    let angles = l2::elevation_angles(scan);
    ensure!(tilt < angles.len(), "No such tilt");
    let t = l2::observation_time_at(scan, m, tilt, None)
        .ok_or_else(|| anyhow::anyhow!("No sweep here"))?;
    let b = l2::bin_scan(scan, m, tilt)?;
    Ok((
        json!({"angles":angles,"time":t.newest_radial_ms,"first":t.oldest_radial_ms,"az":b.az_bins,"gates":b.gate_count,"offset":b.first_gate_km,"step":b.gate_interval_km,"lat":b.radar_lat,"lon":b.radar_lon,"elev":b.elevation_deg,"lo":b.value_min,"hi":b.value_max,"units":m.units(),"tz":wxdata::tz::site_tz(site).map(|z|z.to_string())}),
        b.data,
    ))
}
