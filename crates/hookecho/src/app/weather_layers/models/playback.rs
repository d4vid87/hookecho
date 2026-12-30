//! A short, repeatable window of native forecast steps from one model run.
//! Only the next step may be in flight. Nothing advances the displayed time
//! until the corresponding grid is decoded and the previous frame has dwelt.
use super::{Frame, Model, Provider, Selection, State};
use chrono::{DateTime, Timelike, Utc};
use std::time::Duration;
use wxdata::clock::Instant;

const STEP: Duration = Duration::from_millis(1000);
const END_HOLD: Duration = Duration::from_millis(1600);

/// Session preference. Changes the dwell time, never the model's native leads.
#[derive(Clone, Copy, Default)]
pub(super) enum Rate {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl Rate {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Slow => "0.5×",
            Self::Normal => "1×",
            Self::Fast => "2×",
        }
    }

    pub(super) fn next(self) -> Self {
        match self {
            Self::Slow => Self::Normal,
            Self::Normal => Self::Fast,
            Self::Fast => Self::Slow,
        }
    }

    fn dwell(self, duration: Duration) -> Duration {
        match self {
            Self::Slow => duration * 2,
            Self::Normal => duration,
            Self::Fast => duration / 2,
        }
    }
}

pub(super) struct Playback {
    pub slot: usize,
    pub run: DateTime<Utc>,
    hours: Vec<u16>,
    lead_in: Vec<u16>,
    index: usize,
    deadline: Option<Instant>,
    shortened: bool,
}

impl Playback {
    fn new(frame: &Frame, slot: usize, now: Instant, rate: Rate) -> Self {
        let key = frame.key;
        let cycle = frame.run.hour();
        let mut hours = key.model.hours(key.product);
        hours.retain(|&h| match key.model.provider() {
            Provider::Regional(m) => m.supports_forecast_hour(cycle, h),
            Provider::Global(m) => m.supports_forecast_hour(cycle, h),
        });
        // EPS requires all 51 members for each step. Keep the download bounded.
        let count = if key.model == Model::EpsMean { 3 } else { 6 };
        let index = hours
            .binary_search(&key.hour)
            .expect("validated forecast hour");
        let start = index.min(hours.len().saturating_sub(count));
        let lead_in = hours[start.saturating_sub(count - 1)..start].to_vec();
        hours.drain(..start);
        hours.truncate(count);
        Self {
            slot,
            run: frame.run,
            hours,
            lead_in,
            index: index - start,
            deadline: Some(now + rate.dwell(STEP)),
            shortened: false,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn hours(&self) -> &[u16] {
        &self.hours
    }

    pub fn playing(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn hour(&self) -> u16 {
        self.hours[self.index]
    }

    fn next(&self) -> usize {
        (self.index + 1) % self.hours.len()
    }

    pub fn status(&self, loading: bool) -> String {
        if self.hours.len() < 2 {
            "Loop unavailable".into()
        } else if loading {
            format!("Loading +{} h…", self.hours[self.next()])
        } else {
            let prefix = if self.shortened { "Partial · " } else { "" };
            format!(
                "{prefix}+{}–{} h",
                self.hours[0],
                self.hours[self.hours.len() - 1]
            )
        }
    }

    // A provider may still be publishing this cycle. Replay the contiguous
    // available hours, without jumping over gaps or silently changing run.
    fn missing(&mut self) {
        self.shortened = true;
        if self.next() == 0 {
            self.hours.remove(0);
            self.index -= 1;
        } else {
            self.hours.truncate(self.index + 1);
            // The selected step can be the newest one published. In that case
            // loop up to it, just as we do at the end of a completed cycle.
            if self.hours.len() == 1 {
                self.hours.splice(0..0, self.lead_in.drain(..));
                self.index = self.hours.len() - 1;
            }
        }
        if self.hours.len() == 1 {
            self.deadline = None;
        }
    }
}

impl State {
    pub(super) fn playing(&self) -> bool {
        self.playback.as_ref().is_some_and(Playback::playing)
    }

    // Keep animation separate from the saved hour. Pause commits the hour
    // under the playhead, but each animation tick is free of settings writes.
    pub(super) fn displayed(&self, key: Selection, slot: usize) -> Selection {
        if let Some(p) = &self.playback {
            if self.selected == Some(key) && p.slot == slot {
                return Selection {
                    hour: p.hour(),
                    ..key
                };
            }
        }
        key
    }

    pub(super) fn toggle_play(&mut self, key: Selection, slot: usize, now: Instant) {
        self.pending = None;
        self.selected = Some(key);
        if let Some(p) = &mut self.playback {
            if p.hours.len() > 1 && p.slot == slot && p.hour() == key.hour {
                p.deadline = if p.playing() {
                    None
                } else {
                    Some(now + self.rate.dwell(STEP))
                };
                return;
            }
        }
        let Some(frame) = self.frame(key) else { return };
        let p = Playback::new(frame, slot, now, self.rate);
        self.cache.retain(|f| {
            f.run == p.run
                && f.key.model == key.model
                && f.key.product == key.product
                && p.hours.contains(&f.key.hour)
        });
        self.playback = Some(p);
    }

    pub(super) fn cancel_loop(&mut self) {
        if let Some(p) = self.playback.take() {
            self.pending = None;
            // Keep the displayed grid when reducing to the manual cache.
            if let Some(i) = self.cache.iter().position(|f| f.key.hour == p.hour()) {
                self.cache.swap(0, i);
            }
            self.cache.truncate(3);
        }
    }

    pub(super) fn accept_step(&mut self, result: Result<Frame, String>) {
        self.pending = None;
        let Some(p) = &mut self.playback else { return };
        if !p.playing() {
            return;
        }
        match result {
            Ok(f)
                if f.run == p.run
                    && Some(f.key)
                        == self.selected.map(|k| Selection {
                            hour: p.hours[p.next()],
                            ..k
                        }) =>
            {
                self.cache.push(f)
            }
            Ok(_) => p.missing(),
            Err(error) => {
                log::warn!(
                    "Model loop stopped extending at +{} h: {error}",
                    p.hours[p.next()]
                );
                p.missing();
            }
        }
    }

    /// Either request the next missing grid, or wake up at the given deadline.
    pub(super) fn tick(&mut self, key: Selection, now: Instant) -> Result<Instant, Selection> {
        let p = self.playback.as_mut().expect("active loop");
        let due = p.deadline.expect("playing");
        let next = Selection {
            hour: p.hours[p.next()],
            ..key
        };
        if !self.cache.iter().any(|f| f.key == next && f.run == p.run) {
            return Err(next);
        }
        if now < due {
            return Ok(due);
        }
        p.index = p.next();
        let delay = if p.next() == 0 { END_HOLD } else { STEP };
        p.deadline = Some(now + self.rate.dwell(delay));
        // Wake again immediately to start prefetching while this frame shows.
        Ok(now)
    }
}
