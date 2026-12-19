//! JSON endpoints for radar products, health and point queries.

use super::images::Frame;
use super::{JSON_TTL, STARTED, Server, cached_json};
use std::time::Instant;

/// `GET /cells.json?site=KTLX` — every SCIT storm cell the radar's own algorithms are tracking.
///
/// The same four Level 3 products the storm-attributes table reads, in the same fields, plus the
/// position and forecast track a map needs. What `/status.json` cannot answer: it speaks for
/// saved locations, and "what storms exist near this radar" is a different question.
pub(super) fn cells_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let site = crate::cloud::param(query, "site").unwrap_or_else(|| "KTLX".to_string());
    if !site.chars().all(|c| c.is_ascii_alphanumeric()) {
        anyhow::bail!("bad site");
    }
    let site = site.to_ascii_uppercase();
    let key = format!("/cells.json?{site}");
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < JSON_TTL)
    {
        return Ok(hit.1.clone());
    }
    let cells = server
        .rt
        .block_on(wxdata::level3::fetch_cells(&server.http, &site));
    let body = serde_json::to_vec(&serde_json::json!({
        "site": site,
        "cells": cells.iter().map(cell_json).collect::<Vec<_>>(),
    }))?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

/// One cell on the wire. Hand-written rather than derived: the wire format is a promise to
/// whatever is polling this, and it should not move because a struct field was renamed.
fn cell_json(c: &wxdata::level3::Cell) -> serde_json::Value {
    serde_json::json!({
        "id": c.title,
        "lon": c.lon,
        "lat": c.lat,
        "azimuth_deg": c.az_deg,
        "range_nm": c.range_nm,
        "movement_deg": c.mvt_deg,
        "movement_kt": c.mvt_kt,
        "max_dbz": c.max_dbz,
        "top_kft": c.top_kft,
        "vil": c.vil,
        "poh": c.poh,
        "posh": c.posh,
        "hail_in": c.hail_in,
        "tvs": c.tvs,
        "meso": c.meso,
        "track": c.track.iter().map(|t| serde_json::json!({
            "minutes": t.minutes,
            "lon": t.lon,
            "lat": t.lat,
        })).collect::<Vec<_>>(),
    })
}

/// `GET /health.json` — is this instance actually answering with fresh data?
///
/// A container that is up but has not reached a feed in an hour looks exactly like a healthy one
/// from the outside, which is the failure worth catching. Ages are in seconds; `null` means that
/// answer has never been built in this process.
pub(super) fn health_json(server: &Server) -> anyhow::Result<Vec<u8>> {
    // Ask for a status build if nothing has yet, so a fresh container reports on real feeds
    // rather than on never having tried.
    let feeds_ok = cached_json(server, "/status.json").is_ok();
    let body = serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": STARTED.get().map(|t| t.elapsed().as_secs()),
        "spots": server.spots.len(),
        "feeds_ok": feeds_ok,
        "status_age_secs": server.status_refresh.age(),
        "snapshot_cached": server
            .cache
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.starts_with("/snapshot.png"))
            .count(),
    }))?;
    Ok(body)
}

pub(super) fn products_json() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "radar_sites": wxdata::sites::sites().iter().map(|site| serde_json::json!({
            "id": site.id,
            "city": site.city,
            "state": site.state,
            "lat": site.latitude,
            "lon": site.longitude,
            "elevation_m": site.elevation_meters,
        })).collect::<Vec<_>>(),
        "radar_products": crate::products::PRODUCTS.iter().map(|product| serde_json::json!({
            "id": product.short,
            "name": product.name,
            "units": product.moment.units(),
        })).collect::<Vec<_>>(),
        "mrms_products": wxdata::mrms::DESCRIPTORS.iter().map(|field| serde_json::json!({
            "id": field.id.0,
            "name": field.display_name,
            "units": field.units,
        })).collect::<Vec<_>>(),
    }))
    .expect("static product catalog serializes")
}

fn selected_radar_object(
    server: &Server,
    query: &str,
) -> anyhow::Result<(Frame, wxdata::level2::Identifier)> {
    let frame = Frame::parse(query)?;
    let requested = crate::cloud::param(query, "time")
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map(|time| time.with_timezone(&chrono::Utc))
                .map_err(|_| anyhow::anyhow!("time must be RFC3339"))
        })
        .transpose()?;
    let date = match crate::cloud::param(query, "date") {
        Some(value) => chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
            .map_err(|_| anyhow::anyhow!("date must be YYYY-MM-DD"))?,
        None => requested
            .map(|time| time.date_naive())
            .unwrap_or_else(|| chrono::Utc::now().date_naive()),
    };
    let objects = server
        .rt
        .block_on(wxdata::level2::list_volumes(&frame.site, date))?;
    let object = match requested {
        Some(time) => objects
            .into_iter()
            .filter_map(|object| object.date_time().map(|at| (object, (at - time).abs())))
            .min_by_key(|(_, distance)| *distance)
            .map(|(object, _)| object),
        None => objects.into_iter().next_back(),
    }
    .ok_or_else(|| anyhow::anyhow!("no radar volumes for {} on {date}", frame.site))?;
    Ok((frame, object))
}

pub(super) fn frame_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let (frame, object) = selected_radar_object(server, query)?;
    Ok(serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "site": frame.site,
        "product": frame.moment.short_name(),
        "units": frame.moment.units(),
        "tilt_index": frame.tilt,
        "source_object": object.name(),
        "valid_time": object.date_time(),
        "classification": "observed",
    }))?)
}

pub(super) fn probe_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let lon: f64 = crate::cloud::param(query, "lon")
        .ok_or_else(|| anyhow::anyhow!("lon is required"))?
        .parse()?;
    let lat: f64 = crate::cloud::param(query, "lat")
        .ok_or_else(|| anyhow::anyhow!("lat is required"))?
        .parse()?;
    anyhow::ensure!(
        lon.is_finite()
            && lat.is_finite()
            && (-180.0..=180.0).contains(&lon)
            && (-90.0..=90.0).contains(&lat),
        "invalid probe coordinate"
    );
    let (frame, object) = selected_radar_object(server, query)?;
    let source_object = object.name().to_string();
    let scan = server
        .rt
        .block_on(wxdata::level2::download_scan(object, crate::paths::cache_dir()))?;
    let sample = wxdata::level2::sample_native(
        &scan,
        frame.moment,
        frame.tilt,
        lon,
        lat,
    )
    .ok_or_else(|| anyhow::anyhow!("point is outside the selected radar sweep"))?;
    Ok(serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "site": frame.site,
        "product": frame.moment.short_name(),
        "units": frame.moment.units(),
        "tilt_index": frame.tilt,
        "source_object": source_object,
        "valid_time": sample.collected_at,
        "lon": lon,
        "lat": lat,
        "value": sample.value,
        "below_threshold": sample.below_threshold,
        "range_folded": sample.folded,
        "azimuth_deg": sample.azimuth_deg,
        "ground_range_km": sample.ground_range_km,
        "beam_height_ft": sample.beam_height_ft,
        "gate_spacing_km": sample.gate_spacing_km,
        "sampling": "nearest native radial and gate",
    }))?)
}
