//! National Blend QMD 24-hour liquid-equivalent precipitation, sampled by exact interval.
use anyhow::{ensure, Result};
use chrono::{DateTime, Duration, Utc};

#[derive(Clone)]
pub struct Blend {
    pub run: DateTime<Utc>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub inches: [f64; 3],
    pub over_half_pct: f64,
    pub over_one_pct: f64,
}

fn range(idx: &str, run: DateTime<Utc>, fh: i64, product: &str) -> Option<(u64, Option<u64>)> {
    let period = if fh % 24 == 0 {
        format!("{}-{} day", fh / 24 - 1, fh / 24)
    } else {
        format!("{}-{} hour", fh - 24, fh)
    };
    let key = format!(
        ":d={}:APCP:surface:{period} acc fcst:{product}",
        run.format("%Y%m%d%H")
    );
    let mut rows = idx.lines();
    let line = rows.find(|row| {
        row.split_once(&key)
            .is_some_and(|(_, tail)| tail.is_empty() || tail.starts_with(':'))
    })?;
    let start = line.split(':').nth(1)?.parse().ok()?;
    let end = rows.find_map(|s| {
        s.split(':')
            .nth(1)?
            .parse::<u64>()
            .ok()
            .filter(|v| *v > start)
    })?;
    Some((start, Some(end)))
}

pub async fn fetch(http: &reqwest::Client, point: [f64; 2]) -> Result<Blend> {
    let now = Utc::now().timestamp();
    let step = 21600;
    let start = DateTime::from_timestamp((now / step + 1) * step, 0).unwrap();
    let end = start + Duration::hours(24);
    for back in 1..=4 {
        let run = start - Duration::hours(back * 6);
        let fh = (end - run).num_hours();
        let base=format!("https://noaa-nbm-grib2-pds.s3.amazonaws.com/blend.{}/qmd/blend.t{}z.qmd.f{fh:03}.co.grib2", run.format("%Y%m%d/%H"),run.format("%H"));
        let res = http
            .get(crate::net::fetch_url(&format!("{base}.idx")))
            .timeout(crate::net::FEED_TIMEOUT)
            .header("User-Agent", crate::alerts::USER_AGENT)
            .send()
            .await?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let idx = res.error_for_status()?.text().await?;
        let keys = [
            "10% level",
            "50% level",
            "90% level",
            "prob >12.7",
            "prob >25.4",
        ];
        let Some(ranges) = keys
            .iter()
            .map(|k| range(&idx, run, fh, k))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let mut values = [0.; 5];
        for (out, r) in values.iter_mut().zip(ranges) {
            *out = crate::model_point::sample(http, &base, r, point, run, end).await?;
        }
        let [lo, mid, hi, half, one] = values;
        ensure!(
            lo >= 0.
                && lo <= mid
                && mid <= hi
                && hi < 3000.
                && one >= 0.
                && one <= half
                && half <= 100.,
            "invalid NBM distribution"
        );
        return Ok(Blend {
            run,
            start,
            end,
            inches: [lo / 25.4, mid / 25.4, hi / 25.4],
            over_half_pct: half,
            over_one_pct: one,
        });
    }
    anyhow::bail!("No complete NBM precipitation cycle for this interval")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_interval_and_threshold() {
        let idx="1:10:d=2026121418:APCP:surface:18-30 hour acc fcst:prob >12.7:prob fcst 255/255\n2:20:d=2026121418:APCP:surface:6-30 hour acc fcst:prob >12.7:prob fcst 255/255\n3:30:d=2026121418:APCP:surface:6-30 hour acc fcst:10% level\n4:40:x";
        let run = "2026-12-14T18:00:00Z".parse().unwrap();
        assert_eq!(range(idx, run, 30, "prob >12.7"), Some((20, Some(30))));
        assert_eq!(range(idx, run, 30, "10% level"), Some((30, Some(40))));
        assert!(range(idx, run, 30, "prob >12").is_none());
        assert!(range(idx, run, 36, "10% level").is_none());
    }
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    #[ignore = "live NBM GRIB ranges"]
    async fn live_blend() {
        let v = fetch(&reqwest::Client::new(), [-122.3, 47.6])
            .await
            .unwrap();
        eprintln!(
            "{} {:?} {} {}",
            v.run, v.inches, v.over_half_pct, v.over_one_pct
        );
        assert_eq!(v.end - v.start, Duration::hours(24));
    }
}
