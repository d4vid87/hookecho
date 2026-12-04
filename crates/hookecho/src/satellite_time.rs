//! Pane-local satellite selection. Runtime catalogs are deliberately not persisted.
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Selection {
    pub follow_radar: bool,
    pub time: Option<DateTime<Utc>>,
    /// Stable basemap slug that supplied `time`; older saved selections have no source.
    pub source_slug: Option<String>,
}
impl Default for Selection {
    fn default() -> Self {
        Self {
            follow_radar: true,
            time: None,
            source_slug: None,
        }
    }
}
impl Selection {
    /// A manual time from another product's cadence is not a valid selection here. Reset once
    /// for older saved selections with no source identity as well.
    pub fn bind_source(&mut self, slug: &str) {
        if self.source_slug.as_deref() == Some(slug) { return; }
        self.follow_radar = true;
        self.time = None;
        self.source_slug = Some(slug.to_owned());
    }

    pub fn selected_for_pane(
        &self,
        frames: &[DateTime<Utc>],
        radar: Option<DateTime<Utc>>,
        forecast_now: Option<DateTime<Utc>>,
        linked: bool,
    ) -> Option<DateTime<Utc>> {
        if linked && !self.follow_radar {
            if let Some(target) = self.time {
                return nearest(frames, target);
            }
        }
        match forecast_now {
            Some(now) => self.selected_forecast(frames, now),
            None => self.selected(frames, radar),
        }
    }

    pub fn selected(
        &self,
        frames: &[DateTime<Utc>],
        radar: Option<DateTime<Utc>>,
    ) -> Option<DateTime<Utc>> {
        if self.follow_radar {
            match radar {
                Some(time) => nearest(frames, time),
                None => frames.last().copied(),
            }
        } else {
            self.time.filter(|time| frames.contains(time)).or_else(|| {
                if self.time.is_none() {
                    frames.last().copied()
                } else {
                    None
                }
            })
        }
    }

    /// Forecast maps lead with the next advertised valid period, rather than the most distant
    /// frame or the radar-time nearest-neighbor rule used for observed imagery.
    pub fn selected_forecast(
        &self,
        frames: &[DateTime<Utc>],
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        if self.follow_radar || self.time.is_none() {
            frames.iter().copied().find(|t| *t >= now).or_else(|| frames.last().copied())
        } else {
            self.time.filter(|time| frames.contains(time))
        }
    }
}

/// Reject imagery more than thirty minutes from the loaded radar scan.
pub fn nearest(frames: &[DateTime<Utc>], radar: DateTime<Utc>) -> Option<DateTime<Utc>> {
    nearest_within(frames, radar, 1_800_000)
}

fn nearest_within(frames: &[DateTime<Utc>], target: DateTime<Utc>, max_offset_ms: u64) -> Option<DateTime<Utc>> {
    frames
        .iter()
        .copied()
        .min_by_key(|frame| (*frame - target).num_milliseconds().unsigned_abs())
        .filter(|frame| (*frame - target).num_milliseconds().unsigned_abs() <= max_offset_ms)
}

#[derive(Default)]
pub struct Catalog {
    pub times: Vec<DateTime<Utc>>,
    pub imagery_ready: bool,
    pub imagery_incomplete: bool,
    pub style: Option<crate::tiles::BasemapStyle>,
    pub hour: Option<i64>,
    pub requested_at: Option<wxdata::clock::Instant>,
    pub rx: Option<std::sync::mpsc::Receiver<Vec<DateTime<Utc>>>>,
    pub abort: Option<futures_util::future::AbortHandle>,
    /// Pane-local imagery playback, separate from the radar-volume transport.
    pub playing: bool,
    pub last_advance: Option<wxdata::clock::Instant>,
    /// Last fully uploaded timed imagery frame. Keep its time coupled to its tiles while loading.
    pub displayed: Option<DateTime<Utc>>,
    pub skipped_at: Option<wxdata::clock::Instant>,
}

impl Catalog {
    pub fn playback_window(&self, style: crate::tiles::BasemapStyle, now: DateTime<Utc>) -> &[DateTime<Utc>] {
        if style.ndfd_layer().is_some() {
            &self.times
        } else if style == crate::tiles::BasemapStyle::ImergRate && self.hour.is_none() {
            // Satellite rainfall arrives later than the live radar window.
            &self.times[self.times.len().saturating_sub(8)..]
        } else {
            loop_window(&self.times, now, self.hour)
        }
    }

    pub fn cancel_request(&mut self) {
        if let Some(handle) = self.abort.take() { handle.abort(); }
        self.rx = None;
    }
}

impl Drop for Catalog {
    fn drop(&mut self) { self.cancel_request(); }
}

/// Advance one advertised frame, wrapping to the oldest only after the newest is displayed.
pub fn next_loop_frame(frames: &[DateTime<Utc>], current: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    if frames.len() < 2 { return None; }
    let i = current.and_then(|time| frames.iter().position(|frame| *frame == time));
    Some(frames[i.map_or(0, |i| (i + 1) % frames.len())])
}

pub(crate) struct TilePacing {
    pub elapsed: std::time::Duration,
    pub interval: std::time::Duration,
    pub end_hold: std::time::Duration,
}

/// Return the next frame to present and the one exact time worth fetching ahead.
pub(crate) fn tile_playback(
    frames: &[DateTime<Utc>],
    displayed: Option<DateTime<Utc>>,
    initial: Option<DateTime<Utc>>,
    pacing: TilePacing,
    ready: impl Fn(DateTime<Utc>) -> bool,
    failed: impl Fn(DateTime<Utc>) -> bool,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    use std::time::Duration;
    let TilePacing { elapsed, interval, end_hold } = pacing;
    let requested = initial.filter(|time| frames.contains(time));
    let next = requested.or_else(|| next_loop_frame(frames, displayed));
    if let Some(target) = requested {
        // A scrub followed by Play should still present that selected scan. Keep the
        // painted frame during the transfer; failed requests can use the normal skip path.
        if !ready(target) && !failed(target) {
            return (None, Some(target));
        }
    }
    let Some(next) = next else { return (None, None); };
    if elapsed < interval {
        return (None, Some(next));
    }
    if ready(next) {
        return (Some(next), next_loop_frame(frames, Some(next)));
    }
    let extra = interval.min(Duration::from_millis(500));
    let deadline = interval + extra;
    if elapsed < deadline {
        return (None, Some(next));
    }
    let start = frames.iter().position(|time| *time == next).unwrap();
    if let Some(time) = frames.iter().cycle().skip(start + 1).take(frames.len() - 1)
        .copied().find(|time| Some(*time) != displayed && ready(*time))
    {
        if displayed.is_some_and(|shown| time < shown) && elapsed < end_hold {
            // A later advertised scan may still arrive. The last usable scan gets the same
            // end hold as a fully cached loop, and a forward scan wins as soon as it is ready.
            return (None, Some(if failed(next) { time } else { next }));
        }
        return (Some(time), next_loop_frame(frames, Some(time)));
    }
    // Probe the first time still fetching or eligible for a retry if none is ready.
    let candidate = frames.iter().cycle().skip(start).take(frames.len()).copied()
        .find(|time| Some(*time) != displayed && !failed(*time)).unwrap_or(next);
    (None, Some(candidate))
}

/// Keep automatic playback inside the current catalog window. A live catalog may contain 48
/// frames; wrapping to its oldest can cross the four-hour archive boundary and discard itself.
/// Archive catalogs loop inside their selected hour for the same reason.
pub fn loop_window(
    frames: &[DateTime<Utc>],
    now: DateTime<Utc>,
    archive_hour: Option<i64>,
) -> &[DateTime<Utc>] {
    let (start, end) = if let Some(hour) = archive_hour {
        (
            frames.partition_point(|frame| frame.timestamp().div_euclid(3600) < hour),
            frames.partition_point(|frame| frame.timestamp().div_euclid(3600) <= hour),
        )
    } else {
        let cutoff = now - chrono::Duration::hours(3);
        (frames.partition_point(|frame| *frame < cutoff), frames.len())
    };
    let start = start.max(end.saturating_sub(8));
    &frames[start..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(elapsed: std::time::Duration, interval: std::time::Duration) -> TilePacing {
        TilePacing { elapsed, interval, end_hold: std::time::Duration::from_secs(2) }
    }

    #[test]
    fn canada_plays_the_ready_successor_or_holds_for_one_capped_interval() {
        use std::time::Duration;
        let frames = [0, 360, 720].map(|s| DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap());
        let [shown, missing, ready] = frames;
        let interval = Duration::from_secs(1);
        let decision = |elapsed, next_ready| {
            tile_playback(&frames, Some(shown), None, clock(Duration::from_millis(elapsed), interval),
                |time| time == ready || (next_ready && time == missing), |time| time == missing)
        };
        assert_eq!(decision(999, true), (None, Some(missing)));
        assert_eq!(decision(1000, true), (Some(missing), Some(ready)));
        assert_eq!(decision(1499, false), (None, Some(missing)));
        assert_eq!(decision(1500, false), (Some(ready), Some(shown)));
        assert_eq!(
            tile_playback(&frames, Some(shown), None, clock(Duration::from_millis(1500), interval), |_| false, |time| time == missing),
            (None, Some(ready))
        );
    }

    #[test]
    fn play_after_manual_seek_prioritizes_the_requested_time_over_the_ordinary_successor() {
        let frames = [0, 360, 720].map(|s| DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap());
        let [shown, other, requested] = frames;
        let delay = std::time::Duration::from_millis(125);
        let decide = |ready_requested, failed_requested| tile_playback(&frames, Some(shown),
            Some(requested), clock(std::time::Duration::from_secs(1), delay),
            |t| t == other || (t == requested && ready_requested), |t| t == requested && failed_requested);
        assert_eq!(decide(false, false), (None, Some(requested)));
        assert_eq!(decide(true, false), (Some(requested), Some(shown)));
        assert_eq!(decide(false, true).0, Some(other));
    }

    #[test]
    fn tiled_loop_holds_the_last_usable_frame_when_its_final_tiles_are_missing() {
        let frames = [0, 360, 720].map(|s| DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap());
        let [oldest, shown, last] = frames;
        let decide = |ms, recovered| tile_playback(&frames, Some(shown), None,
            clock(std::time::Duration::from_millis(ms), std::time::Duration::from_millis(125)),
            |time| time == oldest || (recovered && time == last), |_| false);
        assert_eq!(decide(250, false), (None, Some(last)));
        assert_eq!(decide(1999, false), (None, Some(last)));
        assert_eq!(decide(500, true).0, Some(last));
        assert_eq!(decide(2000, false).0, Some(oldest));
    }

    #[test]
    fn canada_cold_playback_can_skip_a_failed_first_frame() {
        use std::time::Duration;
        let frames = [0, 360].map(|s| DateTime::from_timestamp(1_700_000_000 + s, 0).unwrap());
        let [bad, good] = frames;
        let decision = |elapsed, good_ready| tile_playback(
            &frames, None, Some(bad), clock(Duration::from_millis(elapsed), Duration::from_millis(200)),
            |time| time == good && good_ready, |time| time == bad,
        );
        assert_eq!(decision(399, false), (None, Some(bad)));
        assert_eq!(decision(400, false), (None, Some(good)));
        assert_eq!(decision(400, true), (Some(good), Some(bad)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn superseding_catalog_cancels_only_its_shared_read_consumer() {
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        struct Dropped(Arc<AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) { self.0.store(true, Ordering::SeqCst); }
        }
        let pool = Arc::new(wxdata::shared_read::Pool::<Vec<u8>>::default());
        let dropped = Arc::new(AtomicBool::new(false));
        let spawner = crate::rt::Spawner::new(tokio::runtime::Handle::current());
        let mut catalog = Catalog::default();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, received) = tokio::sync::oneshot::channel();
        let request_pool = pool.clone();
        let request_dropped = dropped.clone();
        catalog.abort = Some(spawner.spawn_abortable(async move {
            request_pool.read("catalog".into(), async move {
                let _guard = Dropped(request_dropped);
                let _ = started.send(());
                received.await.unwrap();
                Ok(vec![1])
            }).await.unwrap();
        }));
        ready.await.unwrap();
        let mut peer = Box::pin(pool.read("catalog".into(), async { panic!("duplicate read") }));
        assert!(futures_util::poll!(peer.as_mut()).is_pending());
        catalog.cancel_request();
        tokio::task::yield_now().await;
        assert!(!dropped.load(Ordering::SeqCst), "the peer pane still needs the shared request");
        release.send(()).unwrap();
        assert_eq!(&*peer.await.unwrap(), &[1]);
        assert!(dropped.load(Ordering::SeqCst));

        let (started, ready) = tokio::sync::oneshot::channel();
        let request_dropped = Arc::new(AtomicBool::new(false));
        let observed = request_dropped.clone();
        catalog.abort = Some(spawner.spawn_abortable(async move {
            let _guard = Dropped(request_dropped);
            let _ = started.send(());
            std::future::pending::<()>().await;
        }));
        ready.await.unwrap();
        drop(catalog);
        tokio::task::yield_now().await;
        assert!(observed.load(Ordering::SeqCst), "closing the final pane drops obsolete work");
    }

    #[test]
    fn forecast_selection_starts_with_next_valid_period_and_honors_manual_step() {
        let now = DateTime::parse_from_rfc3339("2026-10-15T05:00:00Z").unwrap().with_timezone(&Utc);
        let frames = [
            DateTime::parse_from_rfc3339("2026-10-15T00:00:00Z").unwrap().with_timezone(&Utc),
            DateTime::parse_from_rfc3339("2026-10-15T12:00:00Z").unwrap().with_timezone(&Utc),
            DateTime::parse_from_rfc3339("2026-10-16T00:00:00Z").unwrap().with_timezone(&Utc),
        ];
        let mut selected = Selection::default();
        assert_eq!(selected.selected_forecast(&frames, now), Some(frames[1]));
        selected.follow_radar = false;
        selected.time = Some(frames[2]);
        assert_eq!(selected.selected_forecast(&frames, now), Some(frames[2]));
    }
    #[test]
    fn independent_cursors_and_missing_manual_frames() {
        let start = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let frames = [start, start + chrono::Duration::minutes(10)];
        let first = Selection {
            follow_radar: false,
            time: Some(frames[0]),
            source_slug: None,
        };
        let second = Selection {
            follow_radar: false,
            time: Some(frames[1]),
            source_slug: None,
        };
        assert_eq!(first.selected(&frames, Some(frames[1])), Some(frames[0]));
        assert_eq!(second.selected(&frames, Some(frames[0])), Some(frames[1]));
        assert_eq!(first.selected(&frames[1..], None), None);
        assert_eq!(
            Selection::default().selected(&frames, Some(start + chrono::Duration::minutes(8))),
            Some(frames[1])
        );
        assert_eq!(Selection::default().selected(&[], Some(start)), None);
        let saved = serde_json::to_string(&second).unwrap();
        assert_eq!(serde_json::from_str::<Selection>(&saved).unwrap(), second);
        assert_eq!(
            serde_json::from_str::<Selection>("{}").unwrap(),
            Selection::default()
        );
    }

    #[test]
    fn linked_products_resolve_the_same_request_against_their_own_catalogs() {
        let target = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let mut follower = Selection::default();
        follower.bind_source("goes-c13");
        follower.follow_radar = false;
        follower.time = Some(target);
        let nearest = target + chrono::Duration::minutes(5);
        let distant = target + chrono::Duration::hours(1);
        follower.bind_source("goes-c13");
        assert_eq!(follower.source_slug.as_deref(), Some("goes-c13"));
        assert_eq!(follower.selected_for_pane(&[nearest, distant], Some(distant), None, true), Some(nearest));
        assert_eq!(follower.selected_for_pane(&[distant], Some(distant), None, true), None);
        assert_eq!(follower.selected_for_pane(&[nearest, distant], Some(distant), None, false), None);
    }

    #[test]
    fn imagery_loop_advances_only_through_advertised_frames() {
        let first = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let frames = [first, first + chrono::Duration::minutes(5), first + chrono::Duration::minutes(10)];
        assert_eq!(next_loop_frame(&frames, Some(frames[0])), Some(frames[1]));
        assert_eq!(next_loop_frame(&frames, Some(frames[2])), Some(frames[0]));
        assert_eq!(next_loop_frame(&frames, Some(first - chrono::Duration::hours(1))), Some(frames[0]));
        assert_eq!(next_loop_frame(&frames[..1], Some(first)), None);
    }

    #[test]
    fn imagery_loop_stays_inside_live_or_archive_catalog_window() {
        let start: DateTime<Utc> = "2026-10-14T20:00:00Z".parse().unwrap();
        let frames: Vec<_> = (0..60).map(|i| start + chrono::Duration::minutes(i * 5)).collect();
        let now = start + chrono::Duration::hours(5);
        let live = loop_window(&frames, now, None);
        assert_eq!(live.len(), 8);
        assert_eq!(live[0], frames[52]);
        assert_eq!(next_loop_frame(live, live.last().copied()), Some(live[0]));
        let archive_hour = start.timestamp().div_euclid(3600) + 2;
        let archive = loop_window(&frames, now, Some(archive_hour));
        assert_eq!(archive.len(), 8);
        assert!(archive.iter().all(|frame| frame.timestamp().div_euclid(3600) == archive_hour));
    }

    #[test]
    fn manual_time_never_snaps_to_a_different_source_cadence() {
        let dwd_time: DateTime<Utc> = "2026-10-15T00:05:00Z".parse().unwrap();
        let eccc_frames = [
            "2026-10-15T00:00:00Z".parse().unwrap(),
            "2026-10-15T00:06:00Z".parse().unwrap(),
        ];
        let manual = Selection { follow_radar: false, time: Some(dwd_time), source_slug: None };
        assert_eq!(manual.selected(&eccc_frames, None), None);
        let expired = Selection { time: Some(dwd_time - chrono::Duration::hours(2)), ..manual };
        assert_eq!(expired.selected(&eccc_frames, None), None);
    }

    #[test]
    fn changing_imagery_source_discards_foreign_manual_time() {
        let old: DateTime<Utc> = "2026-10-15T00:05:00Z".parse().unwrap();
        let mut selection = Selection { follow_radar: false, time: Some(old), source_slug: Some("dwd-radar-wn".into()) };
        selection.bind_source("eccc-radar-rain");
        assert!(selection.follow_radar);
        assert_eq!(selection.time, None);
        assert_eq!(selection.source_slug.as_deref(), Some("eccc-radar-rain"));
        selection.follow_radar = false;
        selection.time = Some(old);
        selection.bind_source("eccc-radar-rain");
        assert_eq!(selection.time, Some(old), "same-source manual selection is preserved");
        let mut legacy: Selection = serde_json::from_str(r#"{"follow_radar":false,"time":"2026-10-15T00:05:00Z"}"#).unwrap();
        legacy.bind_source("eccc-radar-rain");
        assert!(legacy.follow_radar);
        assert_eq!(legacy.time, None);
    }
}
