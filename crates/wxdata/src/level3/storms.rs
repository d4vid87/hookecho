//! Time-scoped storm products for Layers. Never substitute today's latest for a replay.
use super::{base_listing_page, decode, fetch_tgftp, tracking_cells, Cell, Level3Product, BUCKET};
use crate::opera::bounded_get;
use chrono::{DateTime, Duration, Utc};
use futures_util::{stream, StreamExt};

#[derive(Debug, Clone)]
pub struct StormScan {
    pub time: DateTime<Utc>,
    pub cells: Vec<Cell>,
}

pub(super) fn volume_time(p: &Level3Product) -> Option<DateTime<Utc>> {
    let days = i64::from(p.volume_scan_date.checked_sub(1)?);
    (p.volume_scan_time < 86_400).then(|| {
        DateTime::UNIX_EPOCH
            + Duration::days(days)
            + Duration::seconds(i64::from(p.volume_scan_time))
    })
}

// Sample the original polar grid. Reprojecting and interpolating can erase the topped flag.
pub(super) fn echo_top(p: &Level3Product, x: f32, y: f32) -> Option<(f32, bool)> {
    let array = p.radial.as_ref()?;
    let az = x.atan2(y).to_degrees().rem_euclid(360.);
    let bin = (x.hypot(y) as usize).checked_sub(array.first_bin as usize)?;
    let (ray, _) = array
        .display_radials()
        .find(|(r, width)| (az - r.start_deg).rem_euclid(360.) < *width)?;
    let level = *ray.levels.get(bin)?;
    if !(2..=71).contains(&(level & (p.thresholds[0] as u8))) {
        return None;
    }
    nexrad_level3::eet_value(level, &p.thresholds)
}

async fn product(
    http: &reqwest::Client,
    station: &str,
    name: &str,
    time: DateTime<Utc>,
) -> Option<Level3Product> {
    let url = format!(
        "{BUCKET}/{station}_{name}_{}",
        time.format("%Y_%m_%d_%H_%M_%S")
    );
    let data = bounded_get(http, &url, 2 * 1024 * 1024).await.ok()?;
    let p = decode(&data).ok()?;
    (volume_time(&p) == Some(time)).then_some(p)
}

/// The NWS SS and HI feeds only offer the latest time. IEM archives the same radar
/// attributes by volume minute. Join only at identical radar/minute/id and nearby position.
fn enrich(scan: &mut StormScan, station: &str, csv: &str) {
    const COLUMNS: &str = "VALID,STORM_ID,NEXRAD,AZIMUTH,RANGE,TVS,MESO,POSH,POH,MAX_SIZE,VIL,MAX_DBZ,MAZ_DBZ_H,TOP,DRCT,SKNT,LAT,LON";
    let mut lines = csv.lines();
    if lines.next() != Some(COLUMNS) {
        return;
    }
    let stamp = scan.time.format("%Y%m%d%H%M").to_string();
    for line in lines.filter(|l| l.starts_with(&stamp)) {
        let cols: Vec<_> = line.split(',').collect();
        if cols.len() != 18 || cols[0] != stamp || cols[2] != station {
            continue;
        }
        let Some(c) = scan.cells.iter_mut().find(|c| c.id == cols[1]) else {
            continue;
        };
        let (Ok(lat), Ok(lon)) = (cols[16].parse::<f64>(), cols[17].parse::<f64>()) else {
            continue;
        };
        if !lat.is_finite() || !lon.is_finite() || super::dist_km(c.lon, c.lat, lon, lat) > 5. {
            continue;
        }
        let value = |i: usize| {
            cols[i]
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        c.max_dbz = c.max_dbz.or_else(|| value(11));
        c.top_kft = c.top_kft.or_else(|| value(13));
        c.vil = c.vil.or_else(|| value(10));
        // The archive can encode a sub-threshold hail category as 0.01.
        // A missing qualifier cannot be reconstructed as a precise measurement.
        c.hail_in = c.hail_in.or_else(|| value(9).filter(|v| *v >= 0.1));
    }
}

/// Up to six completed volumes, newest no later than the painted sweep. Errors at
/// the requested head are distinct from a valid zero-cell bulletin.
pub async fn fetch_storm_scans(
    http: &reqwest::Client,
    site: &str,
    target: DateTime<Utc>,
    cached: Vec<DateTime<Utc>>,
) -> anyhow::Result<Vec<StormScan>> {
    let radar = crate::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("Unknown radar"))?;
    anyhow::ensure!(
        crate::sites::is_nexrad(site) && site.len() == 4 && site.is_ascii(),
        "NEXRAD only"
    );
    let station = &site[1..];
    let prefix = format!("{station}_NST_");
    let start = target - Duration::minutes(65);
    let after = format!("{prefix}{}", start.format("%Y_%m_%d_%H_%M_%S"));
    let url = format!("{BUCKET}/?list-type=2&prefix={prefix}&start-after={after}&max-keys=128");
    let data = bounded_get(http, &url, 128 * 1024).await?;
    let mut times = Vec::new();
    let next = base_listing_page(
        std::str::from_utf8(&data)?,
        &prefix,
        &after,
        target,
        &mut times,
    )?;
    anyhow::ensure!(next.is_none(), "Incomplete storm listing");
    times.reverse();
    times.truncate(6);
    let newest = *times
        .first()
        .ok_or_else(|| anyhow::anyhow!("No matching storm volume"))?;
    let live = (0..900).contains(&(Utc::now() - newest).num_seconds());
    times.retain(|t| !cached.contains(t) || (*t == newest && live));
    if times.is_empty() {
        return Ok(Vec::new());
    }
    let stamp = "%Y-%m-%dT%H:%M:%SZ";
    let url = format!("https://mesonet.agron.iastate.edu/cgi-bin/request/gis/nexrad_storm_attrs.py?fmt=csv&radar={station}&sts={}&ets={}", start.format(stamp),(target+Duration::minutes(1)).format(stamp));
    let scans = stream::iter(times)
        .map(|time| async move {
            let p = product(http, station, "NST", time).await?;
            if p.code != 58
                || (p.lat as f64 - radar.latitude as f64).abs() > 0.1
                || (p.lon as f64 - radar.longitude as f64).abs() > 0.1
            {
                return None;
            }
            if p.cells.is_empty() {
                // A partial or malformed symbology block can also give a decoded
                // product with no cells. Only report a quiet scan when explicit.
                if !p.raw_text.as_deref()?.contains("NO STORMS DETECTED") {
                    return None;
                }
                return Some(StormScan {
                    time,
                    cells: Vec::new(),
                });
            }
            let latest = live && time == newest;
            let (eet, ss, hi) = futures_util::join!(
                product(http, station, "EET", time),
                async {
                    if latest {
                        fetch_tgftp(http, site, "p62ss").await
                    } else {
                        None
                    }
                },
                async {
                    if latest {
                        fetch_tgftp(http, site, "p59hi").await
                    } else {
                        None
                    }
                }
            );
            let cells = tracking_cells(&p, ss.as_ref(), hi.as_ref(), eet.as_ref());
            Some(StormScan { time, cells })
        })
        .buffered(2)
        .collect::<Vec<_>>();
    let (mut frames, csv) = futures_util::join!(scans, bounded_get(http, &url, 1024 * 1024));
    anyhow::ensure!(
        cached.contains(&newest) || frames.first().is_some_and(Option::is_some),
        "Storm tracking unavailable"
    );
    // Do not bridge a missing volume with an apparent continuous history.
    let mut scans = Vec::new();
    for mut frame in frames.drain(..).map_while(|v| v) {
        if let Ok(data) = &csv {
            if let Ok(text) = std::str::from_utf8(data) {
                enrich(&mut frame, station, text);
            }
        }
        scans.push(frame);
    }
    Ok(scans)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_attribute_joins_only() {
        let mut scan = StormScan {
            time: super::super::key_time("TLX_NST_2024_05_25_23_00_57").unwrap(),
            cells: vec![Cell {
                id: "H0".into(),
                lon: -98.21,
                lat: 35.89,
                ..Default::default()
            }],
        };
        let csv = "VALID,STORM_ID,NEXRAD,AZIMUTH,RANGE,TVS,MESO,POSH,POH,MAX_SIZE,VIL,MAX_DBZ,MAZ_DBZ_H,TOP,DRCT,SKNT,LAT,LON\n202405252300,H0,TLX,306,105,NONE,6,60,100,1.5,65,62,10.5,40.5,212,47,35.8887,-98.2148";
        for input in [
            csv.replace("TLX", "FWS"),
            csv.replace("2300", "2301"),
            csv.replace("H0", "A1"),
            csv.replace("35.88", "31.88"),
        ] {
            enrich(&mut scan, "TLX", &input);
            assert_eq!(scan.cells[0].vil, None);
        }
        enrich(&mut scan, "TLX", csv);
        let c = &scan.cells[0];
        assert_eq!(
            (c.vil, c.max_dbz, c.hail_in, c.top_kft, c.echo_top),
            (Some(65.), Some(62.), Some(1.5), Some(40.5), None)
        );
    }
    #[test]
    fn bounded_hail_is_preserved() {
        let rows = super::super::parse_hail("P H0 60 100 < 0.50\nP E4 10 20 <0.50");
        assert_eq!(rows.len(), 2);
        assert!(rows.values().all(|h| h.hail_in == Some(0.5) && h.below));
    }
    #[tokio::test]
    #[ignore = "requires Level III and IEM archives"]
    async fn archived_ktlx() {
        let time = super::super::key_time("TLX_NST_2024_05_25_23_00_57").unwrap();
        let data = fetch_storm_scans(&reqwest::Client::new(), "KTLX", time, Vec::new())
            .await
            .unwrap();
        let c = data[0].cells.iter().find(|c| c.id == "H0").unwrap();
        assert_eq!(c.time, Some(time));
        assert_eq!(
            (c.mvt_deg, c.mvt_kt, c.max_dbz, c.vil, c.hail_in),
            (Some(33.), Some(49.), Some(62.), Some(65.), Some(1.5))
        );
        assert_eq!(c.echo_top, Some((48., false)));
        assert_eq!(c.track.len(), 2);
        assert_eq!(c.past_track.last(), Some(&(c.lon, c.lat)));
        assert_eq!(c.past_track.len(), 10);
        let hail: Vec<_> = data
            .iter()
            .take(3)
            .map(|frame| frame.cells.iter().find(|c| c.id == "H0").unwrap().hail_in)
            .collect();
        assert_eq!(hail, [Some(1.5), Some(2.25), Some(2.)]);
    }
}
