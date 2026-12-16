//! NOAA/CIMSS ProbSevere v3 — per-storm machine-learning probabilities of severe hazards.
//!
//! Feed: <https://mrms.ncep.noaa.gov/ProbSevere/PROBSEVERE/> (public, ~2-min cadence).
//! A GeoJSON FeatureCollection of storm-object polygons whose properties carry integer percent
//! probabilities: `ProbSevere`, `ProbTor`, `ProbHail`, `ProbWind`. Decoded into the shared
//! [`GeoFeature`] so it draws + hit-tests like the alert/outlook layers; the storm's dominant
//! probability drives its color and the map badge (via `title`).

use crate::overlay::{for_each_feature, polygons_of, FeatureKind, GeoFeature};

const PROBSEVERE_DIR: &str = "https://mrms.ncep.noaa.gov/ProbSevere/PROBSEVERE/";

/// Fetch the latest ProbSevere FeatureCollection.
pub async fn fetch_probsevere(client: &reqwest::Client) -> anyhow::Result<Vec<GeoFeature>> {
    // The directory index lists timestamped files; the last one is newest.
    let index = client
        .get(crate::net::fetch_url(PROBSEVERE_DIR))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", crate::alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let file = latest_file(&index)
        .ok_or_else(|| anyhow::anyhow!("no ProbSevere file in directory index"))?;
    let body = client
        .get(crate::net::fetch_url(&format!("{PROBSEVERE_DIR}{file}")))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", crate::alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_probsevere(&body)
}

/// Pick the newest `MRMS_PROBSEVERE_*.json` from an Apache directory listing (lexical max = newest,
/// since names are zero-padded `YYYYMMDD_HHMMSS`).
fn latest_file(index: &str) -> Option<String> {
    index
        .split(['"', '<', '>'])
        .filter(|s| s.starts_with("MRMS_PROBSEVERE_") && s.ends_with(".json"))
        .max()
        .map(str::to_string)
}

/// Color ramp for a dominant probability percent: 0 green → 50 yellow → 100 red.
fn prob_color(pct: u8) -> [u8; 3] {
    let t = (pct as f32 / 100.0).clamp(0.0, 1.0);
    if t < 0.5 {
        let k = t / 0.5;
        [(60.0 + k * 195.0) as u8, 200, 60]
    } else {
        let k = (t - 0.5) / 0.5;
        [255, (200.0 - k * 160.0) as u8, (60.0 - k * 20.0) as u8]
    }
}

/// Parse a ProbSevere FeatureCollection into colored, badged [`GeoFeature`]s.
pub fn parse_probsevere(json: &str) -> anyhow::Result<Vec<GeoFeature>> {
    let mut out = Vec::new();
    for_each_feature(json, |geom, props| {
        let num = |k: &str| {
            props
                .get(k)
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u8>().ok())
        };
        let severe = num("ProbSevere").unwrap_or(0);
        let tor = num("ProbTor").unwrap_or(0);
        let hail = num("ProbHail").unwrap_or(0);
        let wind = num("ProbWind").unwrap_or(0);
        let dominant = severe.max(tor).max(hail).max(wind);
        let id = props.get("ID").and_then(|v| v.as_str()).unwrap_or("");
        let rgb = prob_color(dominant);
        // Badge shows the dominant probability; the storm's leading hazard tags it.
        let lead = [
            ("Tor", tor),
            ("Hail", hail),
            ("Wind", wind),
            ("Svr", severe),
        ]
        .into_iter()
        .max_by_key(|&(_, p)| p)
        .map(|(l, _)| l)
        .unwrap_or("Svr");
        let title = format!("{lead} {dominant}%");
        let detail = format!(
            "ProbSevere storm {id}\nSevere: {severe}%\nTornado: {tor}%\nHail: {hail}%\nWind: {wind}%",
        );
        for poly in polygons_of(geom) {
            out.push(GeoFeature {
                rings: poly,
                fill: [rgb[0], rgb[1], rgb[2], 22],
                stroke: [rgb[0], rgb[1], rgb[2], 235],
                kind: FeatureKind::ProbSevere,
                title: title.clone(),
                detail: detail.clone(),
                alert: None,
            });
        }
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_probsevere_features() {
        let json = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[-97.5,35.0],[-97.4,35.0],[-97.4,35.1],[-97.5,35.1],[-97.5,35.0]]]},
             "properties":{"ID":"12345","ProbSevere":"78","ProbTor":"12","ProbHail":"64","ProbWind":"40"}}
        ]}"#;
        let f = parse_probsevere(json).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].kind, FeatureKind::ProbSevere);
        // Dominant = ProbSevere 78 → badge "Svr 78%".
        assert_eq!(f[0].title, "Svr 78%");
        assert!(f[0].detail.contains("Tornado: 12%"));
        assert_eq!(f[0].rings[0].len(), 5);
    }

    #[test]
    fn latest_file_picks_newest() {
        let idx = r#"<a href="MRMS_PROBSEVERE_20260719_000042.json">x</a>
                     <a href="MRMS_PROBSEVERE_20260719_000442.json">y</a>
                     <a href="MRMS_PROBSEVERE_20260718_235839.json">z</a>"#;
        assert_eq!(
            latest_file(idx).as_deref(),
            Some("MRMS_PROBSEVERE_20260719_000442.json")
        );
    }
}

/// One NOAA object. Missing fields remain absent, even for a zero-valued neighbor.
#[derive(Clone, Debug)]
pub struct Storm {
    pub id: String,
    pub center: [f64; 2],
    /// Any severe, hail, damaging wind and tornado during the next hour.
    pub probabilities: [Option<f64>; 4],
    /// MRMS and lightning diagnostics for the same object, plus HRRR environment.
    pub signals: [Option<f64>; 8],
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub valid: chrono::DateTime<chrono::Utc>,
    pub storms: Vec<Storm>,
}

fn number(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|v| v.is_finite() && *v > -9000.)
}

fn snapshot(body: &str) -> anyhow::Result<Snapshot> {
    let doc: serde_json::Value = serde_json::from_str(body)?;
    let valid = chrono::NaiveDateTime::parse_from_str(
        doc["validTime"].as_str().unwrap_or(""),
        "%Y%m%d_%H%M%S UTC",
    )?
    .and_utc();
    let features = doc["features"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Missing storm list"))?;
    let mut ids = std::collections::HashSet::new();
    let mut duplicates = std::collections::HashSet::new();
    let mut storms: Vec<_> = features
        .iter()
        .filter_map(|f| {
            let p = &f["properties"];
            let id = p["ID"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| p["ID"].as_u64().map(|n| n.to_string()))?;
            if id.is_empty() {
                return None;
            }
            if !ids.insert(id.clone()) {
                duplicates.insert(id);
                return None;
            }
            let center = [number(&p["MLON"])?, number(&p["MLAT"])?];
            if center[0].abs() > 180. || center[1].abs() > 90. {
                return None;
            }
            let probabilities = ["ProbSevere", "ProbHail", "ProbWind", "ProbTor"].map(|key| {
                number(&p[key])
                    .or_else(|| number(&f["models"][key.to_ascii_lowercase()]["PROB"]))
                    .filter(|v| (0.0..=100.).contains(v))
            });
            let signals = [
                "COMPREF",
                "EchoTop_50",
                "FLASH_RATE",
                "MAXLLAZ",
                "MESH",
                "MLCAPE",
                "MLCIN",
                "EBSHEAR",
            ]
            .map(|key| {
                number(&p[key]).filter(|v| {
                    if key == "MLCIN" {
                        *v <= 0. && *v > -999.
                    } else {
                        *v >= 0.
                    }
                })
            });
            Some(Storm {
                id,
                center,
                probabilities,
                signals,
            })
        })
        .collect();
    storms.retain(|s| !duplicates.contains(&s.id));
    anyhow::ensure!(
        features.is_empty() || !storms.is_empty(),
        "No unambiguous storm coordinates in feed"
    );
    Ok(Snapshot { valid, storms })
}

/// Missing cycles, reused IDs, and ambiguous joins must never imply a continuous track.
pub fn track<'a>(
    frames: &'a [Snapshot],
    id: &str,
) -> Vec<(chrono::DateTime<chrono::Utc>, &'a Storm)> {
    let mut history = Vec::new();
    let mut next: Option<(&Snapshot, &Storm)> = None;
    for f in frames.iter().rev() {
        let Some(s) = f.storms.iter().find(|s| s.id == id) else {
            break;
        };
        if let Some((newer, new)) = next {
            let dt = (newer.valid - f.valid).num_seconds();
            if !(1..=180).contains(&dt)
                || (s.center[0] - new.center[0]).abs() > 0.5
                || (s.center[1] - new.center[1]).abs() > 0.5
            {
                break;
            }
        }
        history.push((f.valid, s));
        next = Some((f, s));
    }
    history.reverse();
    history
}

/// Only load on request. Reuse earlier snapshots during automatic refresh.
pub async fn recent(
    http: &reqwest::Client,
    mut prior: Vec<Snapshot>,
) -> anyhow::Result<Vec<Snapshot>> {
    use futures_util::{stream, StreamExt};
    let index = http
        .get(crate::net::fetch_url(PROBSEVERE_DIR))
        .timeout(crate::net::FEED_TIMEOUT)
        .header("User-Agent", crate::alerts::USER_AGENT)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let mut names: Vec<_> = index
        .split('"')
        .filter_map(|s| {
            let stamp = s.strip_prefix("MRMS_PROBSEVERE_")?.strip_suffix(".json")?;
            let at = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d_%H%M%S")
                .ok()?
                .and_utc();
            Some((at, s.to_owned()))
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    let latest = names
        .last()
        .ok_or_else(|| anyhow::anyhow!("Storm index unavailable"))?
        .0;
    let files: Vec<_> = names
        .into_iter()
        .rev()
        .take(7)
        .filter(|(t, _)| !prior.iter().any(|s| s.valid == *t))
        .collect();
    prior.retain(|s| s.valid <= latest && (latest - s.valid).num_seconds() <= 720);
    let mut jobs = stream::iter(files.into_iter().map(|(at, name)| {
        let http = http.clone();
        async move {
            let body = http
                .get(crate::net::fetch_url(&format!("{PROBSEVERE_DIR}{name}")))
                .timeout(crate::net::FEED_TIMEOUT)
                .header("User-Agent", crate::alerts::USER_AGENT)
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?
                .text()
                .await
                .ok()?;
            let frame = snapshot(&body).ok()?;
            (frame.valid == at).then_some(frame)
        }
    }))
    .buffered(2);
    while let Some(frame) = jobs.next().await {
        if let Some(f) = frame {
            prior.push(f);
        }
    }
    prior.sort_by_key(|s| s.valid);
    anyhow::ensure!(
        prior.last().is_some_and(|s| s.valid == latest),
        "Latest NOAA storm frame unavailable"
    );
    Ok(prior)
}

#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn gaps_unknowns_and_mergers_are_not_trends() {
        let body = r#"{"validTime":"20261215_055041 UTC","features":[{"properties":{"ID":"9","MLAT":34,"MLON":-102,"ProbSevere":"0","ProbTor":-999,"MLCIN":"-15"},"models":{"probhail":{"PROB":"42"}}}]}"#;
        let snap = snapshot(body).unwrap();
        assert_eq!(
            snap.storms[0].probabilities,
            [Some(0.), Some(42.), None, None]
        );
        assert_eq!(snap.storms[0].signals[6], Some(-15.));
        let mut older = snap.clone();
        older.valid -= chrono::Duration::minutes(2);
        assert_eq!(track(&[older.clone(), snap.clone()], "9").len(), 2);
        older.valid -= chrono::Duration::minutes(2);
        assert_eq!(track(&[older, snap.clone()], "9").len(), 1);
        assert_eq!(track(&[snap], "10").len(), 0);
        assert!(snapshot(&body.replace("[{", "[{\"properties\":{\"ID\":\"9\"}},{")).is_err());
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    #[ignore = "live NOAA storm snapshots"]
    async fn live_storm_history() {
        let frames = recent(&reqwest::Client::new(), Vec::new()).await.unwrap();
        eprintln!(
            "{} snapshots, latest {}",
            frames.len(),
            frames.last().unwrap().valid
        );
        assert!(frames.len() > 1);
    }
}
