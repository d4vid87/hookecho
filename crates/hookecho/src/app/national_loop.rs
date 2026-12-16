//! Playback for the five National Overview leads. The longest lead selects
//! the cycle, since shorter leads may already exist on a newer, partial run.
use super::{lean_modes::FORECAST_HOURS, HookEchoApp, OverlaySource, RequestLane};
use crate::render::{FieldLayer::Hrrr, MrmsUpload};
use chrono::{DateTime, Utc};
use std::time::Duration;
use wxdata::{clock::Instant, field::FieldFrame, mrms::MrmsField};

pub(super) const LANE: RequestLane = RequestLane::Feed("HRRR forecast loop");
const COUNT: usize = FORECAST_HOURS.len();
const CACHE_LIFE: Duration = Duration::from_secs(600);

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Loading {
        completed: usize,
        pending: bool,
    },
    Playing(Instant),
    Paused,
    Unavailable,
}

struct Frame {
    hour: u8,
    grid: FieldFrame,
    upload: MrmsUpload,
    palette_gen: u64,
}

#[derive(Default)]
pub(super) struct ForecastLoop {
    phase: Phase,
    frames: Vec<Frame>,
    loaded: Option<Instant>,
}

impl ForecastLoop {
    pub(super) fn active(&self) -> bool {
        matches!(self.phase, Phase::Loading { .. } | Phase::Playing(_))
    }

    pub(super) fn progress(&self) -> Option<usize> {
        match self.phase {
            Phase::Loading { completed, .. } => Some(completed),
            _ => None,
        }
    }

    pub(super) fn unavailable(&self) -> bool {
        matches!(self.phase, Phase::Unavailable)
    }

    pub(super) fn frame_count(&self) -> usize {
        self.frames.len()
    }

    fn run(&self) -> Option<DateTime<Utc>> {
        self.frames.first()?.grid.stamp.run_time
    }

    fn request_hour(&self) -> Option<u8> {
        let i = self.progress()?;
        // Descending order also anchors to the longest available lead if
        // the final hour could not be fetched.
        FORECAST_HOURS.iter().rev().nth(i).copied()
    }

    fn next_request(&mut self) -> Option<OverlaySource> {
        let hour = self.request_hour()?;
        let run = self.run();
        let Phase::Loading { pending, .. } = &mut self.phase else {
            return None;
        };
        if *pending {
            return None;
        }
        *pending = true;
        Some(OverlaySource::HrrrLoop(hour, run))
    }

    pub(super) fn finish_request(&mut self) {
        if let Phase::Loading { completed, pending } = &mut self.phase {
            *pending = false;
            *completed += 1;
        }
    }

    fn retain_future(&mut self, now: DateTime<Utc>) {
        self.frames.retain(|f| f.grid.stamp.valid_time > now);
    }

    fn next_hour(&mut self, hour: u8, now: Instant) -> Option<u8> {
        let index = match self.phase {
            Phase::Loading {
                completed: COUNT, ..
            } => {
                self.loaded = Some(now);
                self.frames.iter().position(|f| f.hour == hour).unwrap_or(0)
            }
            Phase::Playing(deadline)
                if now >= deadline || !self.frames.iter().any(|f| f.hour == hour) =>
            {
                self.frames.iter().position(|f| f.hour > hour).unwrap_or(0)
            }
            _ => return None,
        };
        let next = self.frames.get(index)?.hour;
        let hold = if index + 1 == self.frames.len() {
            1800
        } else {
            1200
        };
        self.phase = Phase::Playing(now + Duration::from_millis(hold));
        Some(next)
    }
}

impl HookEchoApp {
    pub(super) fn clear_national_loop(&mut self) {
        self.pause_national_loop();
        self.national_loop = ForecastLoop::default();
    }

    pub(super) fn pause_national_loop(&mut self) {
        if self.national_loop.progress().is_some() {
            self.overlay_requests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .cancel(&LANE);
            self.national_loop = ForecastLoop::default();
        } else if self.national_loop.active() {
            self.national_loop.phase = Phase::Paused;
        }
    }

    pub(super) fn play_national_loop(&mut self) {
        self.national_timeline.pinned_run = None;
        self.national_loop.retain_future(Utc::now());
        if self
            .national_loop
            .loaded
            .is_some_and(|t| t.elapsed() < CACHE_LIFE)
            && self.national_loop.frames.len() >= 2
        {
            self.national_loop.phase = Phase::Playing(Instant::now());
        } else {
            self.national_loop = ForecastLoop {
                phase: Phase::Loading {
                    completed: 0,
                    pending: false,
                },
                ..Default::default()
            };
        }
    }

    // A request for a single hour may still be in flight when Play is pressed.
    // Keep that grid visible until the complete set is ready, then take ownership.
    pub(super) fn cache_national_hour(&mut self, grid: FieldFrame, display: Option<MrmsField>) {
        let Some(hour) = self.national_loop.request_hour() else {
            return;
        };
        let Some(run) = grid.stamp.run_time else {
            return;
        };
        if self.national_loop.run().is_some_and(|r| r != run)
            || grid.stamp.valid_time != run + chrono::Duration::hours(hour.into())
            || grid.stamp.valid_time <= Utc::now()
        {
            return;
        }
        let upload = self.field_upload(Hrrr, display.as_ref().unwrap_or_else(|| grid.field()));
        self.national_loop.frames.push(Frame {
            hour,
            grid,
            upload,
            palette_gen: self.palettes.gen,
        });
        self.national_loop.frames.sort_by_key(|f| f.hour);
    }

    pub(super) fn select_national_hour(&mut self, hour: u8) {
        self.pause_national_loop();
        if !self
            .national_loop
            .loaded
            .is_some_and(|t| t.elapsed() < CACHE_LIFE)
            || !self.show_national_hour(hour)
        {
            self.national_loop = ForecastLoop::default();
            self.hrrr_fcst_hour = hour;
            if !self.national_forecast_ready() {
                self.hrrr_fetched_hour = None;
            }
        }
    }

    fn show_national_hour(&mut self, hour: u8) -> bool {
        let Some(frame) = self
            .national_loop
            .frames
            .iter()
            .find(|f| f.hour == hour && f.grid.stamp.valid_time > Utc::now())
        else {
            return false;
        };
        if self.national_loop.loaded != self.hrrr_last_fetch {
            // The first frame replaces any pending single-hour request and
            // resolves its failure state, even after returning from live radar.
            let lane = RequestLane::Field(Hrrr);
            let mut requests = self
                .overlay_requests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(generation) = requests.start(lane.clone(), 0) {
                requests.finish(&lane, generation, None, Some(frame.grid.stamp.valid_time));
            }
        }
        self.hrrr_fcst_hour = hour;
        self.hrrr_fetched_hour = Some(hour);
        self.hrrr_last_fetch = self.national_loop.loaded;
        self.hrrr_run = frame.grid.stamp.run_time;
        self.hrrr_valid = Some(frame.grid.stamp.valid_time);
        let state = self.fields.entry(Hrrr).or_default();
        // Both the native field and the packed pixels are Arc-backed. The usual
        // national palette refresh also handles cached frames from an older LUT.
        state.frame = Some(frame.grid.clone());
        state.metadata = Some((frame.grid.grid.clone(), frame.grid.stamp.clone()));
        state.national_upload = Some((frame.palette_gen, frame.upload.clone()));
        state.pending = Some(frame.upload.clone());
        true
    }

    pub(super) fn advance_national_loop(&mut self, ctx: &egui::Context) {
        if matches!(self.national_loop.phase, Phase::Idle) {
            return;
        }
        if !self.national_forecast()
            || self
                .national_loop
                .loaded
                .is_some_and(|t| t.elapsed() >= CACHE_LIFE)
        {
            let restart = self.national_forecast() && self.national_loop.active();
            self.clear_national_loop();
            if !restart {
                return;
            }
            self.play_national_loop();
        }
        if !self.national_loop.active() {
            return;
        }
        if let Some(source) = self.national_loop.next_request() {
            self.spawn_overlay(ctx, source);
            return;
        }
        if self.national_loop.progress().is_some_and(|i| i < COUNT) {
            return;
        }
        self.national_loop.retain_future(Utc::now());
        if self.national_loop.frames.len() < 2 {
            self.national_loop.phase = Phase::Unavailable;
            self.national_loop.frames.clear();
            return;
        }
        let now = Instant::now();
        if let Some(hour) = self.national_loop.next_hour(self.hrrr_fcst_hour, now) {
            self.show_national_hour(hour);
        }
        if let Phase::Playing(next) = self.national_loop.phase {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{mrms_upload, Moment};
    use crate::colormap::default_table;

    fn frame(run: DateTime<Utc>, hour: u8) -> Frame {
        let forecast = wxdata::hrrr::HrrrForecast {
            run,
            fcst_hour: hour,
            field: MrmsField {
                nx: 1,
                ny: 1,
                values: vec![25.],
                lon_west: -96.,
                lon_east: -95.,
                lat_north: 39.,
                lat_south: 38.,
                time: run + chrono::Duration::hours(i64::from(hour)),
            },
        };
        Frame {
            hour,
            upload: mrms_upload(&forecast.field, default_table(Moment::Reflectivity)),
            grid: forecast.into_reflectivity_frame(),
            palette_gen: 0,
        }
    }

    #[test]
    fn forecast_load_pins_one_run_and_never_duplicates_a_pending_request() {
        let mut playback = ForecastLoop {
            phase: Phase::Loading {
                completed: 0,
                pending: false,
            },
            ..Default::default()
        };
        assert!(matches!(
            playback.next_request(),
            Some(OverlaySource::HrrrLoop(18, None))
        ));
        assert!(playback.next_request().is_none());
        // A missing +18h can still start a consistent loop at the next longest lead.
        playback.finish_request();
        assert!(matches!(
            playback.next_request(),
            Some(OverlaySource::HrrrLoop(12, None))
        ));
        let run = DateTime::from_timestamp(0, 0).unwrap();
        playback.frames.push(frame(run, 12));
        playback.finish_request();
        for lead in [9, 6, 3] {
            assert!(
                matches!(playback.next_request(), Some(OverlaySource::HrrrLoop(h, Some(t))) if h == lead && t == run)
            );
            playback.finish_request();
        }
        assert!(playback.next_request().is_none());
    }

    #[test]
    fn playback_skips_gaps_wraps_and_holds_the_last_frame() {
        let run = DateTime::from_timestamp(0, 0).unwrap();
        let mut playback = ForecastLoop {
            phase: Phase::Loading {
                completed: COUNT,
                pending: false,
            },
            frames: [3, 6, 12, 18].map(|h| frame(run, h)).into(),
            ..Default::default()
        };
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(playback.next_hour(6, start), Some(6));
        assert_eq!(playback.next_hour(6, at(1199)), None);
        assert_eq!(playback.next_hour(6, at(1200)), Some(12));
        assert_eq!(playback.next_hour(12, at(2400)), Some(18));
        assert_eq!(playback.next_hour(18, at(4199)), None);
        assert_eq!(playback.next_hour(18, at(4200)), Some(3));
        playback.retain_future(run + chrono::Duration::hours(3));
        assert_eq!(playback.next_hour(3, at(4201)), Some(6));
        playback.phase = Phase::Paused;
        assert_eq!(playback.next_hour(6, at(8000)), None);
    }
}
