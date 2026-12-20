//! Prometheus request counters, cache statistics and feed health.

use super::{Server, cached_json, proxy};
use std::sync::atomic::{AtomicU64, Ordering};

/// The route labels `/metrics` reports, in counter order.
const ROUTES: [&str; 9] = [
    "index", "json", "cells", "snapshot", "loop", "metrics", "proxy", "denied", "other",
];
/// One counter per label in [`ROUTES`], bumped on every request in [`super::route`].
///
// ponytail: flat process-lifetime counters, no histograms or per-status buckets; the ceiling is
// "how busy is this box", and a real client-latency question wants the prometheus crate anyway.
static REQUESTS: [AtomicU64; ROUTES.len()] = [const { AtomicU64::new(0) }; ROUTES.len()];

pub(super) fn count(label: &str) {
    if let Some(i) = ROUTES.iter().position(|r| *r == label) {
        REQUESTS[i].fetch_add(1, Ordering::Relaxed);
    }
}

/// A Prometheus label value, escaped. **Trust boundary**: spot names are whatever the user typed
/// into the marker dialog, and a stray quote or newline there would otherwise forge label pairs —
/// or whole metric lines — in the scrape. Backslash first, so it does not double-escape the
/// escapes added after it.
fn escape_label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// The text exposition format, hand-rolled.
///
/// Counters come from [`REQUESTS`]; the gauges are derived on scrape from the same status report
/// `/status.json` serves, so a scrape costs at most one round of feed requests per [`super::JSON_TTL`]
/// and usually costs nothing.
///
// ponytail: the report is read back out of the JSON cache as `serde_json::Value` rather than
// caching the typed `Vec<SpotStatus>` alongside it — one parse of a few KB per scrape. Cache the
// struct if the gauge set ever grows past a handful of fields.
pub(super) fn metrics(server: &Server) -> String {
    let mut out = String::new();
    out.push_str("# HELP hookecho_http_requests_total Requests served, by route.\n");
    out.push_str("# TYPE hookecho_http_requests_total counter\n");
    for (label, n) in ROUTES.iter().zip(&REQUESTS) {
        let n = n.load(Ordering::Relaxed);
        let label = escape_label(label);
        out.push_str(&format!(
            "hookecho_http_requests_total{{route=\"{label}\"}} {n}\n"
        ));
    }

    out.push_str("# HELP hookecho_stats_total Perf counters (wxdata::stats).\n");
    out.push_str("# TYPE hookecho_stats_total counter\n");
    for (label, n) in wxdata::stats::snapshot() {
        let label = escape_label(label);
        out.push_str(&format!(
            "hookecho_stats_total{{counter=\"{label}\"}} {n}\n"
        ));
    }

    // What the proxy cache is actually saving: a hit is an upstream fetch that did not happen.
    let proxy::CacheStats { hits, misses, entries, bytes } = proxy::cache_stats(server);
    out.push_str("# HELP hookecho_proxy_cache_hits_total Proxied responses served without an upstream fetch.\n");
    out.push_str("# TYPE hookecho_proxy_cache_hits_total counter\n");
    out.push_str(&format!("hookecho_proxy_cache_hits_total {hits}\n"));
    out.push_str("# HELP hookecho_proxy_cache_misses_total Proxied responses that needed an upstream fetch.\n");
    out.push_str("# TYPE hookecho_proxy_cache_misses_total counter\n");
    out.push_str(&format!("hookecho_proxy_cache_misses_total {misses}\n"));
    out.push_str("# HELP hookecho_proxy_cache_bytes Bytes the proxy cache is holding.\n");
    out.push_str("# TYPE hookecho_proxy_cache_bytes gauge\n");
    out.push_str(&format!("hookecho_proxy_cache_bytes {bytes}\n"));
    out.push_str("# HELP hookecho_proxy_cache_entries Responses the proxy cache is holding.\n");
    out.push_str("# TYPE hookecho_proxy_cache_entries gauge\n");
    out.push_str(&format!("hookecho_proxy_cache_entries {entries}\n"));

    let Ok(body) = cached_json(server, "/status.json") else {
        // A feed being down is not a reason to fail the scrape — the counters above still answer.
        return out;
    };
    let age = server.status_refresh.age().unwrap_or(0.0);
    let Ok(report) = serde_json::from_slice::<Vec<serde_json::Value>>(&body) else {
        return out;
    };

    out.push_str("# HELP hookecho_spot_temp_c Current temperature at a saved location.\n");
    out.push_str("# TYPE hookecho_spot_temp_c gauge\n");
    for spot in &report {
        let (Some(name), Some(f)) = (
            spot.get("name").and_then(|v| v.as_str()),
            spot.get("temp_f").and_then(|v| v.as_f64()),
        ) else {
            continue;
        };
        let c = (f - 32.0) * 5.0 / 9.0;
        out.push_str(&format!(
            "hookecho_spot_temp_c{{spot=\"{}\"}} {c:.2}\n",
            escape_label(name)
        ));
    }

    out.push_str("# HELP hookecho_spot_alerts Active NWS alerts within a location's radius.\n");
    out.push_str("# TYPE hookecho_spot_alerts gauge\n");
    for spot in &report {
        let (Some(name), Some(alerts)) = (
            spot.get("name").and_then(|v| v.as_str()),
            spot.get("alerts").and_then(|v| v.as_array()),
        ) else {
            continue;
        };
        out.push_str(&format!(
            "hookecho_spot_alerts{{spot=\"{}\"}} {}\n",
            escape_label(name),
            alerts.len()
        ));
    }

    out.push_str("# HELP hookecho_data_age_seconds How stale the reported conditions are.\n");
    out.push_str("# TYPE hookecho_data_age_seconds gauge\n");
    out.push_str(&format!("hookecho_data_age_seconds {age:.1}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{route, test_server};

    #[test]
    fn label_values_cannot_forge_metric_lines() {
        assert_eq!(escape_label("Home"), "Home");
        assert_eq!(
            escape_label("a\"} 1\nhookecho_spot_alerts{spot=\"b"),
            "a\\\"} 1\\nhookecho_spot_alerts{spot=\\\"b"
        );
        // Backslash first, or the escapes below it get escaped twice.
        assert_eq!(escape_label(r#"c:\tmp"#), r"c:\\tmp");
    }

    #[test]
    fn requests_are_counted_by_route() {
        let server = test_server();
        let i = ROUTES.iter().position(|r| *r == "index").unwrap();
        let before = REQUESTS[i].load(Ordering::Relaxed);
        route(&server, "/", "", None, None, false);
        // Counters are process-wide and the test threads share them, so this asserts movement
        // rather than an exact delta — another test routing "/" must not fail this one.
        assert!(REQUESTS[i].load(Ordering::Relaxed) > before);
    }
}
