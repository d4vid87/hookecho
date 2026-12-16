//! Surface observations (METAR) from aviationweather.gov, for station-plot overlays.
//!
//! A bounding-box query returns the current METARs; each becomes a [`SurfaceOb`] the app draws as
//! a station circle (flight-category colored) with a wind barb and temperature / dewpoint. Barb
//! geometry is generated in a unit frame by [`barb_segments`] and rotated to the wind direction at
//! draw time.

use crate::alerts::USER_AGENT;

const METAR_URL: &str = "https://aviationweather.gov/api/data/metar";
const TAF_URL: &str = "https://aviationweather.gov/api/data/taf";

/// One surface observation (station plot).
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceOb {
    pub icao: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub temp_c: Option<f32>,
    pub dewp_c: Option<f32>,
    /// Wind direction (° from north); `None` for variable ("VRB") or calm.
    pub wdir_deg: Option<f32>,
    /// Explicit variable direction. Neither calm nor an omitted direction means VRB.
    pub variable_wind: bool,
    /// Missing speed is not a calm (zero knot) report.
    pub wspd_kt: Option<f32>,
    /// Gust (kt); `None` when the station reported no gust.
    pub wgst_kt: Option<f32>,
    /// Altimeter setting (mb).
    pub altim_mb: Option<f32>,
    /// Reported mean sea-level pressure (hPa), distinct from the altimeter setting.
    pub slp_mb: Option<f32>,
    /// Field elevation (m).
    pub elev_m: Option<f32>,
    /// Observation time (Unix seconds).
    pub obs_time: Option<i64>,
    /// Flight category: VFR / MVFR / IFR / LIFR (empty if unreported).
    pub flt_cat: String,
    /// Significant wave height (ft) — buoys only; airports never report it.
    pub wvht_ft: Option<f32>,
    /// Dominant wave period (s) — buoys only.
    pub dpd_s: Option<f32>,
    pub raw: String,
}

/// Parse an aviationweather.gov METAR JSON array. Tolerant: skips entries missing lat/lon.
pub fn parse(json: &str) -> Vec<SurfaceOb> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    parse_rows(arr)
}

fn parse_rows(arr: &[serde_json::Value]) -> Vec<SurfaceOb> {
    let mut out = Vec::new();
    for m in arr {
        let (Some(lat), Some(lon)) = (num(m, "lat"), num(m, "lon")) else {
            continue;
        };
        let raw = str_of(m, "rawOb");
        let variable_wind = m.get("wdir").and_then(|v| v.as_str()) == Some("VRB") || variable(&raw);
        let wdir_deg = num(m, "wdir")
            .filter(|d| !variable_wind && (0.0..=360.0).contains(d))
            .map(|d| d as f32);
        out.push(SurfaceOb {
            icao: str_of(m, "icaoId"),
            name: str_of(m, "name"),
            lat,
            lon,
            temp_c: num(m, "temp").map(|t| t as f32),
            dewp_c: num(m, "dewp").map(|t| t as f32),
            wdir_deg,
            variable_wind,
            wspd_kt: num(m, "wspd")
                .map(|s| s as f32)
                .filter(|s| (0.0..=300.0).contains(s)),
            wgst_kt: num(m, "wgst").map(|s| s as f32),
            altim_mb: num(m, "altim").map(|s| s as f32),
            slp_mb: num(m, "slp").map(|s| s as f32),
            elev_m: num(m, "elev").map(|s| s as f32),
            obs_time: m.get("obsTime").and_then(|v| v.as_i64()),
            flt_cat: str_of(m, "fltCat"),
            // Waves are a buoy field; airports never report them.
            wvht_ft: None,
            dpd_s: None,
            raw,
        });
    }
    out
}

fn variable(raw: &str) -> bool {
    raw.split_ascii_whitespace()
        .take_while(|s| *s != "RMK")
        .any(|group| group.starts_with("VRB") && (group.ends_with("KT") || group.ends_with("MPS")))
}

fn str_of(m: &serde_json::Value, k: &str) -> String {
    m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn num(m: &serde_json::Value, k: &str) -> Option<f64> {
    m.get(k).and_then(|v| v.as_f64())
}

/// Fetch the METARs within a lat/lon bounding box `(lat0, lon0, lat1, lon1)`. Capped at 200
/// stations. `USER_AGENT` identifies the app to NOAA.
pub async fn fetch_bbox(
    client: &reqwest::Client,
    lat0: f64,
    lon0: f64,
    lat1: f64,
    lon1: f64,
) -> anyhow::Result<Vec<SurfaceOb>> {
    fetch_bbox_window(client, (lat0, lon0, lat1, lon1), None, 200).await
}

/// Recent METARs as issued at or before the selected analysis time.
pub async fn fetch_bbox_at(
    client: &reqwest::Client,
    bounds: (f64, f64, f64, f64),
    at: chrono::DateTime<chrono::Utc>,
) -> anyhow::Result<Vec<SurfaceOb>> {
    fetch_bbox_window(client, bounds, Some((at, 2)), 200).await
}

// The Aviation Weather Center rejects full-precision camera coordinates
// as an invalid bounding box. Four decimals resolve roughly 11 meters.
fn awc_bounds(lat0: f64, lon0: f64, lat1: f64, lon1: f64) -> String {
    format!("{lat0:.4},{lon0:.4},{lat1:.4},{lon1:.4}")
}

async fn fetch_bbox_window(
    client: &reqwest::Client,
    (lat0, lon0, lat1, lon1): (f64, f64, f64, f64),
    window: Option<(chrono::DateTime<chrono::Utc>, u8)>,
    limit: usize,
) -> anyhow::Result<Vec<SurfaceOb>> {
    let bbox = awc_bounds(lat0, lon0, lat1, lon1);
    let mut request = client
        .get(crate::net::fetch_url(METAR_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .query(&[("bbox", bbox.as_str()), ("format", "json")])
        .header("User-Agent", USER_AGENT);
    if let Some((at, hours)) = window {
        request = request.query(&[
            (
                "date",
                at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            ),
            ("hours", hours.to_string()),
        ]);
    }
    let body = request.send().await?.error_for_status()?.text().await?;
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<serde_json::Value> = serde_json::from_str(&body)?;
    let mut obs = parse_rows(&rows);
    obs.truncate(limit);
    Ok(obs)
}

/// Three hours of regional reports for playback. Keep prior reports at each
/// station so stepping to an earlier frame does not require another request.
pub async fn fetch_history(
    client: &reqwest::Client,
    bounds: (f64, f64, f64, f64),
    end: chrono::DateTime<chrono::Utc>,
) -> anyhow::Result<Vec<SurfaceOb>> {
    fetch_bbox_window(client, bounds, Some((end, 3)), 4000).await
}

/// IEM provides a time slice of METAR and SPECI reports. Its ASOS endpoint
/// ignores geographic bounding boxes, so fetch once for all pans in a replay.
pub async fn fetch_archive(
    client: &reqwest::Client,
    end: chrono::DateTime<chrono::Utc>,
) -> anyhow::Result<Vec<SurfaceOb>> {
    let start = end - chrono::Duration::hours(3);
    let url = format!(
        "https://mesonet.agron.iastate.edu/cgi-bin/request/asos.py?data=tmpc&data=dwpc&data=drct&data=sknt&data=gust&data=alti&data=mslp&data=metar&sts={}&ets={}&tz=Etc%2FUTC&format=onlycomma&latlon=yes&elev=yes&missing=M&report_type=3&report_type=4",
        start.format("%Y-%m-%dT%H%%3A%MZ"),
        end.format("%Y-%m-%dT%H%%3A%MZ")
    );
    let body = client
        .get(crate::net::fetch_url(&url))
        .header("User-Agent", USER_AGENT)
        .timeout(crate::net::FEED_TIMEOUT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_archive(&body, start.timestamp(), end.timestamp())
}

fn parse_archive(body: &str, start: i64, end: i64) -> anyhow::Result<Vec<SurfaceOb>> {
    let mut lines = body.lines();
    anyhow::ensure!(
        lines.next()
            == Some("station,valid,lon,lat,elevation,tmpc,dwpc,drct,sknt,gust,alti,mslp,metar"),
        "Invalid IEM station archive"
    );
    let rows = lines
        .filter_map(|line| {
            // The last column is the original report and may itself contain commas.
            let mut cols = line.splitn(13, ',');
            let station = cols.next()?;
            let valid = cols.next()?;
            let lon = cols.next()?.parse::<f64>().ok()?;
            let lat = cols.next()?.parse::<f64>().ok()?;
            // Keep the application's North American extent, including the Aleutians.
            if !(-180.0..=-10.0).contains(&lon) && !(170.0..=180.0).contains(&lon)
                || !(5.0..=85.0).contains(&lat)
            {
                return None;
            }
            let obs_time = chrono::NaiveDateTime::parse_from_str(valid, "%Y-%m-%d %H:%M")
                .ok()?
                .and_utc()
                .timestamp();
            if !(start..end).contains(&obs_time) {
                return None;
            }
            let mut number = || cols.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
            let elev_m = number();
            let temp_c = number();
            let dewp_c = number();
            let dir = number();
            let wspd_kt = number().filter(|v| (0.0..=300.0).contains(v));
            let wgst_kt = number();
            let altim_mb = number().map(|v| v * 33.86389);
            let slp_mb = number();
            let raw = cols.next()?.trim_matches('"');
            let mut words = raw.split_ascii_whitespace();
            // IEM's domestic IDs omit the initial K. Use the transmitted ICAO
            // instead of guessing a prefix for Alaska, Hawaii or Canadian sites.
            let icao = match words.next()? {
                "METAR" | "SPECI" => words.next()?,
                word => word,
            };
            if icao.len() != 4 || !icao.ends_with(station) || station.is_empty() {
                return None;
            }
            let variable_wind = variable(raw);
            Some(SurfaceOb {
                icao: icao.to_owned(),
                name: String::new(),
                lon,
                lat,
                elev_m,
                obs_time: Some(obs_time),
                temp_c,
                dewp_c,
                variable_wind,
                wdir_deg: dir.filter(|v| !variable_wind && (0.0..=360.0).contains(v)),
                wspd_kt,
                wgst_kt,
                altim_mb,
                slp_mb,
                raw: raw.to_owned(),
                flt_cat: String::new(),
                wvht_ft: None,
                dpd_s: None,
            })
        })
        .collect();
    Ok(rows)
}

/// The worldwide cache avoids truncating a national map to the first few
/// hundred stations in the regional API. NOAA updates this file each minute.
pub async fn fetch_latest(client: &reqwest::Client) -> anyhow::Result<Vec<SurfaceOb>> {
    use std::io::Read;
    let bytes = client
        .get(crate::net::fetch_url(
            "https://aviationweather.gov/data/cache/metars.cache.csv.gz",
        ))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let mut csv = String::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(&bytes[..])
            .take(8 << 20)
            .read_to_string(&mut csv)?;
    } else {
        csv = String::from_utf8(bytes.to_vec())?;
    }
    let reports: Vec<_> = csv.lines().filter_map(cache_row).collect();
    anyhow::ensure!(!reports.is_empty(), "No usable reports in the METAR cache");
    Ok(reports)
}

fn cache_row(row: &str) -> Option<SurfaceOb> {
    // AWC quotes the raw report (which may include commas). Remaining fields
    // are numbers or compact codes. Reject layout changes rather than shift columns.
    let (raw, cols) = row.strip_prefix('"')?.split_once("\",")?;
    let c: Vec<_> = cols.split(',').collect();
    if c.len() != 43 || c[0].is_empty() {
        return None;
    }
    let n = |i: usize| c[i].parse::<f32>().ok().filter(|v| v.is_finite());
    let lat = c[2].parse::<f64>().ok()?;
    let lon = c[3].parse::<f64>().ok()?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let variable_wind = variable(raw) || c[6] == "VRB";
    Some(SurfaceOb {
        icao: c[0].into(),
        name: String::new(),
        lat,
        lon,
        obs_time: Some(chrono::DateTime::parse_from_rfc3339(c[1]).ok()?.timestamp()),
        temp_c: n(4),
        dewp_c: n(5),
        variable_wind,
        wdir_deg: n(6).filter(|d| !variable_wind && (0.0..=360.0).contains(d)),
        wspd_kt: n(7).filter(|s| (0.0..=300.0).contains(s)),
        wgst_kt: n(8),
        altim_mb: n(10).map(|inches| inches * 33.86389),
        slp_mb: n(11),
        flt_cat: c[29].into(),
        elev_m: n(42),
        raw: raw.into(),
        wvht_ft: None,
        dpd_s: None,
    })
}

/// Fetch the current TAFs over the same bbox as [`fetch_bbox`], as `ICAO -> raw TAF text`.
///
/// Raw text, not the decoded `fcsts` array: a TAF is written to be read as a TAF, and every pilot
/// and chaser who wants one can already read it. Decoding it into rows would be a second forecast
/// renderer for no extra information.
pub async fn fetch_tafs(
    client: &reqwest::Client,
    lat0: f64,
    lon0: f64,
    lat1: f64,
    lon1: f64,
) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let bbox = awc_bounds(lat0, lon0, lat1, lon1);
    let body = client
        .get(crate::net::fetch_url(TAF_URL))
        .timeout(crate::net::FEED_TIMEOUT)
        .query(&[("bbox", bbox.as_str()), ("format", "json")])
        .header("User-Agent", USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse_tafs(&body))
}

/// Parse the TAF JSON array into `ICAO -> raw text`. Tolerant, like [`parse`]: an entry missing
/// either field is skipped rather than failing the batch.
pub fn parse_tafs(json: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return out;
    };
    for t in v.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let icao = str_of(t, "icaoId");
        let raw = str_of(t, "rawTAF");
        if icao.is_empty() || raw.is_empty() {
            continue;
        }
        // Several bulletins can share a station; `mostRecent` marks the one to keep, and where it
        // is absent the later entry is the newer one.
        let recent = t.get("mostRecent").and_then(|m| m.as_i64()).unwrap_or(1);
        if recent != 0 || !out.contains_key(&icao) {
            out.insert(icao, raw);
        }
    }
    out
}

/// Generate wind-barb segments in a unit frame: origin at the station, shaft along +Y. US
/// convention — pennant/flag = 50 kt, full barb = 10 kt, half barb = 5 kt, rounded to nearest 5.
/// Calm (< 2.5 kt) returns no segments (the caller draws a hollow calm ring instead).
pub fn barb_segments(wspd_kt: f32) -> Vec<([f32; 2], [f32; 2])> {
    if wspd_kt < 2.5 {
        return Vec::new();
    }
    let mut segs = Vec::new();
    // Shaft from the station toward the wind source (drawn +Y here; rotated to wdir by the caller).
    const LEN: f32 = 1.0;
    segs.push(([0.0, 0.0], [0.0, LEN]));

    let mut speed = ((wspd_kt / 5.0).round() * 5.0) as i32;
    let flags = speed / 50;
    speed -= flags * 50;
    let fulls = speed / 10;
    speed -= fulls * 10;
    let halves = speed / 5;

    // Barbs hang off the tip end, marching back toward the station.
    let mut y = LEN;
    const STEP: f32 = 0.16;
    const BARB: f32 = 0.45; // half-length in −X
    for _ in 0..flags {
        // Pennant: a filled triangle, rendered as two outline segments (tip → base, base → shaft).
        let tip = [-BARB, y];
        let base = [0.0, y - STEP];
        segs.push(([0.0, y], tip));
        segs.push((tip, base));
        y -= STEP * 1.3;
    }
    for _ in 0..fulls {
        segs.push(([0.0, y], [-BARB, y + STEP * 0.5]));
        y -= STEP;
    }
    for _ in 0..halves {
        segs.push(([0.0, y], [-BARB * 0.5, y + STEP * 0.25]));
        y -= STEP;
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_uses_a_short_awc_query() {
        assert_eq!(
            awc_bounds(
                31.675612395732188,
                -96.8348979565625,
                34.44647005270522,
                -95.3438335034375
            ),
            "31.6756,-96.8349,34.4465,-95.3438"
        );
    }

    #[test]
    fn taf_parse_keeps_the_most_recent_bulletin() {
        let json = r#"[
            {"icaoId":"KOKC","rawTAF":"TAF KOKC 101120Z old","mostRecent":0},
            {"icaoId":"KOKC","rawTAF":"TAF KOKC 102320Z new","mostRecent":1},
            {"icaoId":"KTIK","rawTAF":"TAF KTIK 110100Z ..."},
            {"icaoId":"KBAD"},
            {"rawTAF":"TAF ... no station"}
        ]"#;
        let tafs = parse_tafs(json);
        assert_eq!(tafs.len(), 2, "entries missing a field are skipped");
        assert!(tafs["KOKC"].contains("new"), "superseded bulletin won");
        assert!(tafs.contains_key("KTIK"));
        assert!(parse_tafs("not json").is_empty());
    }

    #[test]
    fn parses_vrb_wind_and_missing_temp() {
        let json = r#"[
            {"icaoId":"KRQO","lat":35.47,"lon":-98.0,"temp":34,"dewp":19,"wdir":170,"wspd":11,"fltCat":"VFR","rawOb":"METAR KRQO ..."},
            {"icaoId":"KVRB","lat":36.0,"lon":-97.5,"wdir":"VRB","wspd":3,"rawOb":"METAR KVRB ... VRB03KT"}
        ]"#;
        let obs = parse(json);
        assert_eq!(obs.len(), 2);
        assert_eq!(obs[0].icao, "KRQO");
        assert_eq!(obs[0].temp_c, Some(34.0));
        assert_eq!(obs[0].wdir_deg, Some(170.0));
        // VRB wind → no numeric direction; missing temp → None.
        assert_eq!(obs[1].wdir_deg, None);
        assert_eq!(obs[1].temp_c, None);
    }

    #[test]
    fn distinguishes_missing_calm_variable_and_pressure_sources() {
        let obs = parse(
            r#"[
            {"lat":35,"lon":-97,"altim":1003.4},
            {"lat":35,"lon":-97,"wdir":0,"wspd":0,"slp":1002.2},
            {"lat":35,"lon":-97,"wdir":"VRB","wspd":5}
        ]"#,
        );
        assert_eq!(obs[0].wspd_kt, None);
        assert!(!obs[0].variable_wind);
        assert_eq!(obs[0].slp_mb, None);
        assert_eq!(obs[0].altim_mb, Some(1003.4));
        assert_eq!(obs[1].slp_mb, Some(1002.2));
        assert_eq!(obs[1].wspd_kt, Some(0.0));
        assert!(obs[2].variable_wind);
        let row = r#""SPECI CYPH 151822Z AUTO VRB17G22KT 9SM -SN BKN020 OVC074 M03/M06 A2930 RMK SLP925",CYPH,2026-12-15T18:22:00.000Z,58.4700,-78.0800,-3,-6,0,17,22,9,29.30,992.5,,TRUE,,,,,,,-SN,BKN,2000,BKN,3000,OVC,7400,,,MVFR,,,,,,,,,,,,SPECI,24"#;
        let o = cache_row(row).unwrap();
        assert_eq!(o.flt_cat, "MVFR");
        assert!(o.variable_wind);
        assert_eq!(o.wdir_deg, None);
        assert_eq!(o.wgst_kt, Some(22.0));
        assert_eq!(o.slp_mb, Some(992.5));
        assert!((o.altim_mb.unwrap() - 992.2).abs() < 0.1);
    }

    #[test]
    fn iem_archive_uses_report_time_and_actual_icao() {
        let text = "station,valid,lon,lat,elevation,tmpc,dwpc,drct,sknt,gust,alti,mslp,metar
OKC,2024-05-25 22:52,-97.6006,35.3889,397.00,26.67,22.78,150.00,20.00,28.00,29.63,1002.20,KOKC 252252Z 15020G28KT 8SM SCT023 BKN180 OVC250 27/23 A2963 RMK AO2 PK WND 15028/2251 SLP022 OCNL LTGIC DSNT W CB DSNT SW AND W MOV NE T02670228
OUN,2024-05-25 22:45,-97.4708,35.2435,337,27,23,M,3,M,29.66,M,KOUN 252245Z VRB03KT
XXX,2024-05-25 22:50,-97.4,35.2,300,25,20,M,M,M,M,M,M";
        let end = chrono::DateTime::parse_from_rfc3339("2024-05-25T23:00:00Z")
            .unwrap()
            .timestamp();
        let rows = parse_archive(text, end - 3600, end).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].icao, "KOKC");
        assert_eq!(rows[0].obs_time, Some(end - 8 * 60));
        assert_eq!(rows[0].slp_mb, Some(1002.2));
        assert_eq!(rows[0].wspd_kt, Some(20.));
        assert_eq!(rows[0].wgst_kt, Some(28.));
        assert!(rows[1].variable_wind);
        assert_eq!(rows[1].slp_mb, None);
        assert_eq!(
            parse_archive(text, end - 3600, end - 8 * 60).unwrap().len(),
            1
        );
        assert!(parse_archive("upstream failure", end - 3600, end).is_err());
    }

    #[test]
    fn barb_counts() {
        // Calm → nothing.
        assert!(barb_segments(1.0).is_empty());
        // 5 kt → shaft + one half barb.
        assert_eq!(barb_segments(5.0).len(), 2);
        // 20 kt → shaft + two full barbs.
        assert_eq!(barb_segments(20.0).len(), 3);
        // 65 kt → shaft + one flag (2 segs) + one full + one half.
        assert_eq!(barb_segments(65.0).len(), 5);
    }
}
