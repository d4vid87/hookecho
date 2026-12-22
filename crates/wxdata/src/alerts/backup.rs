//! NOAA's independent WWA map service. The storm layer supplies precise warning polygons,
//! the zone layer supplies county watches and advisories. Neither provides full CAP text.
use super::{build_alert, cap_id, map_url, polygons_of, AlertInfo, GeoFeature};
use crate::{overlay::AlertProvenance, task::timeout};
use chrono::{DateTime, Utc};
use std::{collections::HashSet, future::Future, time::Duration};

const SOURCE: &str = "NOAA map backup";
const FIELDS: &str = "objectid,cap_id,prod_type,wfo,issuance,onset,ends,expiration,idp_filedate";
const STORMS: u8 = 0;
const ZONES: u8 = 1;

/// Map-only records lack CAP text, revision history and reliable alert escalation metadata.
pub fn is_map_backup(alert: &AlertInfo) -> bool {
    alert
        .provenance
        .as_ref()
        .is_some_and(|p| p.distribution == SOURCE)
}

/// WWA normally refreshes every five minutes. Reject stuck services and future snapshots.
/// The GIS file timestamp applies to the snapshot, independently of each alert's issue time.
pub(super) fn fresh(millis: i64, now: DateTime<Utc>) -> bool {
    (-5 * 60_000..=15 * 60_000).contains(&now.timestamp_millis().saturating_sub(millis))
}

fn append(
    feature: geojson::Feature,
    excluded: &[&str],
    now: DateTime<Utc>,
    out: &mut Vec<GeoFeature>,
) {
    let (Some(geometry), Some(props)) = (feature.geometry, feature.properties) else {
        return;
    };
    let get = |k: &str| props.get(k).and_then(|v| v.as_str()).unwrap_or("").trim();
    let event = get("prod_type");
    let id = cap_id(get("cap_id"));
    if id.is_empty()
        || event.is_empty()
        || excluded.contains(&event)
        || !props
            .get("idp_filedate")
            .and_then(|v| v.as_i64())
            .is_some_and(|ms| fresh(ms, now))
    {
        return;
    }
    // Use the same event styling and earlier-of-ends-and-expiration semantics as the CAP path.
    let cap = serde_json::json!({
        "id": id, "event": event, "sent": get("issuance"), "expires": get("expiration"),
        "onset": get("onset"), "ends": get("ends")
    });
    let Some((kind, rgb, _, mut alert)) = build_alert(cap.as_object().unwrap()) else {
        return;
    };
    if alert.expires.is_none_or(|end| end <= now) || alert.sent_at.is_none_or(|issue| issue > now) {
        return;
    }
    alert.provenance = Some(AlertProvenance::new(SOURCE, get("wfo")));
    alert.source = None;
    for rings in polygons_of(&geometry.value) {
        if rings.first().is_none_or(|ring| ring.len() < 3)
            || !rings
                .iter()
                .flatten()
                .all(|[lon, lat]| (-180.0..=180.0).contains(lon) && (-90.0..=90.0).contains(lat))
        {
            continue;
        }
        out.push(GeoFeature {
            rings,
            fill: [rgb[0], rgb[1], rgb[2], 45],
            stroke: [rgb[0], rgb[1], rgb[2], 235],
            kind,
            title: event.into(),
            detail: format!("{event}\n{SOURCE} · Bulletin text unavailable"),
            alert: Some(alert.clone()),
        });
    }
}

async fn layer<Fut: Future<Output = anyhow::Result<String>>>(
    fetch: &impl Fn(String) -> Fut,
    layer: u8,
    excluded: &[&str],
    out: &mut Vec<GeoFeature>,
) -> anyhow::Result<()> {
    let url = map_url(layer, FIELDS, excluded)?;
    let mut offset = 0;
    let mut seen = HashSet::new();
    loop {
        let body = fetch(format!("{url}&resultOffset={offset}")).await?;
        let page: geojson::FeatureCollection = serde_json::from_str(&body)?;
        let more = page.foreign_members.is_some_and(|fields| {
            fields
                .get("exceededTransferLimit")
                .or_else(|| fields.get("properties")?.get("exceededTransferLimit"))
                .and_then(|flag| flag.as_bool())
                == Some(true)
        });
        let count = page.features.len();
        let now = Utc::now();
        let before = seen.len();
        for feature in page.features {
            // Multiple counties can have one CAP id, so deduplicate pages by object id only.
            let oid = feature
                .properties
                .as_ref()
                .and_then(|p| p.get("objectid"))
                .and_then(|id| id.as_i64());
            if oid.is_some_and(|oid| !seen.insert(oid)) {
                continue;
            }
            append(feature, excluded, now, out);
        }
        if !more {
            return Ok(());
        }
        anyhow::ensure!(seen.len() > before, "WWA pagination made no progress");
        offset += count;
        crate::task::yield_now().await;
    }
}

pub(super) async fn storm_polygons<Fut: Future<Output = anyhow::Result<String>>>(
    fetch: &impl Fn(String) -> Fut,
) -> anyhow::Result<Vec<GeoFeature>> {
    let mut storms = Vec::new();
    timeout(
        Duration::from_secs(10),
        layer(fetch, STORMS, &[], &mut storms),
    )
    .await??;
    Ok(storms)
}

pub(super) async fn load<Fut: Future<Output = anyhow::Result<String>>>(
    fetch: &impl Fn(String) -> Fut,
    excluded: &[&str],
    inline: impl FnOnce(&[GeoFeature]),
    budget: Duration,
) -> anyhow::Result<Vec<GeoFeature>> {
    // Keep completed pages on a late timeout. A broken layer must not block the other one.
    let mut storms = Vec::new();
    let mut zones = Vec::new();
    let warnings = async {
        let result = timeout(
            budget.min(Duration::from_secs(10)),
            layer(fetch, STORMS, excluded, &mut storms),
        )
        .await;
        if !storms.is_empty() {
            inline(&storms);
        }
        result
    };
    let counties = timeout(budget, layer(fetch, ZONES, excluded, &mut zones));
    let (storm_result, zone_result) = futures_util::future::join(warnings, counties).await;
    for (layer, result) in [(STORMS, storm_result), (ZONES, zone_result)] {
        if let Err(error) = result.and_then(|r| r) {
            log::warn!("NOAA map backup layer {layer} incomplete: {error}");
        }
    }
    let precise: HashSet<_> = storms
        .iter()
        .filter_map(|f| f.alert.as_ref().map(|a| a.id.as_str()))
        .collect();
    zones.retain(|f| {
        f.alert
            .as_ref()
            .is_some_and(|a| !precise.contains(a.id.as_str()))
    });
    storms.extend(zones);
    let now = Utc::now();
    storms.retain(|f| {
        f.alert
            .as_ref()
            .and_then(|a| a.expires)
            .is_some_and(|end| end > now)
    });
    anyhow::ensure!(!storms.is_empty(), "no usable current NOAA alert polygons");
    Ok(storms)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{
        alerts::{collect_alerts, ALERTS_URL, STATUS_ZONE_BUDGET},
        overlay::FeatureKind,
    };
    use serde_json::{json, Value};

    fn row(oid: i64, id: &str, event: &str) -> Value {
        let now = Utc::now();
        json!({"type":"Feature","geometry":{"type":"Polygon",
            "coordinates":[[[-98.,35.],[-97.,35.],[-97.,36.],[-98.,35.]]]},
            "properties":{"objectid":oid, "prod_type":event, "wfo":"KOUN",
                "idp_filedate":now.timestamp_millis(), "cap_id":id,
                "issuance":now - chrono::TimeDelta::minutes(20),
                "expiration":now + chrono::TimeDelta::hours(1),
                "ends":" "}})
    }

    fn page(rows: Vec<Value>, more: bool) -> String {
        json!({"type":"FeatureCollection","features":rows,"properties":{"exceededTransferLimit":more}}).to_string()
    }

    #[tokio::test(start_paused = true)]
    async fn hung_primary_uses_both_layers_filters_and_preserves_multipart_alerts() {
        let mut progress = None;
        let mut previewed = false;
        let client = reqwest::Client::new();
        let run = collect_alerts(
            &client,
            &[],
            &["Flood Watch"],
            |preview| {
                assert_eq!(preview.len(), 1);
                assert_eq!(preview[0].kind, FeatureKind::Warning);
                previewed = true;
            },
            &mut progress,
            Some(STATUS_ZONE_BUDGET),
            |url| async move {
                if url == ALERTS_URL {
                    return std::future::pending().await;
                }
                assert!(url.starts_with(super::super::WWA_URL));
                assert!(url.contains("Flood+Watch"));
                if url.contains("/0/query") {
                    return Ok(page(
                        vec![row(
                            1,
                            "https://api.weather.gov/alerts/urgent",
                            "Tornado Warning",
                        )],
                        false,
                    ));
                }
                if url.ends_with("resultOffset=0") {
                    Ok(page(
                        vec![
                            row(1, "urgent", "Tornado Warning"),
                            row(2, "watch", "Tornado Watch"),
                        ],
                        true,
                    ))
                } else {
                    assert!(url.ends_with("resultOffset=2"));
                    Ok(page(
                        vec![
                            row(2, "watch", "Tornado Watch"),
                            row(3, "watch", "Tornado Watch"),
                            row(4, "wind", "Wind Advisory"),
                            row(5, "optional", "Flood Watch"),
                        ],
                        false,
                    ))
                }
            },
        );
        assert!(!tokio::time::timeout(Duration::from_secs(24), run)
            .await
            .unwrap()
            .unwrap());
        assert!(previewed);
        let features = progress.unwrap();
        assert_eq!(
            features.iter().map(|f| f.kind).collect::<Vec<_>>(),
            [
                FeatureKind::Warning,
                FeatureKind::Watch,
                FeatureKind::Watch,
                FeatureKind::Advisory
            ]
        );
        let warning = features[0].alert.as_ref().unwrap();
        assert_eq!(warning.id, "urgent");
        assert!(is_map_backup(warning));
        assert!(!warning.nws_inline && warning.description.is_empty() && warning.source.is_none());
        assert_eq!(
            warning.provenance.as_ref().unwrap().issuer.as_deref(),
            Some("KOUN")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn http_error_then_stalled_page_keeps_completed_alerts_with_limited_coverage() {
        let mut progress = None;
        let client = reqwest::Client::new();
        let run = collect_alerts(
            &client,
            &[],
            &[],
            |_| {},
            &mut progress,
            Some(STATUS_ZONE_BUDGET),
            |url| async move {
                if url == ALERTS_URL {
                    anyhow::bail!("503");
                }
                if url.contains("/0/query") {
                    return Ok(json!({"error":{"code":500}}).to_string());
                }
                if url.ends_with("resultOffset=0") {
                    return Ok(page(vec![row(42, "wind", "Wind Advisory")], true));
                }
                std::future::pending().await
            },
        );
        assert!(!tokio::time::timeout(Duration::from_secs(24), run)
            .await
            .unwrap()
            .unwrap());
        assert_eq!(progress.unwrap()[0].title, "Wind Advisory");
    }

    #[tokio::test]
    async fn stale_or_broken_feeds_never_report_success_or_a_false_clear() {
        let client = reqwest::Client::new();
        let now = Utc::now();
        let expired = now - chrono::TimeDelta::hours(1);
        let mut old = row(1, "stale", "Winter Storm Warning");
        old["properties"]["idp_filedate"] = json!(expired.timestamp_millis());
        let mut ended = row(2, "expired", "Tornado Warning");
        ended["properties"]["ends"] = json!(expired);
        let mut malformed = row(3, "missing expiry", "Wind Advisory");
        malformed["properties"]["expiration"] = json!("");
        let mut future = row(4, "future", "Tornado Watch");
        future["properties"]["issuance"] = json!(now + chrono::TimeDelta::hours(1));
        let invalid = page(vec![old, ended, malformed, future], false);
        let mut stale = row(1, "old", "Wind Advisory");
        stale["properties"] = json!({"id":"old","event":"Wind Advisory","status":"Actual"});
        for bad in [
            "malformed".into(),
            page(vec![], false),
            json!({"type":"FeatureCollection","features":[stale],"updated":expired}).to_string(),
        ] {
            let mut progress = None;
            let response = collect_alerts(
                &client,
                &[],
                &[],
                |_| panic!("invalid preview"),
                &mut progress,
                None,
                |url| {
                    std::future::ready(Ok(if url == ALERTS_URL {
                        bad.clone()
                    } else {
                        invalid.clone()
                    }))
                },
            )
            .await;
            assert!(response.is_err() && progress.is_none());
        }
    }

    #[tokio::test]
    async fn a_valid_primary_never_requests_backup() {
        let mut progress = None;
        let client = reqwest::Client::new();
        let mut current = row(1, "new", "Tornado Warning");
        current["properties"] =
            json!({"id":"new","event":"Tornado Warning","status":"Actual","description":"Details"});
        let complete = collect_alerts(
            &client,
            &[],
            &[],
            |_| {},
            &mut progress,
            None,
            |url| {
                assert_eq!(url, ALERTS_URL);
                std::future::ready(Ok(page(vec![current.clone()], false)))
            },
        )
        .await
        .unwrap();
        let alert = progress.unwrap().pop().unwrap().alert.unwrap();
        assert!(complete && alert.nws_inline && !is_map_backup(&alert));
        assert_eq!(alert.description, "Details");
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn fetches_live_wwa_when_primary_unavailable() {
        let client = reqwest::Client::new();
        let mut progress = None;
        let complete = collect_alerts(
            &client,
            &[],
            &super::super::OPTIONAL_EVENTS,
            |_| {},
            &mut progress,
            None,
            |url| {
                let client = &client;
                async move {
                    if url == ALERTS_URL {
                        anyhow::bail!("simulated NWS outage");
                    }
                    super::super::get_alerts(client, &url)
                        .await
                        .inspect_err(|error| eprintln!("{error:?}"))
                }
            },
        )
        .await
        .unwrap();
        let features = progress.unwrap();
        assert!(!complete && !features.is_empty());
        assert!(features
            .iter()
            .all(|f| f.alert.as_ref().is_some_and(is_map_backup)));
        eprintln!("fetched {} live NOAA backup polygons", features.len());
    }
}
