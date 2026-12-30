//! Archive timeline / playback state for one map pane.
//!
//! Unifies live and archive under a single playhead: `following` pins the head to the newest
//! volume (live), and scrubbing/stepping un-pins it to browse a fixed list of volumes for the
//! selected UTC day. The app turns the current [`Timeline::current`] identifier into a decoded
//! volume (via an LRU cache + background download); this type is pure playback bookkeeping.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, Timelike, Utc};
use wxdata::clock::Instant;
use wxdata::level2::Identifier;

/// Availability refers to decoded radar frames, never merely a successful network response.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum FrameStatus { Unloaded, Downloading, Decoding, Ready, Unavailable, Skipped }
impl FrameStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unloaded => "Not downloaded", Self::Downloading => "Downloading",
            Self::Decoding => "Decoding", Self::Ready => "Ready",
            Self::Unavailable => "Unavailable", Self::Skipped => "Skipped unavailable frame",
        }
    }
}

pub struct Timeline {
    /// Selected UTC archive day.
    pub date: NaiveDate,
    /// Comparison target, cleared whenever time linking is disabled.
    pub alignment_target: Option<DateTime<Utc>>,
    /// Volumes for the current site+date, oldest first.
    pub frames: Vec<Identifier>,
    /// Index into `frames` of the displayed volume.
    pub playhead: usize,
    /// Pinned to the newest volume (live). Cleared by scrubbing/stepping.
    pub following: bool,
    pub playing: bool,
    /// Keep showing the live head while the first playback scans are prepared.
    pub(crate) starting_live_loop: bool,
    /// Most recent completed scan admitted to the current live lap.
    pub(crate) buffered_live_end: Option<DateTime<Utc>>,
    /// Playback rate in frames/second.
    pub speed: f32,
    pub end_hold: Duration,
    pub loop_enabled: bool,
    /// How many newest frames the live loop cycles over (synced from settings each frame).
    pub live_window: usize,
    live_lap: Option<(DateTime<Utc>, DateTime<Utc>)>,
    quick_loop: Option<QuickLoop>,
    /// The (site, date) the current `frames` were listed for — detects a stale listing.
    pub frames_key: Option<(String, NaiveDate)>,
    #[cfg(target_arch = "wasm32")]
    pub offline_replay: Option<std::sync::Arc<crate::webcache::Pack>>,
    /// TDWR UTC archive hours still awaiting a successful listing for this key.
    pub missing_tdwr_hours: u32,
    /// A frame listing is in flight.
    pub listing: bool,
    /// After the next listing lands, snap the playhead to the frame nearest this time (event
    /// jump / archive deep-link). Cleared once applied.
    pub seek_target: Option<DateTime<Utc>>,
    pub(crate) shared_source: Option<Identifier>,
    /// Recovery cursors wait for a nonempty listing instead of trusting old frame indices.
    pub seek_forecast_hour: Option<u8>,
    pub replay_time_range: Option<(DateTime<Utc>, DateTime<Utc>)>,
    /// How long a replay bundle's window is, in minutes. Set alongside `seek_target` when an
    /// event or a saved replay is opened; consumed when the listing lands, which is the first
    /// moment frame indices exist to bound.
    pub replay_span_min: u16,
    /// Playback bounds as frame indices, inclusive. `None` = play the whole listing. Any manual
    /// step or jump clears it: the user has taken the playhead back.
    pub replay: Option<(usize, usize)>,
    /// Forecast hours appended after the newest observed frame (HRRR "future radar" scrub tail).
    pub forecast_hours: u8,
    /// Play completed radar cuts in collection order inside each volume.
    pub cut_playback: bool,
    pub cut_index: usize,
    pub cut_count: usize,
    cut_reverse_pending: bool,
    last_advance: Option<Instant>,
    station_pacing: Option<StationPacing>,
}

struct StationPacing {
    source: Identifier,
    cut: Option<usize>,
    painted: bool,
    since: Instant,
    nominal: Option<Instant>,
    duration: Duration,
}

enum QuickLoop {
    Live,
    Archive(DateTime<Utc>),
}

pub(crate) struct ExportCursor {
    pub date: NaiveDate,
    source: Option<Identifier>,
    playhead: usize,
    forecast_hour: Option<u8>,
    following: bool,
    playing: bool,
    seek_target: Option<DateTime<Utc>>,
    shared_source: Option<Identifier>,
    seek_forecast_hour: Option<u8>,
    replay_times: Option<(DateTime<Utc>, DateTime<Utc>)>,
    cut_playback: bool,
    cut_index: usize,
    cut_reverse_pending: bool,
}

impl ExportCursor {
    pub fn restore(&self, timeline: &mut Timeline) {
        timeline.following = self.following;
        timeline.playing = self.playing;
        timeline.seek_target = self.seek_target;
        timeline.shared_source = self.shared_source.clone();
        timeline.seek_forecast_hour = self.seek_forecast_hour;
        timeline.cut_playback = self.cut_playback;
        timeline.cut_index = self.cut_index;
        timeline.cut_count = 0;
        timeline.cut_reverse_pending = self.cut_reverse_pending;
        timeline.last_advance = None;
        timeline.station_pacing = None;
        timeline.playhead = if let Some(hour) = self.forecast_hour.filter(|_| timeline.slot_count() > 0 && timeline.forecast_hours > 0) {
            timeline.frames.len() + usize::from(hour.min(timeline.forecast_hours)) - 1
        } else if self.following && !self.playing {
            timeline.frames.len().saturating_sub(1)
        } else if let Some(index) = self.source.as_ref().and_then(|source| {
            timeline.frames.iter().position(|frame| frame == source)
                .or_else(|| source.date_time().and_then(|time| timeline.nearest_frame(time)))
        }) {
            index
        } else if self.following {
            timeline.frames.len().saturating_sub(1)
        } else {
            self.playhead.min(timeline.frames.len().saturating_sub(1))
        };
        timeline.replay = self.replay_times.and_then(|(start, end)| {
            let (start, end) = timeline.nearest_frame(start).zip(timeline.nearest_frame(end))?;
            (start < end).then_some((start, end))
        });
        timeline.replay_time_range = self.replay_times.filter(|_| timeline.replay.is_none());
    }
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            date: chrono::Utc::now().date_naive(),
            alignment_target: None,
            frames: Vec::new(),
            playhead: 0,
            following: true,
            playing: false,
            starting_live_loop: false,
            buffered_live_end: None,
            speed: crate::settings::DEFAULT_RADAR_FPS,
            end_hold: Duration::from_millis(crate::settings::DEFAULT_PLAYBACK_HOLD_MS.into()),
            loop_enabled: true,
            live_window: crate::settings::DEFAULT_LIVE_LOOP_FRAMES,
            live_lap: None,
            quick_loop: None,
            frames_key: None,
            #[cfg(target_arch = "wasm32")]
            offline_replay: None,
            missing_tdwr_hours: 0,
            listing: false,
            seek_target: None,
            shared_source: None,
            seek_forecast_hour: None,
            replay_time_range: None,
            replay_span_min: 0,
            replay: None,
            forecast_hours: 6,
            cut_playback: false,
            cut_index: 0,
            cut_count: 0,
            cut_reverse_pending: false,
            last_advance: None,
            station_pacing: None,
        }
    }
}

impl Timeline {
    pub(crate) fn quick_loop_active(&self) -> bool { self.quick_loop.is_some() }

    pub(crate) fn effective_speed(&self) -> f32 {
        if self.quick_loop_active() { 8.0 } else { self.speed }
    }

    pub(crate) fn effective_hold(&self) -> Duration {
        if self.quick_loop_active() { Duration::from_secs(1) } else { self.end_hold }
    }

    pub(crate) fn set_quick_loop(&mut self, enabled: bool) -> bool {
        if enabled {
            self.quick_loop = if self.following {
                Some(QuickLoop::Live)
            } else {
                self.current().and_then(Identifier::date_time).map(QuickLoop::Archive)
            };
            if self.quick_loop.is_none() { return false; }
            self.playing = true;
            if !self.following {
                if let Some((first, _)) = self.loop_bounds() {
                    self.playhead = first;
                    self.cut_index = 0;
                    self.cut_count = 0;
                }
            }
        } else {
            self.quick_loop = None;
        }
        self.buffered_live_end = None;
        self.starting_live_loop = self.following && self.playing && !self.cut_playback;
        self.live_lap = None;
        self.last_advance = None;
        self.clear_station_pacing();
        true
    }

    pub(crate) fn clear_temporary_loop(&mut self) {
        self.quick_loop = None;
        self.buffered_live_end = None;
        self.live_lap = None;
    }

    pub(crate) fn recent_minute_count(&self, minutes: u16, end: usize) -> usize {
        let Some(latest) = self.frames.get(end).and_then(Identifier::date_time) else { return 0; };
        let start = latest - chrono::Duration::minutes(i64::from(minutes));
        let first = self.frames[..=end].partition_point(|frame| frame.date_time() < Some(start));
        end + 1 - first
    }

    pub(crate) fn requested_window(&self, minutes: Option<u16>, count: usize) -> usize {
        let minutes = if matches!(self.quick_loop, Some(QuickLoop::Live)) { Some(15) } else { minutes };
        minutes.filter(|minutes| matches!(minutes, 15 | 30 | 60))
            .and_then(|minutes| self.frames.len().checked_sub(1).map(|end| self.recent_minute_count(minutes, end)))
            .filter(|count| *count > 0).unwrap_or(count)
    }

    /// Only a deliberate length edit should resize the current lap. Incoming scans still
    /// join on rewind, and a paused playhead stays on the user's selected scan.
    pub(crate) fn resize_live_window(&mut self, window: usize) {
        if !self.following || self.live_window == window { return; }
        self.live_window = window;
        self.live_lap = None;
        if self.playing {
            self.sync_live_lap();
            self.pin_to_live_window();
        }
    }

    fn latest_bounds(&self) -> Option<(usize, usize)> {
        let end = self.frames.len().checked_sub(1)?;
        Some(((end + 1).saturating_sub(self.live_window.max(1)), end))
    }

    pub(crate) fn sync_live_lap(&mut self) {
        if !self.following || !self.playing || self.replay.is_some() {
            self.live_lap = None;
        } else if !self.cut_playback && self.live_window == 1 {
            // A larger scan can collapse a running lap to one slot. Never
            // strand Play on the old buffered endpoint: continue following the
            // newest scan until a multi-frame window is available again.
            self.playhead = self.frames.len().saturating_sub(1);
            self.buffered_live_end = None;
            self.live_lap = None;
            self.starting_live_loop = true;
        } else if self.live_lap.is_none() {
            self.begin_live_lap();
        }
    }

    fn begin_live_lap(&mut self) {
        self.live_lap = self.latest_bounds().and_then(|(from, to)| {
            self.frames[from].date_time().zip(self.frames[to].date_time())
        });
    }

    pub(crate) fn loop_bounds(&self) -> Option<(usize, usize)> {
        let end = self.frames.len().checked_sub(1)?;
        let replay = self.replay.map(|(from, to)| (from.min(end), to.min(end)));
        if let Some(QuickLoop::Archive(anchor)) = self.quick_loop {
            let (from, to) = replay.unwrap_or((0, end));
            let last = self.frames[..=to].partition_point(|frame| frame.date_time() <= Some(anchor))
                .saturating_sub(1).max(from);
            let first = (last + 1).saturating_sub(self.recent_minute_count(15, last)).min(last);
            return Some((first.max(from), last));
        }
        if replay.is_some() { return replay; }
        if self.following {
            if let Some(window) = self.buffered_live_frames() {
                return Some((window.start, window.end - 1));
            }
            if let Some((start, finish)) = self.live_lap {
                let from = self.frames.partition_point(|frame| frame.date_time() < Some(start));
                let to = self.frames.partition_point(|frame| frame.date_time() <= Some(finish));
                if from < to { return Some((from, to - 1)); }
            }
            return self.latest_bounds();
        }
        Some((0, end))
    }

    pub(crate) fn time_fraction(&self, time: DateTime<Utc>) -> Option<f32> {
        let start = self.frames.first()?.date_time()?;
        let end = self.frames.last()?.date_time()?;
        let span = (end - start).num_milliseconds();
        (span > 0 && (start..=end).contains(&time))
            .then(|| (time - start).num_milliseconds() as f32 / span as f32)
    }

    pub(crate) fn slot_fraction(&self, index: usize) -> f32 {
        self.frames.get(index).and_then(Identifier::date_time).and_then(|time| self.time_fraction(time))
            .map_or_else(|| (index as f32 + 0.5) / self.slot_count().max(1) as f32,
                |fraction| self.observed_fraction(fraction))
    }

    pub(crate) fn observed_fraction(&self, fraction: f32) -> f32 {
        if self.forecast_hours == 0 { fraction }
        else { fraction * self.frames.len() as f32 / self.slot_count().max(1) as f32 }
    }

    pub(crate) fn advance_ready_cut(&mut self) {
        self.cut_index += 1;
    }

    pub(crate) fn at_loop_end(&self) -> bool {
        self.loop_bounds().is_some_and(|(from, to)| self.playhead >= to && to > from)
            && (!self.cut_playback || self.cut_index + 1 >= self.cut_count)
            && (self.loop_enabled || self.quick_loop_active())
    }

    // A field snapshot must not accidentally fetch an entire archive day.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn field_snapshot(&self) -> Vec<Identifier> {
        let first = self.replay.map_or(0, |(start, _)| start);
        let end = self.playhead.saturating_add(1).min(self.frames.len());
        let mut ids: Vec<_> = self.frames[first.min(end)..end].iter().rev()
            .filter(|id| !id.name().ends_with("_LIVE") && id.date_time().is_some())
            .take(6).cloned().collect();
        ids.reverse();
        ids
    }

    pub(crate) fn export_frames(&self) -> Vec<String> {
        let frames = match self.replay {
            Some((start, end)) => self.frames.get(start..=end.min(self.frames.len().saturating_sub(1))).unwrap_or_default(),
            None => &self.frames,
        };
        let mut frames: Vec<_> = frames.iter()
            .filter(|id| !id.name().ends_with("_LIVE"))
            .map(|id| id.name().to_owned())
            .collect();
        if self.following {
            let excess = frames.len().saturating_sub(self.live_window.max(1));
            frames.drain(..excess);
        }
        frames
    }

    pub(crate) fn begin_export(&mut self) -> ExportCursor {
        let cursor = ExportCursor {
            date: self.date,
            source: self.current().cloned(),
            playhead: self.playhead,
            forecast_hour: self.forecast_hour(),
            following: self.following,
            playing: self.playing,
            seek_target: self.seek_target,
            shared_source: self.shared_source.clone(),
            seek_forecast_hour: self.seek_forecast_hour,
            replay_times: self.replay.and_then(|(start, end)| {
                self.frames.get(start)?.date_time().zip(self.frames.get(end)?.date_time())
            }).or(self.replay_time_range),
            cut_playback: self.cut_playback,
            cut_index: self.cut_index,
            cut_reverse_pending: self.cut_reverse_pending,
        };
        self.enable_cut_playback(false);
        self.go_begin();
        self.replay = None;
        cursor
    }

    /// The identifier of the volume at the playhead, if any (`None` in the forecast tail).
    pub fn current(&self) -> Option<&Identifier> {
        self.frames.get(self.playhead)
    }

    /// Time at the playhead, including a pending archive seek before its frame list arrives.
    pub fn selected_time(&self) -> Option<DateTime<Utc>> {
        self.seek_target
            .or_else(|| self.current().and_then(Identifier::date_time))
    }

    /// Total scrub slots: observed frames plus the forecast tail (only when frames exist).
    pub fn slot_count(&self) -> usize {
        if self.frames.is_empty() {
            0
        } else {
            self.frames.len() + self.forecast_hours as usize
        }
    }

    /// If the playhead is in the forecast tail, the forecast hour (1..=forecast_hours), else None.
    pub fn forecast_hour(&self) -> Option<u8> {
        if !self.frames.is_empty() && self.playhead >= self.frames.len() {
            Some((self.playhead - self.frames.len() + 1) as u8)
        } else {
            self.seek_forecast_hour.map(|hour| hour.min(self.forecast_hours)).filter(|hour| *hour > 0)
        }
    }

    /// Whether the playhead is on (or past) the newest frame.
    pub fn at_head(&self) -> bool {
        self.frames.is_empty() || self.playhead + 1 >= self.frames.len()
    }

    /// Install a fresh frame listing; keeps the playhead at the head while following, else
    /// clamps it into range (so appended live frames don't move a scrubbed view). A listing for
    /// a different site never keeps the old index.
    pub fn set_frames(&mut self, mut frames: Vec<Identifier>, key: (String, NaiveDate)) {
        #[cfg(target_arch = "wasm32")]
        { self.offline_replay = None; }
        // A listing for a different site is a different axis: index N of one radar's day is not
        // the same moment as index N of another's. Carrying the playhead index across a site
        // switch is what drops a live loop hours into the archive — the loop window is a dozen
        // frames, a full day is hundreds, so index 8 lands just after 00Z instead of at the head.
        let forecast = self.forecast_hour();
        let switched_site = self.frames_key.as_ref().is_some_and(|(s, _)| *s != key.0);
        if switched_site {
            self.live_lap = None;
            self.quick_loop = None;
        }
        let selected = self.current().cloned();
        let shared = self.shared_source.as_ref().filter(|source| self.holds_shared_source()
            && source.site() == Some(key.0.as_str()) && source.date_time().is_some_and(|time| time.date_naive() == key.1));
        if let Some(source) = shared {
            if !frames.contains(source) {
                let at = frames.partition_point(|frame| frame.date_time() < source.date_time());
                frames.insert(at, source.clone());
            }
        }
        if self.following {
            if let Some(source) = selected.as_ref().filter(|source| self.playing && source.name().ends_with("_LIVE")
                && source.site() == Some(key.0.as_str())
                && !frames.iter().any(|frame| frame.date_time() == source.date_time()))
            {
                let at = frames.partition_point(|frame| frame.date_time() < source.date_time());
                frames.insert(at, source.clone());
            }
            if let Some(head) = self.frames.last().filter(|id| id.name().ends_with("_LIVE")
                && id.site() == Some(key.0.as_str())
                && frames.last().and_then(Identifier::date_time) < id.date_time()) {
                frames.push(head.clone());
            }
        }
        self.frames = frames;
        if !switched_site && (!self.following || self.playing && !self.starting_live_loop) {
            if let Some(index) = selected.and_then(|selected| self.frames.iter().position(|frame| {
                *frame == selected || (selected.name().ends_with("_LIVE") && frame.date_time() == selected.date_time())
            })) {
                self.playhead = index;
            }
        }
        self.frames_key = Some(key);
        self.missing_tdwr_hours = 0;
        self.listing = false;
        if !self.frames.is_empty() {
            if let Some((start, end)) = self.replay_time_range {
                if let Some((from, to)) = self.nearest_frame(start).zip(self.nearest_frame(end)) {
                    if from < to { self.replay = Some((from, to)); self.replay_time_range = None; }
                }
            }
            if self.seek_target.is_none() && !self.following && self.forecast_hours > 0 {
                if let Some(hour) = forecast.filter(|hour| *hour > 0) {
                    self.playhead = self.frames.len() + usize::from(hour.min(self.forecast_hours)) - 1;
                    self.seek_forecast_hour = None;
                    return;
                }
            }
        }
        // A pending event/deep-link seek wins: snap to the nearest frame by time. The target is
        // only consumed once a listing actually has a frame to land on — the first listing after
        // a site switch can arrive empty, and taking the seek there dropped it on the floor and
        // left the pane parked at the end of the day.
        if let Some(target) = self.seek_target {
            if let Some(i) = shared.and_then(|source| self.frames.iter().position(|frame| frame == source))
                .or_else(|| self.nearest_frame(target)) {
                self.seek_target = None;
                self.playhead = i;
                self.following = false;
                // A replay bundle brackets the event rather than starting on it: the minutes
                // before are how you see the storm become the thing worth replaying.
                let span = std::mem::take(&mut self.replay_span_min);
                if span > 0 {
                    let half = chrono::Duration::minutes(span as i64 / 2);
                    let from = self.nearest_frame(target - half).unwrap_or(0);
                    let to = self
                        .nearest_frame(target + half)
                        .unwrap_or(self.frames.len().saturating_sub(1));
                    let (from, to) = (from.min(to), to.max(from));
                    // A window that collapsed onto one frame is not a replay: a listing that
                    // thin would loop the same volume forever, which reads as a frozen app.
                    if to > from {
                        self.replay = Some((from, to));
                        self.playhead = from;
                        self.playing = true;
                        self.loop_enabled = true;
                    }
                }
                return;
            }
        }
        // A listing for another site or day is a different axis; the old bounds mean nothing on it.
        if switched_site {
            self.replay = None;
            self.cut_index = 0;
            self.cut_count = 0;
            self.cut_reverse_pending = false;
        }
        // While live-looping, a fresh listing must not yank the playhead to the head — the loop
        // owns the playhead. Only clamp it back into range if it now points past the end.
        if self.following && self.playing && !self.starting_live_loop && !switched_site && !self.frames.is_empty() {
            self.playhead = self.playhead.min(self.frames.len() - 1);
        } else if self.following || self.playhead >= self.frames.len() {
            self.playhead = self.frames.len().saturating_sub(1);
        }
        if self.buffered_live_frames().is_none() {
            self.pin_to_live_window();
        }
    }

    /// Keep per-pane sources from a paused shared scene until playback or navigation resumes.
    pub(crate) fn holds_shared_source(&self) -> bool {
        !self.following && !self.playing && self.shared_source.as_ref().is_some_and(|source| {
            source.date_time().is_some_and(|time| time.date_naive() == self.date)
                && (self.current() == Some(source) || source.date_time() == self.seek_target)
        })
    }

    pub(crate) fn seed_shared_source(&mut self) {
        // The source is already validated. Fetch it even if the day catalogue is down.
        if self.frames.is_empty() && self.holds_shared_source() {
            self.frames.extend(self.shared_source.iter().cloned());
        }
    }

    pub fn set_tdwr_frames(&mut self, mut frames: Vec<Identifier>, key: (String, NaiveDate), missing_hours: u32) {
        if self.frames_key.as_ref() == Some(&key) && self.missing_tdwr_hours != 0 {
            if let Some((from, to)) = self.replay {
                if let Some(range) = self.frames.get(from).and_then(Identifier::date_time)
                    .zip(self.frames.get(to).and_then(Identifier::date_time)) {
                    self.replay_time_range = Some(range);
                }
            }
            frames.extend(self.frames.iter().cloned());
        } else if self.following {
            // A concurrently polled head can already be newer than the first completed listing.
            frames.extend(self.frames.last().filter(|frame| {
                frame.site() == Some(key.0.as_str())
                    && frame.date_time().is_some_and(|time| time.date_naive() == key.1)
            }).cloned());
        }
        frames.sort_unstable_by(|a, b| a.name().cmp(b.name()));
        frames.dedup();
        let waiting_seek = self.seek_target.filter(|time| !self.holds_shared_source()
            && missing_hours & (1 << time.hour()) != 0);
        if waiting_seek.is_some() { self.seek_target = None; }
        self.set_frames(frames, key);
        if waiting_seek.is_some() { self.seek_target = waiting_seek; }
        self.missing_tdwr_hours = missing_hours;
    }

    /// Pull the playhead back inside the live window when a fresh listing is installed.
    ///
    /// `following` means "showing live": the newest volume, or — while looping — one of the
    /// newest `live_window`. A listing replaces the whole axis under the playhead, and nothing
    /// used to check the index still meant anything afterwards: a day listing that arrives
    /// hundreds of frames long, or a window shrunk in settings, left the LIVE badge lit over a
    /// volume hours old. Deliberately not applied to `append_head`/`tick` — a head arriving
    /// mid-loop slides the window on the next wrap, which is what
    /// `appended_head_slides_the_window` pins down.
    fn pin_to_live_window(&mut self) {
        if !self.following || self.frames.is_empty() {
            return;
        }
        if let Some((oldest, newest)) = self.loop_bounds() {
            self.playhead = self.playhead.clamp(oldest, newest);
        }
    }

    /// Append a live scan without interrupting active playback or an archive selection.
    pub fn append_head(&mut self, id: Identifier) {
        if wxdata::dwd::is_partial_frame(id.name()) { return; }
        if self.following {
            if let Some(time) = id.date_time() {
                self.date = time.date_naive();
            }
            if !self.playing || self.starting_live_loop {
                self.playhead = self.frames.len();
            }
        }
        self.frames.push(id);
    }

    /// A single transient live slot; its synthetic key is never an archive-download identifier.
    pub fn set_live_head(&mut self, id: Identifier) -> bool {
        let Some(time) = id.date_time() else { return false; };
        if !self.following || !id.name().ends_with("_LIVE")
            || self.frames.last().and_then(Identifier::date_time).is_some_and(|last| last > time)
            || self.frames.iter().any(|frame| !frame.name().ends_with("_LIVE") && frame.date_time() == Some(time)) {
            return false;
        }
        if self.frames.last() == Some(&id) { return true; }
        let selected = self.current().cloned();
        let replaced = self.frames.last().is_some_and(|frame| frame.name().ends_with("_LIVE"));
        self.frames.retain(|frame| !frame.name().ends_with("_LIVE")
            || (self.playing && selected.as_ref() == Some(frame)));
        self.frames.push(id);
        if replaced || self.date != time.date_naive() {
            self.frames_key = None; // reconcile the previous completed volume, including midnight
        }
        self.date = time.date_naive();
        self.playhead = if self.playing && !self.starting_live_loop {
            selected.and_then(|selected| self.frames.iter().position(|frame| *frame == selected))
                .unwrap_or_else(|| self.frames.len().saturating_sub(1))
        } else {
            self.frames.len().saturating_sub(1)
        };
        true
    }

    pub fn clear_live_head(&mut self) {
        self.frames.retain(|frame| !frame.name().ends_with("_LIVE"));
        self.playhead = self.playhead.min(self.frames.len().saturating_sub(1));
    }

    /// True when the play button is running a rolling live loop (pinned to head, playing, and the
    /// playhead is somewhere behind the newest frame).
    pub fn live_looping(&self) -> bool {
        self.following && self.playing && (self.buffered_live_end.is_some() || !self.at_head())
    }

    /// Pausing inside a live lap freezes a historical scan. The stopped live
    /// head and an initial buffering frame still need their own fresh timestamps.
    pub(crate) fn showing_loop_history(&self) -> bool {
        if self.playing {
            return self.live_looping() && !self.starting_live_loop;
        }
        self.following && !self.at_head() && !self.cut_playback && self.replay.is_none()
            && self.loop_bounds().is_some_and(|(start, end)| (start..=end).contains(&self.playhead))
    }

    /// A location can be selected before the station has returned its first listing.
    /// Keep following the head until the opening scans are ready, just like Play.
    pub(crate) fn start_live_loop(&mut self) {
        if self.following && !self.cut_playback && !self.playing {
            self.toggle_play();
        }
    }

    /// Play/pause toggle. Starting at the live head begins a rolling loop over the newest
    /// `live_window` frames while staying pinned to live; starting on an archive day replays from
    /// the first frame.
    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.starting_live_loop = false;
        self.last_advance = self.playing.then(Instant::now);
        self.clear_station_pacing();
        self.sync_live_lap();
        if self.cut_playback {
            return; // continue from this cut; the volume loop wraps after the last cut
        }
        if self.playing && self.at_head() {
            if self.following {
                self.starting_live_loop = true;
                self.buffered_live_end = None;
            } else if !self.frames.is_empty() {
                self.playhead = self.loop_bounds().map_or(0, |(start, _)| start);
            }
        }
    }

    pub(crate) fn live_start_frames(&self) -> std::ops::Range<usize> {
        let end = self.frames.len() - usize::from(self.frames.last().is_some_and(|frame| frame.name().ends_with("_LIVE")));
        end.saturating_sub(self.live_window.max(1))..end
    }

    pub(crate) fn buffered_live_frames(&self) -> Option<std::ops::Range<usize>> {
        let last = self.buffered_live_end?;
        let end = self.frames.partition_point(|frame| frame.date_time() <= Some(last));
        (end > 0).then(|| end.saturating_sub(self.live_window.max(1))..end)
    }

    /// Index of the frame whose time is closest to `target`.
    pub(crate) fn nearest_frame(&self, target: DateTime<Utc>) -> Option<usize> {
        self.frames
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                id.date_time()
                    .map(|t| (i, (t - target).num_seconds().abs()))
            })
            .min_by_key(|(_, d)| *d)
            .map(|(i, _)| i)
    }

    /// Signed offset of the selected source from the linked comparison time.
    pub fn alignment_offset_seconds(&self) -> Option<i64> {
        Some((self.current()?.date_time()? - self.alignment_target?).num_seconds())
    }

    pub fn alignment_acceptable(&self, limit: Option<u32>) -> bool {
        match (self.alignment_target, limit) {
            (Some(target), Some(limit)) => self.current().and_then(Identifier::date_time).is_some_and(|time| (time - target).abs() <= chrono::Duration::seconds(i64::from(limit))),
            _ => true,
        }
    }

    /// Match another pane's valid time, using this radar's nearest available volume.
    pub fn align_to(&mut self, target: DateTime<Utc>, following: bool, playing: bool) {
        self.seek_forecast_hour = None;
        self.replay_time_range = None;
        let date = target.date_naive();
        if self.date != date || self.frames_key.as_ref().is_some_and(|(_, d)| *d != date) {
            self.date = date;
            self.seek_target = Some(target);
        } else if let Some(i) = self.nearest_frame(target) {
            self.playhead = i;
            self.seek_target = None;
        } else {
            self.seek_target = Some(target);
        }
        self.following = following;
        self.playing = playing;
        self.replay = None;
    }

    /// Select the exact same source object when this timeline contains it.
    pub fn align_to_source(&mut self, target: &Identifier, following: bool, playing: bool) -> bool {
        let Some(index) = self.frames.iter().position(|frame| frame == target) else {
            return false;
        };
        self.playhead = index;
        self.seek_forecast_hour = None;
        self.replay_time_range = None;
        self.seek_target = None;
        self.following = following;
        self.playing = playing;
        self.replay = None;
        true
    }

    /// An exact source lock wins over a cut's later timestamp, which may be nearer the next volume.
    pub fn align_linked(&mut self, target: DateTime<Utc>, source: Option<&Identifier>, following: bool, playing: bool) {
        if !source.is_some_and(|source| self.align_to_source(source, following, playing)) {
            self.align_to(target, following, playing);
        }
    }

    /// Replay the current window, including an event range or live lap, from its first cut.
    pub(crate) fn restart_loop(&mut self) {
        let Some((start, _)) = self.loop_bounds() else { return };
        self.shared_source = None;
        self.seek_target = None;
        self.seek_forecast_hour = None;
        self.playhead = start;
        self.cut_index = 0;
        self.cut_count = 0;
        self.cut_reverse_pending = false;
        self.playing = true;
        self.starting_live_loop = false;
        self.last_advance = Some(Instant::now());
        self.clear_station_pacing();
        self.sync_live_lap();
    }

    /// Step `delta` slots (observed frames + forecast tail), un-pinning and pausing playback.
    pub fn step(&mut self, delta: i32) {
        self.clear_temporary_loop();
        self.shared_source = None;
        self.seek_target = None;
        self.seek_forecast_hour = None;
        self.replay_time_range = None;
        self.playing = false;
        self.buffered_live_end = None;
        self.replay = None;
        let n = self.slot_count() as i32;
        if n == 0 {
            return;
        }
        self.playhead = (self.playhead as i32 + delta).clamp(0, n - 1) as usize;
        // Re-pin to live only when back on the last observed frame (not in the forecast tail).
        self.following = self.date >= Utc::now().date_naive() && self.playhead + 1 == self.frames.len();
    }

    pub fn enable_cut_playback(&mut self, enabled: bool) {
        if enabled && self.following && self.frames.len() > 1 {
            // The newest volume may still be receiving chunks. Start on the last completed
            // archive volume, whose cut chronology can be replayed without changing underneath us.
            self.playhead = self.frames.len() - 2;
        }
        self.cut_playback = enabled;
        self.clear_temporary_loop();
        self.cut_index = 0;
        self.cut_count = 0;
        self.cut_reverse_pending = false;
        self.playing = false;
        self.buffered_live_end = None;
        if enabled {
            self.following = false;
            self.replay = None;
        }
    }

    /// The decoded volume supplies cuts only after it reaches the pane. A zero count holds
    /// playback rather than skipping an unloaded volume on the wall clock.
    pub fn set_cut_count(&mut self, count: usize) {
        self.cut_count = count;
        if count > 0 {
            self.cut_index = if self.cut_reverse_pending {
                count - 1
            } else {
                self.cut_index.min(count - 1)
            };
            self.cut_reverse_pending = false;
        }
    }

    pub fn step_cut(&mut self, delta: i32) {
        if !self.cut_playback {
            self.step(delta);
            return;
        }
        if self.cut_count == 0 || delta.unsigned_abs() != 1 {
            self.step(delta);
            self.following = false;
            return;
        }
        self.playing = false;
        self.clear_temporary_loop();
        self.replay = None;
        if delta > 0 && self.cut_index + 1 < self.cut_count {
            self.cut_index += 1;
        } else if delta < 0 && self.cut_index > 0 {
            self.cut_index -= 1;
        } else {
            let old = self.playhead;
            self.step(delta);
            if self.playhead != old {
                self.cut_count = 0;
                self.cut_index = 0;
                self.cut_reverse_pending = delta < 0;
            }
        }
        self.following = false;
    }

    pub fn scrub_to(&mut self, slot: usize, fraction_in_slot: f32) {
        self.clear_temporary_loop();
        if self.shared_source.take().is_some() { self.seek_target = None; }
        let same_volume = slot == self.playhead;
        self.playhead = slot;
        self.playing = false;
        self.replay = None;
        self.cut_reverse_pending = false;
        if self.cut_playback {
            if same_volume && self.cut_count > 0 {
                self.cut_index = ((fraction_in_slot * self.cut_count as f32) as usize)
                    .min(self.cut_count - 1);
            } else {
                self.cut_index = 0;
                self.cut_count = 0;
            }
            self.following = false;
        } else {
            self.following = self.date >= Utc::now().date_naive() && slot + 1 == self.frames.len();
        }
    }

    pub fn tick_cut(&mut self) -> bool {
        if !self.cut_playback {
            return self.tick();
        }
        if !self.playing || self.cut_count == 0 {
            return false;
        }
        if self.cut_index + 1 >= self.cut_count {
            let old = self.playhead;
            let advanced = self.tick();
            if self.playhead != old {
                self.cut_index = 0;
                self.cut_count = 0;
                self.following = false;
            }
            return advanced;
        }
        let interval = self.frame_interval();
        if self.last_advance.is_some_and(|t| t.elapsed() < interval) {
            return false;
        }
        self.last_advance = Some(cadence_start(self.last_advance, Instant::now(), interval));
        self.cut_index += 1;
        true
    }

    /// Jump to the newest frame and re-pin to live.
    pub fn go_head(&mut self) {
        #[cfg(target_arch = "wasm32")]
        { self.offline_replay = None; }
        self.shared_source = None;
        self.clear_temporary_loop();
        self.date = Utc::now().date_naive();
        self.seek_target = None;
        self.seek_forecast_hour = None;
        self.replay_time_range = None;
        self.enable_cut_playback(false);
        self.replay = None;
        self.following = true;
        self.playing = false;
        self.playhead = self.frames.len().saturating_sub(1);
    }

    /// Jump to the oldest frame.
    pub fn go_begin(&mut self) {
        self.clear_temporary_loop();
        self.shared_source = None;
        self.seek_target = None;
        self.seek_forecast_hour = None;
        self.replay_time_range = None;
        self.following = false;
        self.playing = false;
        self.playhead = 0;
        self.cut_index = 0;
        self.cut_count = 0;
        self.cut_reverse_pending = false;
    }

    /// How long until the next playback frame is due, or `None` when not playing. The UI turns
    /// this into a repaint deadline — without it, playback advances only as fast as frames
    /// happen to be drawn, which the idle heartbeat caps at 4/s on Android and 10/s on desktop
    /// no matter what speed the user picked.
    pub fn time_to_next_frame(&self) -> Option<std::time::Duration> {
        if !self.playing || self.frames.is_empty() || (self.cut_playback && self.cut_count == 0) {
            return None;
        }
        let interval = self.frame_interval();
        Some(match self.last_advance {
            Some(t) => interval.saturating_sub(t.elapsed()),
            None => std::time::Duration::ZERO,
        })
    }

    fn frame_interval(&self) -> Duration {
        let wrapping = self.at_loop_end();
        playback_duration(self.effective_speed(), wrapping, self.effective_hold())
    }

    pub(crate) fn clear_station_pacing(&mut self) {
        self.station_pacing = None;
    }

    /// Follow the intended cadence through small draw delays. Real draw time determines how
    /// long an unavailable successor may hold the screen.
    pub(crate) fn station_playback_deadlines(
        &mut self, now: Instant, painted: Option<(u64, Instant)>,
    ) -> Option<(Duration, Duration)> {
        let source = self.current()?;
        let base = playback_duration(self.effective_speed(), false, self.effective_hold());
        let interval = self.frame_interval();
        // A cached scan can be staged on the refresh just before its deadline. Keep
        // the original phase so an early paint never compounds into faster playback.
        let lead = Duration::from_millis(8).min(base / 8);
        let cut = self.cut_playback.then_some(self.cut_index);
        if self.station_pacing.as_ref().is_none_or(|pacing| pacing.source != *source || pacing.cut != cut || pacing.painted != painted.is_some()) {
            let since = painted.map_or(now, |(_, at)| self.last_advance.map_or(at, |started| at.max(started)));
            let nominal = self.station_pacing.as_ref().and_then(|previous| {
                if previous.source == *source && previous.cut == cut {
                    return (!previous.painted).then_some(previous.nominal).flatten();
                }
                previous.painted.then(|| previous.nominal.unwrap_or(previous.since) + previous.duration)
            });
            let nominal = nominal.filter(|target| painted.is_none()
                || (target.saturating_duration_since(since) <= lead
                    && since.saturating_duration_since(*target) <= base / 4));
            self.station_pacing = Some(StationPacing { source: source.clone(), cut, painted: painted.is_some(), since, nominal, duration: interval });
        }
        let pacing = self.station_pacing.as_mut()?;
        pacing.duration = interval;
        let elapsed = now.saturating_duration_since(pacing.since);
        let hold = if painted.is_some() { interval } else { base };
        let gap = (hold + base.min(Duration::from_millis(500))).saturating_sub(elapsed);
        let regular = if painted.is_some() {
            let wait = (pacing.nominal.unwrap_or(pacing.since) + interval).saturating_duration_since(now);
            // Round every transition to the same refresh, including the end hold.
            // Rounding the wrap only in the late direction steals a refresh from
            // the first scan on the next lap. Missing scans still use the full gap.
            // Do not spend both a late paint and the early-refresh allowance
            // on a single scan. Recover phase over successive scans instead.
            // Keep the guard tied to the scan period even during the end hold.
            let minimum = (interval - base / 8).saturating_sub(elapsed);
            if wait <= lead { minimum } else { wait.max(minimum) }
        } else {
            gap
        };
        Some((regular, gap))
    }

    /// The next volume is shared by the tick, readiness check and prefetch.
    pub(crate) fn next_volume_from(&self, index: usize) -> Option<usize> {
        self.volumes_after(index).next()
    }

    /// Snapshot this lap's bounds once for the lookahead. Resolving live/quick loops
    /// searches the timestamp index, which is identical for all upcoming scans.
    pub(crate) fn volumes_after(&self, index: usize) -> impl Iterator<Item = usize> + use<> {
        let bounds = self.loop_bounds();
        let rewind = bounds.and_then(|(start, _)| {
            if !self.loop_enabled && !self.quick_loop_active() { None }
            else if self.following && self.replay.is_none() && self.buffered_live_end.is_none() {
                self.latest_bounds().map(|(first, _)| first)
            } else { Some(start) }
        });
        std::iter::successors(Some(index), move |&i| {
            if i < bounds?.1 { Some(i + 1) } else { rewind }
        }).skip(1)
    }

    /// A missing last scan makes the last painted scan the visible end of this loop.
    /// A still-missing current image has nothing to hold.
    pub(crate) fn wrap_hold_remaining(&self, now: Instant) -> Duration {
        self.station_pacing.as_ref().filter(|p| p.painted).map_or(Duration::ZERO, |p| {
            (p.since + self.effective_hold()).saturating_duration_since(now)
        })
    }

    pub(crate) fn playback_successors(&self, allow_wrap: bool) -> impl Iterator<Item = usize> {
        let (from, to) = self.loop_bounds().unwrap_or((0, 0));
        let end = (to + 1).min(self.frames.len());
        let forward = (self.playhead + 1).min(end)..end;
        let can_wrap = allow_wrap && (self.loop_enabled || self.quick_loop_active());
        let rewind = if !can_wrap {
            0..0
        } else if self.following && self.replay.is_none() && self.buffered_live_end.is_none() {
            self.latest_bounds().map_or(0..0, |(start, end)| {
                let last = if self.live_lap.is_some() && end > to { end + 1 } else { self.playhead.min(end + 1) };
                start.min(last)..last
            })
        } else {
            from..self.playhead.min(end).max(from)
        };
        let playhead = self.playhead;
        forward.chain(rewind.filter(move |&index| index != playhead))
    }

    pub(crate) fn next_ready_volume(&self, allow_wrap: bool, mut ready: impl FnMut(&Identifier) -> bool) -> Option<usize> {
        self.playback_successors(allow_wrap).find(|&index| ready(&self.frames[index]))
    }

    pub(crate) fn advance_volume(&mut self, next: Option<usize>) {
        self.starting_live_loop = false;
        if let Some(next) = next {
            self.shared_source = None;
            let reached_head = next > self.playhead && next + 1 >= self.frames.len();
            if self.following && self.replay.is_none() && self.buffered_live_end.is_none()
                && self.loop_bounds().is_some_and(|(_, end)| self.playhead >= end || next < self.playhead || next > end)
            {
                self.begin_live_lap();
            }
            self.playhead = next;
            if self.following && self.replay.is_none() && self.frames.len() > 1 {
                let last = self.frames.len() - 1;
                if self.frames[..last].iter().any(|frame| frame.name().ends_with("_LIVE")) {
                    let mut index = 0;
                    self.frames.retain(|frame| {
                        let keep = index == next || index == last || !frame.name().ends_with("_LIVE");
                        if !keep && index < next { self.playhead -= 1; }
                        index += 1;
                        keep
                    });
                }
            }
            if self.cut_playback {
                self.cut_index = 0;
                self.cut_count = 0;
            }
            if self.replay.is_none() && !self.cut_playback && !self.quick_loop_active() && reached_head && !self.following {
                self.following = self.date >= Utc::now().date_naive();
            }
        } else {
            self.playing = false;
        }
    }

    /// Advance playback if a frame interval has elapsed. Returns true if the playhead moved.
    pub fn tick(&mut self) -> bool {
        if !self.playing || self.frames.is_empty() {
            return false;
        }
        let interval = self.frame_interval();
        if self.last_advance.is_some_and(|t| t.elapsed() < interval) {
            return false;
        }
        self.last_advance = Some(cadence_start(self.last_advance, Instant::now(), interval));
        self.advance_volume(self.next_volume_from(self.playhead));
        true
    }
}

/// Observe the selected end hold before wrapping to the first frame.
pub(crate) fn playback_duration(speed: f32, wrapping: bool, end_hold: Duration) -> Duration {
    let interval = frame_interval(crate::settings::SourceAnimationSpeeds::sanitize(speed), crate::ui::motion::degraded());
    if wrapping { interval.max(end_hold) } else { interval }
}

/// Absorb a late display refresh without letting missed frames accumulate after a stall.
pub(crate) fn cadence_start(last: Option<Instant>, now: Instant, interval: Duration) -> Instant {
    last.map(|at| at + interval)
        .filter(|due| *due <= now && now.saturating_duration_since(*due) <= Duration::from_millis(32))
        .unwrap_or(now)
}

fn frame_interval(speed: f32, degraded: bool) -> std::time::Duration {
    let speed = if degraded { speed.min(8.0) } else { speed };
    std::time::Duration::from_secs_f64((1.0 / f64::from(speed)).clamp(0.05, 10.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_hold_only_extends_the_last_frame_and_respects_saved_preferences() {
        let mut timeline = Timeline { frames: day("KTLX", 3), playhead: 2, ..Default::default() };
        assert_eq!(timeline.frame_interval(), Duration::from_secs(2));
        timeline.end_hold = Duration::ZERO;
        assert_eq!(timeline.frame_interval(), Duration::from_millis(100));
        timeline.end_hold = Duration::from_secs(4);
        assert_eq!(timeline.frame_interval(), Duration::from_secs(4));
        timeline.playhead = 1;
        assert_eq!(timeline.frame_interval(), Duration::from_millis(100));
    }

    #[test]
    fn cut_steps_follow_each_volume_and_reverse_into_its_last_cut() {
        let mut t = Timeline::default();
        t.set_frames(day("KTLX", 2), ("KTLX".into(), t.date));
        t.playhead = 0;
        t.enable_cut_playback(true);
        t.set_cut_count(3);
        t.step_cut(1);
        assert_eq!((t.playhead, t.cut_index), (0, 1));
        t.step_cut(1);
        assert_eq!((t.playhead, t.cut_index), (0, 2));
        t.step_cut(1);
        assert_eq!((t.playhead, t.cut_count), (1, 0));
        t.set_cut_count(2);
        assert_eq!(t.cut_index, 0);
        t.step_cut(-1);
        assert_eq!((t.playhead, t.cut_count), (0, 0));
        t.set_cut_count(3);
        assert_eq!(t.cut_index, 2);
        assert!(!t.following);
    }

    #[test]
    fn cut_playback_waits_for_decoded_volume_between_scans() {
        let mut t = Timeline::default();
        t.set_frames(day("KTLX", 2), ("KTLX".into(), t.date));
        t.playhead = 0;
        t.enable_cut_playback(true);
        t.playing = true;
        assert!(!t.tick_cut());
        assert!(t.time_to_next_frame().is_none());
        t.set_cut_count(2);
        assert!(t.tick_cut());
        assert_eq!((t.playhead, t.cut_index), (0, 1));
        t.last_advance = None;
        assert!(t.tick_cut());
        assert_eq!((t.playhead, t.cut_count), (1, 0));
        assert!(!t.tick_cut(), "do not skip the unloaded next volume");
    }

    #[test]
    fn live_cut_playback_starts_on_last_completed_volume() {
        let mut t = Timeline::default();
        t.set_frames(day("KTLX", 3), ("KTLX".into(), t.date));
        assert_eq!(t.playhead, 2);
        t.enable_cut_playback(true);
        assert_eq!(t.playhead, 1);
        assert!(!t.following);
    }

    #[test]
    fn station_restart_preserves_event_and_live_windows() {
        let mut t = with_frames(12);
        t.live_window = 4;
        t.restart_loop();
        assert!(t.following && t.playing);
        assert_eq!(t.playhead, 8);
        t.following = false;
        t.replay = Some((3, 6));
        t.cut_playback = true;
        t.cut_index = 5;
        t.restart_loop();
        assert_eq!((t.playhead, t.cut_index), (3, 0));
        assert!(!t.following && t.playing);
        assert_eq!(t.loop_bounds(), Some((3, 6)));
    }

    #[test]
    fn first_frame_rewinds_cut_playback_to_first_cut() {
        let mut t = Timeline::default();
        t.set_frames(day("KTLX", 2), ("KTLX".into(), t.date));
        t.enable_cut_playback(true);
        t.set_cut_count(3);
        t.step_cut(1);
        t.go_begin();
        t.set_cut_count(3);
        assert_eq!((t.playhead, t.cut_index), (0, 0));
    }

    // `Identifier` has no cheap public constructor, so the populated-frame paths are exercised
    // by the app integration; here we lock the empty-list safety and the index arithmetic that
    // `step`/`tick` rely on.
    #[test]
    fn no_repaint_deadline_when_not_playing() {
        let mut t = Timeline::default();
        assert!(t.time_to_next_frame().is_none(), "idle asks for nothing");
        // Still nothing to pace with an empty frame list, even once "playing".
        t.playing = true;
        assert!(t.time_to_next_frame().is_none());
    }

    #[test]
    fn default_radar_loop_plays_six_scans_at_ten_fps_and_holds_the_newest() {
        let mut t = Timeline { frames: day("KTLX", 10), playhead: 4, ..Default::default() };
        assert_eq!(t.live_start_frames(), 4..10);
        assert_eq!(t.frame_interval(), Duration::from_millis(100));
        t.playhead = 9;
        assert_eq!(t.frame_interval(), Duration::from_secs(2));
        assert_eq!(t.next_volume_from(9), Some(4));
    }

    #[test]
    fn minute_window_uses_scan_times_over_midnight_and_distinguishes_added_head() {
        let ids = ["KTLX20261205_234000_V06", "KTLX20261205_235500_V06", "KTLX20261206_000200_V06",
            "KTLX20261206_001000_V06", "KTLX20261206_001400_V06"].map(|name| Identifier::new(name.to_owned()));
        let mut timeline = Timeline::default();
        timeline.frames.extend_from_slice(&ids[..4]);
        assert_eq!(timeline.recent_minute_count(15, 3), 3);
        timeline.live_window = 3;
        timeline.playing = true;
        timeline.playhead = 3;
        timeline.sync_live_lap();
        timeline.append_head(ids[4].clone());
        assert_eq!(timeline.loop_bounds(), Some((1, 3)));
        assert_eq!(timeline.next_volume_from(3), Some(2));
        timeline.advance_volume(Some(2));
        assert_eq!(timeline.loop_bounds(), Some((2, 4)));
    }

    #[test]
    fn advancing_to_last_cut_volume_stays_in_cut_playback() {
        let mut timeline = Timeline::default();
        let day = timeline.date.format("%Y%m%d");
        timeline.frames = ["120000", "120500"].map(|time| Identifier::new(format!("KTLX{day}_{time}_V06"))).into();
        timeline.enable_cut_playback(true);
        timeline.playing = true;
        timeline.cut_index = 2;
        timeline.cut_count = 3;
        timeline.advance_volume(timeline.next_volume_from(0));
        assert_eq!(timeline.playhead, 1);
        assert_eq!(timeline.cut_index, 0);
        assert!(!timeline.following);
    }

    #[test]
    fn relisting_does_not_move_the_first_frame_of_a_frozen_lap() {
        let mut timeline = Timeline::default();
        let day = timeline.date.format("%Y%m%d");
        let frames = ["120000", "120500", "121000", "121500"]
            .map(|time| Identifier::new(format!("KTLX{day}_{time}_V06")));
        let key = ("KTLX".to_owned(), timeline.date);
        timeline.set_frames(frames[..3].to_vec(), key.clone());
        timeline.live_window = 3;
        timeline.playing = true;
        timeline.playhead = 0;
        timeline.sync_live_lap();
        timeline.set_frames(frames.to_vec(), key);
        assert!(timeline.current() == Some(&frames[0]));
        assert_eq!(timeline.loop_bounds(), Some((0, 2)));
    }

    #[test]
    fn rolling_live_chunks_leave_the_selected_synthetic_head_until_wrap() {
        let mut timeline = Timeline::default();
        let day = timeline.date.format("%Y%m%d");
        let archived = Identifier::new(format!("KTLX{day}_120000_V06"));
        let old = Identifier::new(format!("KTLX{day}_120500_LIVE"));
        let new = Identifier::new(format!("KTLX{day}_121000_LIVE"));
        let key = ("KTLX".to_owned(), timeline.date);
        timeline.frames.push(archived.clone());
        assert!(timeline.set_live_head(old.clone()));
        timeline.live_window = 3;
        timeline.playing = true;
        timeline.sync_live_lap();
        assert!(timeline.set_live_head(new.clone()));
        assert!(timeline.current() == Some(&old));
        timeline.set_frames(vec![archived.clone()], key);
        assert!(timeline.current() == Some(&old));
        let next = timeline.next_volume_from(timeline.playhead);
        timeline.advance_volume(next);
        assert!(timeline.current() == Some(&archived));
        assert!(timeline.frames == vec![archived, new]);
    }

    #[test]
    fn quick_loop_is_temporary_and_keeps_history_bounds_and_saved_speed() {
        let mut timeline = Timeline {
            frames: ["KTLX20261205_220000_V06", "KTLX20261205_221000_V06",
                "KTLX20261205_221500_V06", "KTLX20261205_222000_V06", "KTLX20261205_224000_V06"]
                .into_iter().map(|name| Identifier::new(name.to_owned())).collect(),
            following: false, playhead: 3, replay: Some((2, 4)), speed: 3.0,
            loop_enabled: false, ..Default::default()
        };
        assert!(timeline.set_quick_loop(true));
        assert_eq!(timeline.loop_bounds(), Some((2, 3)));
        assert_eq!(timeline.effective_speed(), 8.0);
        assert_eq!(timeline.effective_hold(), Duration::from_secs(1));
        assert_eq!(timeline.next_volume_from(3), Some(2));
        assert!(timeline.set_quick_loop(false));
        assert_eq!(timeline.loop_bounds(), Some((2, 4)));
        assert_eq!(timeline.effective_speed(), 3.0);
        assert_eq!(timeline.effective_hold(), Duration::from_secs(2));
        assert!(!timeline.loop_enabled);
    }

    #[test]
    fn time_axis_preserves_real_gaps() {
        let timeline = Timeline {
            forecast_hours: 0,
            frames: ["KTLX20261205_220000_V06", "KTLX20261205_220200_V06",
                "KTLX20261205_221000_V06"].into_iter().map(|name| Identifier::new(name.to_owned())).collect(),
            ..Default::default()
        };
        assert_eq!(timeline.time_fraction(timeline.frames[1].date_time().unwrap()), Some(0.2));
        assert_eq!(timeline.slot_fraction(1), 0.2);
    }

    #[test]
    fn visual_guard_caps_playback_at_eight_fps() {
        assert_eq!(super::frame_interval(16.0, true).as_millis(), 125);
        assert!(super::frame_interval(16.0, false).as_millis() < 125);
        assert_eq!(super::frame_interval(4.0, true).as_millis(), 250);
    }

    /// A day of volumes for `site`, one every five minutes from 00Z.
    fn day(site: &str, n: usize) -> Vec<Identifier> {
        (0..n)
            .map(|i| {
                let (h, m) = (i * 5 / 60, i * 5 % 60);
                Identifier::new(format!("{site}20260819_{h:02}{m:02}00_V06"))
            })
            .collect()
    }

    #[test]
    fn compass_snapshot_honors_playhead_replay_start_and_live_cut() {
        let mut t = Timeline { frames: day("KTLX", 200), playhead: 100, ..Default::default() };
        assert!(t.field_snapshot() == t.frames[95..=100]);
        t.replay = Some((98, 150));
        t.frames[100] = Identifier::new("KTLX20260819_082000_LIVE".into());
        assert!(t.field_snapshot() == t.frames[98..100]);
        t.playhead = 97;
        assert!(t.field_snapshot().is_empty());
    }

    #[test]
    fn station_playback_next_scan_respects_replay_and_live_wrap() {
        let mut t = Timeline { frames: day("KTLX", 6), playhead: 4, ..Default::default() };
        t.replay = Some((2, 4));
        assert_eq!(t.volumes_after(3).take(4).collect::<Vec<_>>(), [4, 2, 3, 4]);
        assert_eq!(t.next_volume_from(4), Some(2));
        assert_eq!(t.next_volume_from(3), Some(4));
        t.replay = None;
        t.live_window = 3;
        assert_eq!(t.volumes_after(4).take(3).collect::<Vec<_>>(), [5, 3, 4]);
        assert_eq!(t.next_volume_from(5), Some(3));
        t.loop_enabled = false;
        assert_eq!(t.volumes_after(4).collect::<Vec<_>>(), [5]);
        assert_eq!(t.next_volume_from(5), None);
    }

    #[test]
    fn terminal_hold_only_applies_before_an_actual_wrap() {
        let mut t = Timeline { frames: day("KTLX", 5), playhead: 3, replay: Some((1, 3)), ..Default::default() };
        assert_eq!(t.frame_interval(), Duration::from_secs(2));
        t.loop_enabled = false;
        assert_eq!(t.frame_interval(), Duration::from_millis(100));
        assert_eq!(t.next_volume_from(3), None);
        t.loop_enabled = true;
        t.cut_playback = true;
        t.set_cut_count(2);
        assert_eq!(t.frame_interval(), Duration::from_millis(100));
        t.cut_index = 1;
        assert_eq!(t.frame_interval(), Duration::from_secs(2));
    }

    #[test]
    fn terminal_paint_and_wrap_have_separate_deadlines() {
        let start = Instant::now();
        let mut t = Timeline { frames: day("KTLX", 2), playing: true, ..Default::default() };
        t.station_playback_deadlines(start, Some((1, start)));
        t.playhead = 1;
        let end = start + Duration::from_millis(100);
        assert_eq!(t.station_playback_deadlines(end, None).unwrap().0, Duration::from_millis(200));
        let painted = end + Duration::from_millis(80);
        assert_eq!(t.station_playback_deadlines(painted, Some((2, painted))).unwrap().0, Duration::from_secs(2));
        let live_update = painted + Duration::from_secs(1);
        assert_eq!(t.station_playback_deadlines(live_update, Some((3, live_update))).unwrap().0, Duration::from_secs(1));
        t.playhead = 0;
        let wrap = painted + Duration::from_millis(2010);
        assert_eq!(t.station_playback_deadlines(wrap, Some((4, wrap))).unwrap().0, Duration::from_millis(90));
    }

    #[test]
    fn missing_final_scan_holds_the_last_painted_scan_but_accepts_a_late_successor() {
        let start = Instant::now();
        let mut t = Timeline { frames: day("KTLX", 4), playhead: 2, playing: true, ..Default::default() };
        t.station_playback_deadlines(start, Some((11, start)));
        let wait = t.wrap_hold_remaining(start + Duration::from_millis(250));
        assert_eq!(wait, Duration::from_millis(1750));
        assert_eq!(t.next_ready_volume(wait.is_zero(), |id| id == &t.frames[0]), None);
        assert_eq!(t.next_ready_volume(wait.is_zero(), |id| id == &t.frames[0] || id == &t.frames[3]), Some(3));
        assert_eq!(t.next_ready_volume(t.wrap_hold_remaining(start + t.end_hold).is_zero(), |id| id == &t.frames[0]), Some(0));
    }

    #[test]
    fn station_playback_fallback_stays_inside_the_replay_window() {
        let t = Timeline {
            frames: day("KTLX", 6), playhead: 4, replay: Some((2, 4)), ..Default::default()
        };
        assert_eq!(t.next_ready_volume(true, |frame| frame == &t.frames[3]), Some(3));
        assert_eq!(t.next_ready_volume(true, |frame| frame == &t.frames[5] || frame == &t.frames[4]), None);
    }

    #[test]
    fn station_playback_paces_from_painted_scan_and_caps_extra_wait() {
        use std::time::Duration;

        let now = Instant::now();
        let mut t = Timeline { frames: day("KTLX", 3), playing: true, speed: 1.0, ..Default::default() };
        assert_eq!(t.station_playback_deadlines(now, None), Some((Duration::from_millis(1500), Duration::from_millis(1500))));
        let drawn = now + Duration::from_secs(2);
        let first_draw = Some((4, drawn));
        assert_eq!(t.station_playback_deadlines(drawn + Duration::from_millis(20), first_draw), Some((Duration::from_millis(980), Duration::from_millis(1480))));
        assert_eq!(t.station_playback_deadlines(drawn + Duration::from_millis(1200), first_draw), Some((Duration::ZERO, Duration::from_millis(300))));
        t.playhead = 1;
        let next = drawn + Duration::from_secs(9);
        assert_eq!(t.station_playback_deadlines(next, Some((5, next))), Some((Duration::from_secs(1), Duration::from_millis(1500))));
    }

    #[test]
    fn station_playback_early_refresh_preserves_phase_and_gap_deadlines() {
        let start = Instant::now();
        let mut t = Timeline { frames: day("KTLX", 4), playing: true, speed: 8.0, ..Default::default() };
        let ms = Duration::from_millis;
        let first = Some((1, start));
        assert_eq!(t.station_playback_deadlines(start + ms(116), first), Some((ms(9), ms(134))));
        assert_eq!(t.station_playback_deadlines(start + ms(118), first), Some((ms(0), ms(132))));
        t.playhead = 1;
        let early = start + ms(120);
        // The next scan remains targeted at 250 ms, even across an upload in progress.
        assert_eq!(t.station_playback_deadlines(early, None), Some((ms(250), ms(250))));
        assert_eq!(t.station_playback_deadlines(early, Some((2, early))), Some((ms(130), ms(250))));
        t.playhead = 2;
        assert_eq!(t.station_playback_deadlines(start + ms(250), Some((3, start + ms(250)))), Some((ms(125), ms(250))));
        t.playhead = 3;
        let end = start + ms(375);
        assert_eq!(t.station_playback_deadlines(end + ms(1991), Some((4, end))), Some((ms(9), ms(134))));
        assert_eq!(t.station_playback_deadlines(end + ms(1995), Some((4, end))), Some((ms(0), ms(130))));
        t.playhead = 0;
        let wrapped = end + ms(1995);
        assert_eq!(t.station_playback_deadlines(wrapped, Some((5, wrapped))), Some((ms(130), ms(250))));
    }

    #[test]
    fn station_playback_does_not_flash_the_scan_after_a_late_refresh() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut t = Timeline { frames: day("KTLX", 4), playing: true, speed: 8.0, ..Default::default() };
        t.station_playback_deadlines(start, Some((1, start)));
        t.playhead = 1;
        let late = Some((2, start + ms(152)));
        // A 27 ms delay must not turn the next 125 ms scan into a 99 ms flash.
        assert!(!t.station_playback_deadlines(start + ms(251), late).unwrap().0.is_zero());
        assert_eq!(t.station_playback_deadlines(start + ms(263), late).unwrap().0, Duration::ZERO);
        // Recover the remaining 13 ms on the following scan, without phase drift.
        t.playhead = 2;
        let next = Some((3, start + ms(263)));
        assert_eq!(t.station_playback_deadlines(start + ms(375), next).unwrap().0, Duration::ZERO);
        t.playhead = 3;
        let last = Some((4, start + ms(402)));
        assert!(!t.station_playback_deadlines(start + ms(2375), last).unwrap().0.is_zero());
        assert_eq!(t.station_playback_deadlines(start + ms(2402), last).unwrap().0, Duration::ZERO);
    }

    #[test]
    fn station_playback_corrects_small_draw_delays_without_catching_up_after_a_stall() {
        let start = Instant::now();
        let mut timeline = Timeline { frames: day("KTLX", 3), playing: true, speed: 4.0, ..Default::default() };
        assert_eq!(timeline.station_playback_deadlines(start, Some((1, start))),
            Some((Duration::from_millis(250), Duration::from_millis(500))));
        timeline.playhead = 1;
        let late = start + Duration::from_millis(275);
        assert_eq!(timeline.station_playback_deadlines(late, Some((2, late))),
            Some((Duration::from_millis(225), Duration::from_millis(500))));
        timeline.playhead = 2;
        let stalled = start + Duration::from_millis(975);
        assert_eq!(timeline.station_playback_deadlines(stalled, Some((3, stalled))),
            Some((Duration::from_secs(2), Duration::from_millis(2250))));
    }

    #[test]
    fn forecast_recovery_waits_for_frames_and_tracks_listing_growth() {
        let mut timeline = Timeline { following: false, seek_forecast_hour: Some(2), ..Default::default() };
        let key = ("KTLX".into(), timeline.date);
        timeline.set_frames(vec![], key.clone());
        assert_eq!(timeline.forecast_hour(), Some(2));
        timeline.set_frames(day("KTLX", 4), key.clone());
        assert_eq!(timeline.playhead, 5);
        assert_eq!(timeline.forecast_hour(), Some(2));
        timeline.set_frames(day("KTLX", 6), key);
        assert_eq!(timeline.playhead, 7);
        assert_eq!(timeline.forecast_hour(), Some(2));
        timeline.go_head();
        assert_eq!(timeline.forecast_hour(), None);
    }

    #[test]
    fn replay_recovery_uses_times_when_the_listing_changes() {
        let old = day("KTLX", 6);
        let mut timeline = Timeline {
            following: false,
            seek_target: old[3].date_time(),
            replay_time_range: old[1].date_time().zip(old[4].date_time()),
            ..Default::default()
        };
        let key = ("KTLX".into(), timeline.date);
        timeline.set_frames(vec![], key.clone());
        assert!(timeline.replay_time_range.is_some());
        timeline.set_frames(old[1..].to_vec(), key);
        assert_eq!(timeline.playhead, 2);
        assert_eq!(timeline.replay, Some((0, 3)));
    }


    #[test]
    fn selected_time_tracks_live_loop_and_pending_archive_seek() {
        let mut timeline = Timeline::default();
        let date = timeline.date;
        timeline.set_frames(day("KTLX", 3), ("KTLX".into(), date));
        timeline.playhead = 0;
        assert!(timeline.following);
        let first = timeline.frames[0].date_time().unwrap();
        assert_eq!(timeline.selected_time(), Some(first));
        timeline.frames.clear();
        timeline.seek_target = Some(first);
        assert_eq!(timeline.selected_time(), Some(first));
        timeline.frames = day("KTLX", 3);
        let next_day = first + chrono::Duration::days(1);
        timeline.seek_target = Some(next_day);
        assert_eq!(timeline.selected_time(), Some(next_day), "a pending archive seek wins over retained frames");
    }

    #[test]
    fn manual_loop_navigation_supersedes_pending_seek() {
        let mut timeline = Timeline::default();
        let date = timeline.date;
        timeline.set_frames(day("KTLX", 3), ("KTLX".into(), date));
        let stale_target = timeline.frames[2].date_time().unwrap();
        timeline.seek_target = Some(stale_target);
        timeline.go_begin();
        assert_eq!(timeline.selected_time(), timeline.frames[0].date_time());
        assert!(timeline.seek_target.is_none());

        timeline.seek_target = Some(stale_target);
        timeline.step(1);
        assert_eq!(timeline.selected_time(), timeline.frames[1].date_time());
        assert!(timeline.seek_target.is_none());
    }

    #[test]
    fn incomplete_tdwr_listing_keeps_good_hours_and_defers_seek_in_a_failed_hour() {
        let a = Identifier::new("TOKC20260801_082713_TDWR".into());
        let b = Identifier::new("TOKC20260801_090000_TDWR".into());
        let target = b.date_time().unwrap();
        let date = target.date_naive();
        let key = ("TOKC".into(), date);
        let mut timeline = Timeline {
            date,
            following: false,
            seek_target: Some(target),
            ..Default::default()
        };

        timeline.set_tdwr_frames(vec![a.clone()], key.clone(), 1 << 9);
        assert!(timeline.frames == vec![a.clone()]);
        assert_eq!(timeline.seek_target, Some(target));
        assert_eq!(timeline.missing_tdwr_hours, 1 << 9);

        timeline.set_tdwr_frames(vec![b.clone()], key, 0);
        assert!(timeline.current() == Some(&b));
        assert!(timeline.frames == vec![a, b]);
        assert_eq!(timeline.seek_target, None);
        assert_eq!(timeline.missing_tdwr_hours, 0);
    }

    #[test]
    fn return_to_live_exits_archive_day_and_pending_seek() {
        let mut timeline = Timeline::default();
        timeline.date = timeline.date.pred_opt().unwrap();
        timeline.seek_target = Some(Utc::now() - chrono::Duration::days(1));
        timeline.following = false;
        timeline.playing = true;
        timeline.go_head();
        assert_eq!(timeline.date, Utc::now().date_naive());
        assert!(timeline.seek_target.is_none());
        assert!(timeline.following);
        assert!(!timeline.playing);
    }

    #[test]
    fn historical_head_does_not_repin_steps_scrubs_or_playback_to_live() {
        let mut t = Timeline::default();
        t.date = t.date.pred_opt().unwrap();
        t.set_frames(day("KTLX", 3), ("KTLX".into(), t.date));
        t.following = false;
        t.playhead = 1;
        t.step(1);
        assert!(!t.following);
        t.scrub_to(2, 0.0);
        assert!(!t.following);
        t.playhead = 1;
        t.playing = true;
        t.last_advance = None;
        assert!(t.tick());
        assert!(!t.following);
    }

    #[test]
    fn switching_sites_mid_loop_does_not_land_in_the_small_hours() {
        let mut t = Timeline::default();
        let today = t.date;
        // A live loop over the newest dozen frames of one radar's day.
        t.set_frames(day("KTLX", 280), ("KTLX".into(), today));
        t.toggle_play();
        let first_ready = t.live_start_frames().next();
        t.advance_volume(first_ready);
        assert!(t.live_looping(), "looping the tail of KTLX");
        let looped_at = t.playhead;
        assert!(looped_at > 12, "loop starts near the head, not the start");

        // The same index in another radar's listing is a different moment entirely.
        t.set_frames(day("KFWS", 24), ("KFWS".into(), today));
        assert_eq!(
            t.playhead, 23,
            "new site starts at its head, not index {looped_at}"
        );
        assert!(t.following);
    }

    #[test]
    fn a_scrubbed_pane_keeps_its_time_across_a_site_switch() {
        let mut t = Timeline::default();
        let today = t.date;
        t.set_frames(day("KTLX", 280), ("KTLX".into(), today));
        t.step(-100); // scrub back; un-pins from live
        assert!(!t.following);
        let want = t.current().unwrap().date_time().unwrap();

        // The app clears the old site's frames and hands the time over as a seek target.
        t.seek_target = Some(want);
        t.frames.clear();
        t.playhead = 0;
        t.set_frames(day("KFWS", 280), ("KFWS".into(), today));
        assert_eq!(t.current().unwrap().date_time(), Some(want));
    }

    #[test]
    fn linked_time_limit_is_inclusive_and_rejects_unknown_sources() {
        let mut timeline = Timeline::default();
        let date = NaiveDate::from_ymd_opt(2026, 8, 19).unwrap();
        timeline.set_frames(day("KTLX", 2), ("KTLX".into(), date));
        let time = timeline.current().unwrap().date_time().unwrap();
        timeline.alignment_target = Some(time - chrono::Duration::seconds(120));
        assert_eq!(timeline.alignment_offset_seconds(), Some(120));
        assert!(timeline.alignment_acceptable(Some(120)));
        assert!(!timeline.alignment_acceptable(Some(119)));
        timeline.alignment_target = Some(time + chrono::Duration::seconds(120));
        assert_eq!(timeline.alignment_offset_seconds(), Some(-120));
        assert!(timeline.alignment_acceptable(Some(120)));
        timeline.alignment_target = Some(time + chrono::Duration::milliseconds(120_001));
        assert!(!timeline.alignment_acceptable(Some(120)));
        timeline.frames.clear();
        assert!(!timeline.alignment_acceptable(Some(120)));
        assert!(timeline.alignment_acceptable(None));
        timeline.alignment_target = None;
        assert!(timeline.alignment_acceptable(Some(0)));
    }

    #[test]
    fn linked_timeline_uses_its_nearest_volume() {
        let mut leader = Timeline::default();
        let mut follower = Timeline::default();
        let date = NaiveDate::from_ymd_opt(2026, 8, 19).unwrap();
        leader.date = date;
        follower.date = date;
        leader.set_frames(day("KTLX", 20), ("KTLX".into(), date));
        follower.set_frames(day("KFWS", 10), ("KFWS".into(), date));
        leader.playhead = 7;

        follower.align_to(leader.current().unwrap().date_time().unwrap(), false, false);

        assert_eq!(follower.playhead, 7);
        assert!(!follower.following);

        let tomorrow = leader.current().unwrap().date_time().unwrap() + chrono::Duration::days(1);
        follower.align_to(tomorrow, false, false);
        assert_eq!(follower.date, tomorrow.date_naive());
        assert_eq!(follower.seek_target, Some(tomorrow));
    }

    #[test]
    fn source_lock_requires_the_identical_radar_object() {
        let mut timeline = with_frames(4);
        timeline.playhead = 0;
        let exact = timeline.frames[2].clone();
        assert!(timeline.align_to_source(&exact, false, false));
        assert_eq!(timeline.playhead, 2);
        assert!(!timeline.following);

        let other_site = Identifier::new("KFWS20130520_000200_V06".into());
        assert!(!timeline.align_to_source(&other_site, false, false));
        assert_eq!(timeline.playhead, 2, "a failed exact match changes nothing");
    }

    #[test]
    fn source_lock_keeps_a_late_cut_in_its_original_volume() {
        let mut timeline = with_frames(4);
        let source = timeline.frames[0].clone();
        timeline.date = source.date_time().unwrap().date_naive();
        let late_cut = source.date_time().unwrap() + chrono::Duration::seconds(55);
        timeline.align_linked(late_cut, None, false, false);
        assert_eq!(timeline.playhead, 1, "time matching alone would select the next volume");
        timeline.align_linked(late_cut, Some(&source), false, false);
        assert_eq!(timeline.playhead, 0, "an exact source must take priority over a late cut timestamp");
        let another_site = Identifier::new("KFWS20130520_000000_V06".into());
        timeline.align_linked(late_cut, Some(&another_site), false, false);
        assert_eq!(timeline.playhead, 1, "different stations still align by nearest valid time");
    }

    #[test]
    fn live_never_installs_a_listing_older_than_the_loop_window() {
        let mut t = Timeline::default();
        let today = t.date;
        t.set_frames(day("KFTG", 24), ("KFTG".into(), today));
        t.live_window = 10;
        t.playing = true;
        t.playhead = 2; // looping near the start of a short listing

        // The day's full listing lands: the same index is now the small hours of the morning.
        t.set_frames(day("KFTG", 280), ("KFTG".into(), today));
        assert!(
            t.playhead >= 270,
            "LIVE must land inside the live window, got {}",
            t.playhead
        );

        // A scrubbed timeline is not pinned and keeps the frame the user chose.
        t.following = false;
        t.playhead = 2;
        t.set_frames(day("KFTG", 280), ("KFTG".into(), today));
        assert_eq!(t.playhead, 2, "archive scrubbing is untouched");
    }

    #[test]
    fn empty_timeline_is_safe() {
        let mut t = Timeline::default();
        assert!(t.at_head());
        t.step(3);
        assert_eq!(t.playhead, 0);
        t.go_head();
        assert_eq!(t.playhead, 0);
        assert!(!t.tick(), "no playback without frames");
    }

    #[test]
    fn playhead_math_clamps_and_loops() {
        let n = 5usize;
        let clamp = |p: i32| p.clamp(0, n as i32 - 1) as usize;
        assert_eq!(clamp(-2), 0);
        assert_eq!(clamp(9), 4);
        let next = |p: usize| if p + 1 < n { p + 1 } else { 0 };
        assert_eq!(next(4), 0);
        assert_eq!(next(2), 3);
    }

    /// Build a timeline with `n` valid archive frames (names parse to real times).
    fn with_frames(n: usize) -> Timeline {
        Timeline {
            frames: (0..n)
                .map(|i| Identifier::new(format!("KTLX20130520_{:02}{:02}00_V06", i / 60, i % 60)))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn live_slot_survives_listings_and_completed_volume_replaces_it_once() {
        let mut timeline = with_frames(3);
        timeline.playing = true;
        timeline.playhead = 1;
        let selected = timeline.current().cloned().unwrap();
        let live = Identifier::new("KTLX20130520_000300_LIVE".into());
        assert!(timeline.set_live_head(live.clone()));
        assert_eq!(timeline.current().unwrap().name(), selected.name());
        let date = live.date_time().unwrap().date_naive();
        let history = timeline.frames[..3].to_vec();
        timeline.set_frames(history.clone(), ("KTLX".into(), date));
        assert_eq!(timeline.frames.last().unwrap().name(), live.name());
        assert_eq!(timeline.current().unwrap().name(), selected.name());
        let mut completed = history;
        completed.push(Identifier::new("KTLX20130520_000300_V06".into()));
        timeline.playhead = timeline.frames.len() - 1;
        timeline.set_frames(completed, ("KTLX".into(), date));
        assert_eq!(timeline.frames.len(), 4);
        assert!(timeline.current().unwrap().name().ends_with("_V06"));
        assert!(!timeline.set_live_head(live), "completed volume never becomes partial again");
    }

    #[test]
    fn live_rollover_preserves_selected_identity_and_rejects_late_days() {
        let old = Identifier::new("KTLX20130520_235000_V06".into());
        let mut timeline = Timeline { frames: vec![old.clone()], playing: true, ..Default::default() };
        assert!(timeline.set_live_head(Identifier::new("KTLX20130520_235500_LIVE".into())));
        assert!(timeline.set_live_head(Identifier::new("KTLX20130521_000100_LIVE".into())));
        assert_eq!(timeline.current().unwrap().name(), old.name());
        assert_eq!(timeline.frames.len(), 2, "only one mutable slot retained");
        assert_eq!(timeline.date, chrono::NaiveDate::from_ymd_opt(2013, 5, 21).unwrap());
        assert!(timeline.frames_key.is_none());
        assert!(!timeline.set_live_head(Identifier::new("KTLX20130520_235500_LIVE".into())));
        timeline.following = false;
        assert!(!timeline.set_live_head(Identifier::new("KTLX20130521_000600_LIVE".into())));
    }

    #[test]
    fn live_autoplay_before_listing_stays_at_the_newest_scan_until_ready() {
        let mut t = Timeline::default();
        t.start_live_loop();
        t.start_live_loop();
        assert!(t.playing && t.starting_live_loop);
        let frames = with_frames(6).frames;
        let key = ("KTLX".into(), frames[0].date_time().unwrap().date_naive());
        t.set_frames(frames, key);
        assert_eq!(t.playhead, 5);
        assert!(t.following && t.playing && t.starting_live_loop);
        t.toggle_play();
        t.append_head(Identifier::new("KTLX20130520_000600_V06".into()));
        assert!(t.at_head() && !t.playing && !t.starting_live_loop);
        t.go_begin();
        t.start_live_loop();
        assert!(!t.playing && !t.following);
    }

    #[test]
    fn a_single_scan_budget_releases_a_buffered_lap_and_tracks_the_new_head() {
        let mut t = with_frames(4);
        t.following = true;
        t.live_window = 3;
        t.playhead = 3;
        t.toggle_play();
        t.buffered_live_end = t.frames[3].date_time();
        t.advance_volume(Some(1));
        t.live_window = 1;
        t.sync_live_lap();
        assert!(t.at_head());
        assert!(t.starting_live_loop && t.playing);
        assert!(t.buffered_live_end.is_none());
        t.append_head(Identifier::new("KTLX20130520_000400_V06".into()));
        assert!(t.at_head());
        t.live_window = 3;
        t.sync_live_lap();
        assert_eq!(t.live_start_frames(), 2..5);
        t.toggle_play();
        assert!(!t.playing);
    }

    #[test]
    fn pausing_inside_a_live_loop_keeps_the_selected_scan_displayable() {
        let mut t = with_frames(8);
        t.following = true;
        t.live_window = 4;
        t.playhead = 7;
        t.toggle_play();
        assert!(!t.showing_loop_history());
        t.advance_volume(Some(4));
        assert!(t.showing_loop_history());
        t.toggle_play();
        assert!(!t.playing && t.showing_loop_history());
        assert_eq!(t.playhead, 4);
        t.toggle_play();
        assert!(t.playing && t.showing_loop_history());
        t.toggle_play();
        t.playhead = 0;
        assert!(!t.showing_loop_history(), "outside the current window");
        t.playhead = 7;
        assert!(!t.showing_loop_history(), "a stopped head needs its own fresh timestamp");
        t.scrub_to(5, 0.);
        assert!(!t.showing_loop_history(), "archive is separate from the live loop");
    }

    #[test]
    fn toggle_play_at_live_head_starts_rolling_loop() {
        let mut t = with_frames(15);
        t.live_window = 10;
        t.following = true;
        t.playhead = 14; // at head
        t.toggle_play();
        assert!(t.playing);
        assert!(t.following, "live loop stays pinned to the head");
        assert_eq!(t.playhead, 14, "the live head remains visible while buffering");
        assert!(t.starting_live_loop);
        assert_eq!(t.live_start_frames(), 5..15);
        t.append_head(Identifier::new("KTLX20131231_120000".into()));
        assert_eq!(t.playhead, 15, "a newer head can paint while buffering");
        t.advance_volume(Some(6));
        assert!(!t.starting_live_loop);
    }

    #[test]
    fn live_loop_keeps_its_completed_endpoint_when_the_head_advances() {
        let mut t = with_frames(5);
        t.live_window = 4;
        t.playing = true;
        t.playhead = 4;
        t.buffered_live_end = t.frames[4].date_time();
        let mut frames = t.frames.clone();
        t.playhead = 1;
        frames.push(Identifier::new("KTLX20131231_120000".into()));
        t.set_frames(frames, ("KTLX".into(), t.date));
        assert_eq!(t.playhead, 1, "a newer listing must not skip the first scan of the lap");
        t.playhead = 4;
        t.set_live_head(Identifier::new("KTLX20131231_120600_LIVE".into()));
        assert_eq!(t.live_start_frames(), 2..6);
        assert_eq!(t.buffered_live_frames(), Some(1..5));
        assert_eq!(t.next_volume_from(4), Some(1), "the active lap must wrap before new scans");
        t.buffered_live_end = t.frames[5].date_time();
        assert_eq!(t.next_volume_from(5), Some(2));
        t.go_head();
        assert!(t.buffered_live_end.is_none());
    }

    #[test]
    fn live_loop_wraps_to_window_start_and_keeps_following() {
        let mut t = with_frames(15);
        t.live_window = 10;
        t.following = true;
        t.playing = true;
        t.playhead = 14; // last frame → tick wraps
        assert!(t.tick(), "first tick fires immediately");
        assert_eq!(t.playhead, 5, "wrap to len - window");
        assert!(t.following, "still live");
    }

    #[test]
    fn archive_loop_wraps_to_zero_unpinned() {
        let mut t = with_frames(5);
        t.following = false;
        t.playing = true;
        t.playhead = 4;
        assert!(t.tick());
        assert_eq!(t.playhead, 0, "archive loop restarts from the beginning");
        assert!(!t.following);
    }

    #[test]
    fn appended_head_slides_the_window() {
        let mut t = with_frames(12);
        t.live_window = 10;
        t.following = true;
        t.playing = true;
        t.playhead = 2; // mid-window
        let before = t.frames.len();
        t.append_head(Identifier::new("DEBO20261119_001000_DWD~partial-3df".into()));
        assert_eq!(t.frames.len(), before, "partial DWD live frame cannot occupy an archive slot");
        t.append_head(Identifier::new("KTLX20130520_0012_00_V06".to_string()));
        assert_eq!(t.frames.len(), before + 1, "head appended");
        assert_eq!(
            t.playhead, 2,
            "playhead unmoved; window slides on next wrap"
        );
        assert!(t.live_looping());
    }

    #[test]
    fn stopped_live_playhead_selects_the_appended_scan_even_at_midnight() {
        let mut t = with_frames(12);
        t.following = true;
        t.playing = false;
        let head = Identifier::new("KTLX20130521_000000".to_string());
        t.append_head(head.clone());
        assert_eq!(t.current().map(Identifier::name), Some(head.name()));
        assert_eq!(t.date, head.date_time().unwrap().date_naive());
    }

    #[test]
    fn a_seek_survives_a_listing_it_cannot_land_on() {
        let mut t = Timeline::default();
        let day_frames = day("KTLX", 288);
        let target = day_frames[144].date_time().expect("frame time parses");
        t.seek_target = Some(target);
        t.replay_span_min = 60;
        // The first listing after a site switch can arrive empty; the seek must outlive it.
        t.set_frames(Vec::new(), ("KTLX".into(), t.date));
        assert_eq!(t.seek_target, Some(target));
        assert_eq!(t.replay_span_min, 60);

        t.set_frames(day_frames, ("KTLX".into(), t.date));
        assert_eq!(t.seek_target, None);
        assert_eq!(t.replay, Some((138, 150)));
    }

    #[test]
    fn a_listing_too_thin_to_bracket_does_not_loop_one_frame_forever() {
        let mut t = Timeline::default();
        let frames = day("KTLX", 1);
        let target = frames[0].date_time().expect("frame time parses");
        t.seek_target = Some(target);
        t.replay_span_min = 60;
        t.set_frames(frames, ("KTLX".into(), t.date));
        // A single-volume listing: both ends of the window land on it. Seek there, but do not
        // call it a replay.
        assert_eq!(t.replay, None);
        assert!(!t.playing);
    }

    #[test]
    fn a_replay_bundle_brackets_its_event_and_loops_inside_the_window() {
        let mut t = Timeline::default();
        let day_frames = day("KTLX", 288); // 24 h at 5-minute volumes
        let target = day_frames[144].date_time().expect("frame time parses"); // 12:00Z
        t.seek_target = Some(target);
        t.replay_span_min = 60;
        t.set_frames(day_frames, ("KTLX".into(), t.date));

        // Half an hour either side of noon, at 5-minute frames: 6 frames back, 6 forward.
        assert_eq!(t.replay, Some((138, 150)));
        assert_eq!(t.playhead, 138, "starts before the event, not on it");
        assert!(t.playing && t.loop_enabled);
        assert_eq!(t.export_frames(), t.frames[138..=150].iter().map(|f| f.name().to_owned()).collect::<Vec<_>>());
        let cursor = t.begin_export();
        assert!(t.replay.is_none() && !t.playing);
        t.playhead = 150;
        cursor.restore(&mut t);
        assert_eq!(t.replay, Some((138, 150)));
        assert_eq!(t.playhead, 138);
        assert!(t.playing);

        // Playback wraps at the end of the window instead of running on into the afternoon.
        t.playhead = 150;
        t.last_advance = None;
        assert!(t.tick());
        assert_eq!(t.playhead, 138);

        // Taking the playhead back by hand ends the bundle.
        t.step(1);
        assert_eq!(t.replay, None);
    }

    #[test]
    fn loop_export_restores_forecast_hour_and_cut_cursor() {
        let mut timeline = Timeline { frames: day("KTLX", 10), following: false, ..Timeline::default() };
        timeline.playhead = 11;
        assert_eq!(timeline.forecast_hour(), Some(2));
        let forecast = timeline.begin_export();
        timeline.frames = day("KTLX", 11);
        forecast.restore(&mut timeline);
        assert_eq!(timeline.forecast_hour(), Some(2));

        timeline.playhead = 3;
        let name = timeline.current().unwrap().name().to_owned();
        timeline.enable_cut_playback(true);
        timeline.set_cut_count(5);
        timeline.cut_index = 2;
        let cut = timeline.begin_export();
        assert!(!timeline.cut_playback);
        timeline.frames.remove(0);
        cut.restore(&mut timeline);
        assert_eq!(timeline.current().unwrap().name(), name);
        assert!(timeline.cut_playback);
        assert_eq!(timeline.cut_index, 2);
    }
}
