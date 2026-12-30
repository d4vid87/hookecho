//! A single map pane's state: camera, selected radar product, and its loaded volume.
//!
//! `HookEchoApp` holds a `Vec<MapView>` (one for now; a grid when multi-pane lands in U9).
//! All per-pane UI state lives here so the app shell stays a thin orchestrator.

use chrono::{DateTime, Utc};
use lru::LruCache;
use std::num::NonZeroUsize;
use std::sync::Arc;
use wxdata::clock::Instant;
use wxdata::level2::{self, BinnedSweep, Moment, Scan};

/// How many binned sweeps one volume keeps. A sweep is ~1.3 MB.
///
/// Twelve was below the number of tilts in a volume, which is the one size it must not be: VCP
/// 212 has 14 unique elevations and VCP 215 has 15, and anything that walks the tilts in order —
/// the derived products, CAPPI, a cross-section, the three dual-pol passes — evicted each entry
/// just before coming back to it. A sequential scan through an LRU shorter than the scan is the
/// textbook miss-every-time case, and it ran on the UI thread once per volume.
///
/// 32 holds two moments' worth of a full volume, which is what flipping between reflectivity and
/// velocity actually asks for. The browser keeps half that: its heap is 32-bit and it is already
/// holding the volumes themselves.
const BINNED_CACHE: usize = if cfg!(target_arch = "wasm32") { 16 } else { 32 };
type ObservationKey = (Moment, usize, Option<i64>);

/// Whether `new` is `old` with tilts only added on the end, so every existing tilt index still
/// points at the same elevation.
///
/// This is the ordinary shape of a live volume: chunks arrive every ten or twenty seconds and each
/// one appends the next sweep. Treating that as "the tilt set changed" threw away every binned
/// sweep in the volume, and the UI thread re-binned all of them on the next frame — a visible hitch
/// once per chunk, for the whole life of the volume. A VCP restart or a re-ordered merge really
/// does shift the indices, and still clears.
///
/// Compared with the same 0.15 degree tolerance the caller uses to match a changed tilt: the angles
/// are recomputed from the merged scan each time and need not be bit-identical.
fn tilts_only_grew(old: &[f32], new: &[f32]) -> bool {
    new.len() >= old.len() && old.iter().zip(new).all(|(a, b)| (a - b).abs() < 0.15)
}

/// How many volumes a pane keeps after the playhead has moved off them.
///
/// `Volume::new` is called every time the playhead lands on a frame, and a fresh `Volume` starts
/// with an empty [`BINNED_CACHE`] — so a ten-frame loop re-binned every sweep it showed, every
/// lap, forever. Keeping the volumes themselves means each (moment, tilt) is binned once per
/// volume instead of four times a second.
///
/// Sized to cover a 21-frame loop. A browser run with only two retained volumes binned 417 sweeps
/// in about two minutes while showing 21 frames: nearly every frame was binned again on each lap.
/// The scan behind each entry is shared with the decoded-volume cache, and the separate pane
/// binned-byte cap still evicts old sweeps when a site's bins are too large to fit.
const RECENT_VOLUMES: usize = if cfg!(target_os = "android") {
    8
} else {
    24
};

pub(crate) type BinnedKey = (Moment, usize, bool, Option<i64>, bool);

struct PendingDisplay {
    result: std::sync::mpsc::Receiver<anyhow::Result<BinnedSweep>>,
    abort: futures_util::future::AbortHandle,
}

impl Drop for PendingDisplay {
    fn drop(&mut self) { self.abort.abort(); }
}

/// A decoded volume plus lazily-binned sweeps for the moments/tilts the user has viewed.
pub struct Volume {
    /// Shared with the app's decoded-volume LRU: the cache and every pane showing this volume
    /// point at one allocation, so a scrub or a live arrival costs a refcount, not a deep copy.
    pub scan: Arc<Scan>,
    /// AWS object name; used to detect when a newer volume has arrived.
    pub name: String,
    pub time: DateTime<Utc>,
    /// Human-readable VCP label for the toolbox, e.g. "VCP 212 (Precipitation, SZ-2)".
    pub vcp: String,
    /// Sorted, deduped tilt angles; the tilt index selects into this.
    pub elevations: Vec<f32>,
    /// Acquisition order, including repeated low-level cuts at the same display tilt.
    pub cuts: Vec<level2::CutTime>,
    /// Which moments *this* volume carries (the pane keeps the wider union for its UI rows).
    pub moments: [bool; Moment::ALL.len()],
    binned: LruCache<BinnedKey, Arc<BinnedSweep>>,
    pending_display: LruCache<BinnedKey, PendingDisplay>,
    next_display_retry: Option<(BinnedKey, Instant)>,
    /// Set once a live chunk has been merged in. Such a volume is still being written — half its
    /// tilts may not have arrived — so it must never be kept and shown again later in place of
    /// the complete archived volume of the same name.
    live: bool,
    pub live_status: Option<wxdata::live::ScanStatus>,
    observation_times: std::cell::RefCell<Vec<(ObservationKey, Option<level2::ObservationTime>)>>,
}

impl Volume {
    fn low_cut(&self) -> Option<usize> {
        self.elevations.iter().position(|angle| (*angle - 0.5).abs() < 0.15)
    }

    fn tilt_for_moment(&self, moment: Moment, tilt: usize) -> usize {
        if self.elevations.get(tilt).is_some_and(|angle| self.moment_at_elevation(moment, *angle)) {
            return tilt;
        }
        let previous = self.elevations.get(tilt).copied().unwrap_or(0.5);
        self.available_tilts(moment).into_iter().min_by(|&a, &b| {
            (self.elevations[a] - previous).abs().total_cmp(&(self.elevations[b] - previous).abs())
        }).unwrap_or(tilt)
    }

    fn moment_at_elevation(&self, moment: Moment, angle: f32) -> bool {
        self.cuts.iter().any(|cut| (angle - cut.elevation_deg).abs() < 0.15
            && level2::cut_has_moment(&self.scan, *cut, moment))
    }

    pub fn available_tilts(&self, moment: Moment) -> Vec<usize> {
        self.elevations.iter().enumerate()
            .filter(|(_, angle)| self.moment_at_elevation(moment, **angle))
            .map(|(index, _)| index)
            .collect()
    }

    fn binned_bytes(&self) -> usize {
        self.binned.iter().map(|(_, s)| s.data.len() + s.data16.as_ref().map_or(0, |v| v.len() * 2)).sum()
    }

    pub fn new(scan: Arc<Scan>, name: String, time: DateTime<Utc>) -> Self {
        let vcp = scan.coverage_pattern_number().to_string();
        let elevations = level2::elevation_angles(&scan);
        let cuts = level2::cut_chronology(&scan);
        let moments = level2::available_moments(&scan);
        Self {
            scan,
            name,
            time,
            vcp,
            elevations,
            cuts,
            moments,
            binned: LruCache::new(NonZeroUsize::new(BINNED_CACHE).unwrap()),
            pending_display: LruCache::new(NonZeroUsize::new(8).unwrap()),
            next_display_retry: None,
            live: false,
            live_status: None,
            observation_times: Default::default(),
        }
    }

    /// Apply a live merged volume: swap in the new scan, recompute tilts, and evict only the
    /// binned sweeps whose tilts changed (a shifted tilt set clears the whole cache to be safe).
    pub fn apply_live(
        &mut self,
        scan: Arc<Scan>,
        name: String,
        time: DateTime<Utc>,
        changed: &[f32],
        status: wxdata::live::ScanStatus,
    ) {
        self.live_status = Some(status);
        // The first chunks of a new volume carry the metadata and a sweep with no radials yet, so
        // the merged scan has no elevation angles at all. Applying it emptied the tilt list, blanked
        // the moment rows, and made the next frame's bin fail with "tilt 0 out of range". Keep
        // showing the volume we have until the new one has a tilt in it.
        let new_elev = level2::elevation_angles(&scan);
        if new_elev.is_empty() {
            return;
        }
        self.pending_display.clear(); // Late results belong to the previous scan revision.
        self.next_display_retry = None;
        self.observation_times.borrow_mut().clear();
        self.scan = scan;
        if !tilts_only_grew(&self.elevations, &new_elev) {
            self.binned.clear(); // tilt indices may have shifted
        } else {
            for angle in changed {
                if let Some(idx) = new_elev.iter().position(|e| (e - angle).abs() < 0.15) {
                    let stale: Vec<_> = self
                        .binned
                        .iter()
                        .map(|(k, _)| *k)
                        .filter(|(_, t, _, _, _)| *t == idx)
                        .collect();
                    for k in stale {
                        self.binned.pop(&k);
                    }
                }
            }
        }
        self.elevations = new_elev;
        self.cuts = level2::cut_chronology(&self.scan);
        self.moments = level2::available_moments(&self.scan);
        self.vcp = self.scan.coverage_pattern_number().to_string();
        self.name = name;
        self.time = time;
        self.live = true;
    }

    pub fn end_live(&mut self) {
        if let Some(status) = &mut self.live_status {
            status.stream_active = false;
        }
    }

    pub(crate) fn observation_time(&self, moment: Moment, tilt: usize, cut: Option<i64>) -> Option<level2::ObservationTime> {
        let key = (moment, tilt, cut);
        let mut cache = self.observation_times.borrow_mut();
        if let Some((_, time)) = cache.iter().find(|(cached, _)| *cached == key) { return *time; }
        let time = level2::observation_time_at(&self.scan, moment, tilt, cut);
        // Keep times for the entire tilt grid across products, independently of GPU sweep capacity.
        if cache.len() == 64 { cache.remove(0); }
        cache.push((key, time));
        time
    }

    pub(crate) fn completed_low_reflectivity_cut(&self) -> Option<i64> {
        level2::reflectivity_cut_end(&self.scan, *self.elevations.first()?, self.live)
    }

    /// Bin (and cache) the sweep for `moment` at tilt index `tilt`.
    pub fn binned(
        &mut self,
        moment: Moment,
        tilt: usize,
        dealias: bool,
    ) -> anyhow::Result<&BinnedSweep> {
        self.binned_at(moment, tilt, dealias, None)
    }

    pub fn binned_at(
        &mut self,
        moment: Moment,
        tilt: usize,
        dealias: bool,
        cut_end_ms: Option<i64>,
    ) -> anyhow::Result<&BinnedSweep> {
        self.binned_display_at(moment, tilt, dealias, cut_end_ms, false)
    }

    pub(crate) fn cache_display(&mut self, key: BinnedKey, sweep: BinnedSweep) {
        self.binned.pop(&key);
        let bytes = |s: &BinnedSweep| s.data.len() + s.data16.as_ref().map_or(0, |d| d.len() * 2);
        let budget = BINNED_CACHE * 720 * 1840;
        let mut retained: usize = self.binned.iter().map(|(_, s)| bytes(s)).sum();
        while !self.binned.is_empty() && retained + bytes(&sweep) > budget {
            if let Some((_, old)) = self.binned.pop_lru() { retained -= bytes(&old); }
        }
        self.binned.put(key, Arc::new(sweep));
    }

    pub fn display_pending(&self) -> bool { !self.pending_display.is_empty() }

    pub fn cancel_display_jobs(&mut self) { self.pending_display.clear(); }

    pub(crate) fn cached_display_sweep(&self, key: BinnedKey) -> Option<&BinnedSweep> {
        self.binned.peek(&key).map(Arc::as_ref)
    }

    pub(crate) fn shared_cached_sweep(&self, key: BinnedKey) -> Option<Arc<BinnedSweep>> {
        self.binned.peek(&key).cloned()
    }

    /// A cache miss starts one background job; the caller keeps its last GPU image until ready.
    pub fn prepare_display(
        &mut self,
        key: BinnedKey,
        spawner: &crate::rt::Spawner,
        ctx: &egui::Context,
    ) -> anyhow::Result<Option<Arc<BinnedSweep>>> {
        let completed: Vec<_> = self.pending_display.iter().filter_map(|(key, pending)| {
            match pending.result.try_recv() {
                Ok(result) => Some((*key, result)),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((*key, Err(anyhow::anyhow!("display preparation stopped")))),
            }
        }).collect();
        let mut error = None;
        for (ready_key, result) in completed {
            self.pending_display.pop(&ready_key);
            match result {
                Ok(sweep) => self.cache_display(ready_key, sweep),
                Err(e) if ready_key == key => error = Some(e),
                Err(_) => {}
            }
        }
        if let Some(error) = error { return Err(error); }
        if let Some(sweep) = self.binned.get(&key) { return Ok(Some(sweep.clone())); }
        if !self.pending_display.contains(&key) {
            let scan = self.scan.clone();
            let object = self.live_status.as_ref().and_then(|status| status.chunk_key.clone())
                .unwrap_or_else(|| self.name.clone());
            let ctx = ctx.clone();
            let (tx, result) = std::sync::mpsc::channel();
            let abort = spawner.spawn_abortable(async move {
                let (moment, tilt, dealias, cut_end_ms, precision) = key;
                let prepared = level2::prepare_display(scan, moment, tilt, dealias, cut_end_ms, precision, object).await;
                let _ = tx.send(prepared);
                ctx.request_repaint();
            });
            self.pending_display.put(key, PendingDisplay { result, abort });
        }
        Ok(None)
    }

    pub fn binned_display_at(&mut self, moment: Moment, tilt: usize, dealias: bool, cut_end_ms: Option<i64>, precision: bool) -> anyhow::Result<&BinnedSweep> {
        let key = (moment, tilt, dealias, cut_end_ms, precision);
        if !self.binned.contains(&key) {
            let sweep = level2::bin_scan_display_at(&self.scan, moment, tilt, dealias, cut_end_ms, precision)?;
            self.cache_display(key, sweep);
        }
        Ok(self.binned.get(&key).expect("inserted display sweep"))
    }

    /// Immutable shared input for custom products: retaining a moment never copies its gate arrays.
    pub fn shared_binned_display_at(&mut self, moment: Moment, tilt: usize, cut_end_ms: Option<i64>, precision: bool) -> anyhow::Result<Arc<BinnedSweep>> {
        self.binned_display_at(moment, tilt, false, cut_end_ms, precision)?;
        Ok(self.binned.get(&(moment, tilt, false, cut_end_ms, precision)).expect("inserted shared display sweep").clone())
    }

    /// All reflectivity tilts as owned sweeps (lowest→highest), for vertical cross-sections.
    pub fn reflectivity_tilts(&mut self) -> Vec<BinnedSweep> {
        self.moment_tilts(Moment::Reflectivity)
    }

    /// All tilts of `moment` as owned sweeps (lowest→highest). Cross-sections of velocity show
    /// how a couplet leans with height; CC slices show how deep a debris ball actually is.
    pub fn moment_tilts(&mut self, moment: Moment) -> Vec<BinnedSweep> {
        let n = self.elevations.len();
        (0..n)
            .filter_map(|t| self.binned(moment, t, false).ok().cloned())
            .collect()
    }
}

/// One map pane.
pub(crate) struct RecoveryCut {
    pub(crate) site: Option<String>,
    pub(crate) volume_ms: i64,
    pub(crate) selection: (i64, Moment, usize),
}

/// Live provider recovery is pane-local and never changes the selected station.
#[derive(Clone, Debug, Default)]
pub struct FeedRecovery {
    pub provider: level2::Level2Provider,
    pub probe: Option<level2::Level2Provider>,
    failures: u8,
    latest_time: Option<DateTime<Utc>>,
    last_probe: Option<Instant>,
    pub notice: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct FeedDecision {
    pub accept: bool,
    pub retry: bool,
    pub switched: bool,
}

impl FeedRecovery {
    pub fn label(provider: level2::Level2Provider) -> &'static str {
        match provider {
            level2::Level2Provider::S3 => "NOAA S3",
            level2::Level2Provider::Iem => "Iowa State",
        }
    }

    pub fn requested(&self) -> level2::Level2Provider {
        self.probe.unwrap_or(self.provider)
    }

    pub fn live_received(&mut self, time: DateTime<Utc>) {
        self.latest_time = Some(self.latest_time.map_or(time, |old| old.max(time)));
        self.failures = 0;
    }

    /// Both input times are newest radial acquisition times, not volume-start identifiers.
    /// Two failed polls or ten-minute-old observations allow one alternate probe per five minutes.
    pub fn observe(
        &mut self,
        requested: level2::Level2Provider,
        success: bool,
        time: Option<DateTime<Utc>>,
        retained: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        clock: Instant,
    ) -> FeedDecision {
        let retained = retained.into_iter().chain(self.latest_time).max();
        let stale = |time: DateTime<Utc>| (now - time).num_seconds() >= 600;
        let advances = time.is_some_and(|candidate| retained.is_none_or(|old|
            candidate > old || (candidate == old && !stale(candidate))));
        if self.probe == Some(requested) {
            self.probe = None;
            if success && advances {
                self.provider = requested;
                self.latest_time = time;
                self.failures = 0;
                self.notice = Some(format!("Recovered through {} · station unchanged", Self::label(requested)));
                return FeedDecision { accept: true, retry: false, switched: true };
            }
            self.notice = Some(format!("{} {} · keeping the last scan",
                Self::label(requested), if success { "has no newer scan" } else { "is unavailable" }));
            return FeedDecision { accept: false, retry: false, switched: false };
        }
        self.failures = if success { 0 } else { self.failures.saturating_add(1) };
        let reference = time.into_iter().chain(retained).max();
        let can_probe = self.last_probe.is_none_or(|last| clock.duration_since(last).as_secs() >= 300);
        let retry = can_probe && (self.failures >= 2 || reference.is_some_and(stale));
        if retry {
            let alternate = match self.provider {
                level2::Level2Provider::S3 => level2::Level2Provider::Iem,
                level2::Level2Provider::Iem => level2::Level2Provider::S3,
            };
            self.probe = Some(alternate);
            self.last_probe = Some(clock);
            self.notice = Some(format!("Checking {} · keeping the last scan", Self::label(alternate)));
        }
        // A delayed provider reply must not rewind live radar, including while a loop is running.
        let accept = !success || time.zip(retained).is_none_or(|(new, old)| new >= old);
        if success && accept { self.latest_time = time.into_iter().chain(retained).max(); }
        FeedDecision { accept, retry, switched: false }
    }
}

pub struct MapView {
    pub camera: crate::render::mercator::Camera,
    pub camera_motion: crate::camera_motion::Motion,
    pub tile_detail: crate::tiles::DetailLevel,
    /// Selected radar site (`None` = Supercell's cleared "None" state).
    pub site: Option<String>,
    pub moment: Moment,
    /// Name of a saved user-defined radar product, or `None` for a native moment.
    pub custom_product: Option<String>,
    pub tilt: usize,
    /// Selected cut within the shown volume; `None` follows its newest matching sweep.
    pub cut_selection: Option<(i64, Moment, usize)>,
    pub(crate) recovery_cut: Option<RecoveryCut>,
    /// Opt-in live mode: keep this pane on the newest available 0.5° revisit.
    pub follow_low_cut: bool,
    /// Per-moment display threshold (physical units), indexed by [`Moment::index`].
    pub thresholds: [Option<f32>; Moment::ALL.len()],
    pub threshold_enabled: [bool; Moment::ALL.len()],
    /// Pane-local display controls; never alter native gate measurements.
    pub appearance: crate::radar_appearance::RadarAppearance,
    pub satellite: crate::satellite_time::Selection,
    pub frame_request: crate::frame_request::Request,
    pub head_request: crate::frame_request::Request,
    pub list_request: crate::frame_request::Request,
    pub last_list_failure: Option<Instant>,
    /// Unresolved products in the currently displayed TDWR archive volume and when to retry.
    pub(crate) tdwr_archive_retry: Option<(u8, Instant)>,
    pub load_phase: Option<level2::LoadPhase>,
    pub buffering: bool,
    pub(crate) largest_loop_scan: usize,
    pub failed_frame: Option<String>,
    pub frame_retry: Option<(String, Instant)>,
    pub(crate) preview_base_product: Option<Moment>,
    pub(crate) level2_upgrade: Option<(String, Instant, std::sync::mpsc::Receiver<Vec<level2::Identifier>>)>,
    pub(crate) level2_candidates: Vec<level2::Identifier>,
    pub frame_history: std::collections::VecDeque<(String, crate::timeline::FrameStatus)>,
    pub skipped_frames: u64,
    pub last_skipped_at: Option<wxdata::clock::Instant>,
    pub volume: Option<Volume>,
    /// Latest mutable scan while the playhead shows history; never enters the archive LRU.
    pub live_head: Option<wxdata::live::Update>,
    pending_presentation: Option<(u64, DateTime<Utc>, bool)>,
    presented_at: Option<DateTime<Utc>>,
    presented_live: bool,
    pending_frame_details: Option<serde_json::Value>,
    presented_frame_details: Option<serde_json::Value>,
    /// Volumes the playhead has moved off, with their binned sweeps intact. See
    /// [`RECENT_VOLUMES`]; use [`MapView::show_volume`] rather than touching this.
    recent: LruCache<String, Volume>,
    next_display: Option<(String, BinnedKey)>,
    next_display_preloaded: bool,
    /// The site the current volume/fetch belongs to; drives site-change detection.
    pub loaded_site: Option<String>,
    /// Source of the previous scan kept visible while the selected station loads.
    pub retained_station: Option<String>,
    pub recenter_on_ready: bool,
    /// Set when the camera was aimed deliberately (Event Library, a bookmark, `HOOKECHO_GOTO`)
    /// rather than by panning. Switching site normally recenters on the radar, which would throw
    /// away the framing the deep link just asked for; this survives exactly one such recenter.
    pub camera_placed: bool,
    /// Archive/live playback state; `timeline.following` is the live auto-update flag.
    pub timeline: crate::timeline::Timeline,
    pub smooth: bool,
    /// Storm-relative velocity (velocity moment only); session state, not persisted.
    pub srv: bool,
    /// None inherits the app setting; comparison panes explicitly select raw/corrected velocity.
    pub dealias_override: Option<bool>,
    /// Storm motion the SRV subtracts: direction toward (deg from north) and speed (knots).
    pub storm_dir_deg: f32,
    pub storm_speed_kt: f32,
    pub(crate) motion_origin: Option<MotionOrigin>,
    /// Basemap source under the radar (`None` = off).
    pub basemap: crate::tiles::BasemapStyle,
    pub abi_scene: Option<wxdata::abi::Scene>,
    pub show_radar: bool,
    pub show_legend: bool,
    pub loading: bool,
    pub last_poll: Option<Instant>,
    pub(crate) last_radar_receipt: Option<Instant>,
    /// Selected TDWR product-key set for the newest live head, independent of frame name.
    pub tdwr_revision: Option<String>,
    pub error: Option<String>,
    pub fetch_failures: u8,
    pub feed_recovery: FeedRecovery,
    pub failover_from: Option<String>,
    /// National field layers drawn in this pane. Per-pane rather than app-wide: two panes is how
    /// you compare two fields, and the model-difference layer would rather be a pair of panes
    /// than a subtraction. The grids themselves stay in one shared cache — only the choice of
    /// what to draw lives here.
    pub fields_on: std::collections::HashSet<crate::render::FieldLayer>,
    /// Every moment seen in any volume from `loaded_site`, cleared when the site changes.
    ///
    /// A single live volume is only as complete as the tilts that have arrived: early in a scan
    /// the merged volume is reflectivity-only, so reading availability off it alone made the
    /// dual-pol rows blink out of the sidebar once a volume. What a radar sends doesn't change
    /// mid-session, so remember it.
    pub moments_seen: [bool; Moment::ALL.len()],
}

impl MapView {
    /// Public radar state for reproducible reports. Omit camera, user product names, paths,
    /// error messages and provider selectors: those can contain private locations or keys.
    pub(crate) fn diagnostic_state(&self) -> serde_json::Value {
        let public_site = |site: &Option<String>| {
            site.as_deref().filter(|id| wxdata::sites::site_by_id(id).is_some())
                .map(str::to_owned)
        };
        serde_json::json!({
            "selected_station": public_site(&self.site),
            "loaded_station": public_site(&self.loaded_site),
            "displayed_station": public_site(&self.displayed_station().map(str::to_owned)),
            "station_transition": self.retained_station.is_some(),
            "moment": self.moment,
            "custom_product_selected": self.custom_product.is_some(),
            "tilt_index": self.tilt,
            "appearance": {
                "blend_width": self.appearance.blend_width,
                "precision": self.appearance.precision,
                "multipass": self.appearance.multipass,
                "fade_old_sectors": self.appearance.fade_old_sectors,
                "upper_bounds": self.appearance.upper_bounds,
                "pane_palette_count": self.appearance.palettes.len(),
                "smooth": self.smooth,
                "globe": self.camera.globe,
                "pitch_deg": self.camera.pitch_deg,
                "bearing_deg": self.camera.bearing_deg,
            },
            "thresholds": self.thresholds,
            "threshold_enabled": self.threshold_enabled,
            "volume_time": self.volume.as_ref().map(|volume| volume.time),
            "paint_recorded_frame": self.painted_frame_details(),
            "archive_date": self.timeline.date,
            "playhead": self.timeline.playhead,
            "frame_count": self.timeline.frames.len(),
            "playing": self.timeline.playing,
            "following_live": self.timeline.following,
            "speed": self.timeline.speed,
            "loop_enabled": self.timeline.loop_enabled,
            "cut_playback": self.timeline.cut_playback,
            "cut_index": self.timeline.cut_index,
            "listing": self.timeline.listing,
            "loading": self.loading,
            "buffering": self.buffering,
            "skipped_frames": self.skipped_frames,
            "load_failed": self.error.is_some(),
        })
    }
    /// Resident display gate buffers, including this pane's recent-volume cache.
    pub fn retained_scans(&self) -> impl Iterator<Item = &Arc<Scan>> {
        self.volume.iter().chain(self.recent.iter().map(|(_, volume)| volume)).map(|volume| &volume.scan)
            .chain(self.live_head.iter().map(|head| &head.scan))
    }

    pub fn binned_cache_bytes(&self) -> usize {
        self.volume.as_ref().map_or(0, Volume::binned_bytes)
            + self.recent.iter().map(|(_, volume)| volume.binned_bytes()).sum::<usize>()
    }

    /// Bound binned retention across the displayed and recent volumes, preserving the newest
    /// display bin. GPU upload shadows are accounted separately by the renderer.
    pub fn trim_binned_memory(&mut self, cap: usize) {
        let mut bytes = self.binned_cache_bytes();
        if bytes <= cap { return; }
        for (_, volume) in self.recent.iter_mut().rev() {
            while bytes > cap {
                let Some((_, sweep)) = volume.binned.pop_lru() else { break; };
                bytes = bytes.saturating_sub(sweep.data.len() + sweep.data16.as_ref().map_or(0, |data| data.len() * 2));
            }
        }
        if let Some(volume) = &mut self.volume {
            while bytes > cap && volume.binned.len() > 1 {
                if let Some((_, sweep)) = volume.binned.pop_lru() {
                    bytes = bytes.saturating_sub(sweep.data.len() + sweep.data16.as_ref().map_or(0, |data| data.len() * 2));
                }
            }
        }
    }

    /// Station belonging to the scan on screen, distinct from a pending selection.
    pub fn displayed_station(&self) -> Option<&str> {
        self.volume.as_ref()?;
        self.retained_station.as_deref().or(self.loaded_site.as_deref()).or(self.site.as_deref())
    }

    pub fn displayed_time(&self) -> Option<DateTime<Utc>> {
        let volume = self.volume.as_ref()?;
        if self.custom_product.is_none() {
            if let Some(time) = volume.observation_time(self.moment, self.tilt, self.selected_cut_ms()) {
                return DateTime::from_timestamp_millis(time.newest_radial_ms);
            }
        }
        Some(volume.time)
    }

    pub fn time_basis(&self) -> &'static str {
        if self.custom_product.is_some() { return "Volume reference time; derived product"; }
        let Some(time) = self.volume.as_ref().and_then(|volume| volume.observation_time(self.moment, self.tilt, self.selected_cut_ms())) else {
            return "Volume reference time; selected sweep acquisition unavailable";
        };
        if self.displayed_station().is_some_and(wxdata::tdwr::is_tdwr) {
            return "Product generation time; beam acquisition unavailable";
        }
        if time.newest_radial_ms > time.oldest_radial_ms || self.displayed_station().is_some_and(wxdata::sites::is_nexrad) {
            return "Selected sweep's newest radial; sectors can have different ages";
        }
        "Source scan time; individual radial acquisition unavailable"
    }

    fn frame_details(&self, token: u64) -> serde_json::Value {
        let volume = self.volume.as_ref();
        let site = self.displayed_station().filter(|site| wxdata::sites::site_by_id(site).is_some());
        let observation = volume.filter(|_| self.custom_product.is_none())
            .and_then(|volume| volume.observation_time(self.moment, self.tilt, self.selected_cut_ms()));
        let status = volume.and_then(|volume| volume.live_status.as_ref());
        serde_json::json!({
            "token": token, "site": site, "source": self.decoded_radar_source_label(),
            // Imported paths and custom product names are deliberately excluded.
            "object": volume.filter(|volume| site.is_some_and(|site| volume.name.starts_with(site))
                && !volume.name.contains(['/', '\\', '?'])).map(|volume| &volume.name),
            "moment": self.moment, "derived_product": self.custom_product.is_some(),
            "tilt_index": self.tilt, "elevation_deg": volume.and_then(|volume| volume.elevations.get(self.tilt)),
            "elevation_number": observation.map(|time| time.elevation_number),
            "oldest_radial_ms": observation.map(|time| time.oldest_radial_ms),
            "newest_radial_ms": observation.map(|time| time.newest_radial_ms),
            "selected_cut_end_ms": self.selected_cut_ms(), "display_time": self.displayed_time(),
            "time_basis": self.time_basis(), "volume_reference_time": volume.map(|volume| volume.time),
            "chunk_key": status.map(|status| &status.chunk_key),
            "chunk_last_modified_ms": status.and_then(|status| status.chunk_last_modified_ms),
            "stream_active": status.is_some_and(|status| status.stream_active),
            "threshold": self.active_threshold(), "appearance_revision": self.appearance.fingerprint(self.moment),
        })
    }

    /// The clock of the sweep recorded by the map paint callback. OS/compositor presentation
    /// is not observable through eframe's callback API and is not claimed by this acknowledgement.
    pub fn presented_time(&self) -> Option<DateTime<Utc>> {
        self.presented_at.filter(|_| self.show_radar)
    }

    pub fn presented_as_live(&self) -> bool {
        self.presented_time().is_some() && self.presented_live
    }

    pub fn decoded_live_frame(&self) -> bool {
        self.timeline.following && self.retained_station.is_none() && self.volume.as_ref().is_some_and(|volume| {
            volume.live_status.as_ref().is_some_and(|status| status.stream_active)
                || (volume.time.date_naive() == self.timeline.date
                    && self.timeline.current().is_some_and(|frame| self.displays_frame(frame)))
        })
    }

    pub fn painted_frame_details(&self) -> Option<&serde_json::Value> {
        self.presented_frame_details.as_ref().filter(|_| self.show_radar)
    }

    pub fn stage_presentation(&mut self, token: u64) {
        self.pending_presentation = self.displayed_time().filter(|_| token != 0)
            .map(|time| (token, time, self.decoded_live_frame()));
        self.pending_frame_details = self.pending_presentation.map(|_| self.frame_details(token));
        if let Some(details) = &self.pending_frame_details {
            let object = details["object"].as_str().or_else(|| details["chunk_key"].as_str()).unwrap_or("");
            wxdata::stats::radar_event("upload_requested", object, details.clone());
        }
    }

    pub fn acknowledge_presentation(&mut self, painted: u64) {
        if let Some((token, time, live)) = self.pending_presentation.filter(|(token, _, _)| *token == painted) {
            debug_assert_ne!(token, 0);
            self.presented_at = Some(time);
            self.presented_live = live;
            self.presented_frame_details = self.pending_frame_details.take();
            self.pending_presentation = None;
        }
        // Scrubbing can pause on the same texture. Its previous live status must not survive
        // a subsequent Return to Latest while the new head is still loading.
        if !self.timeline.following { self.presented_live = false; }
    }

    pub fn clear_presentation(&mut self) {
        self.pending_presentation = None;
        self.pending_frame_details = None;
        self.presented_at = None;
        self.presented_live = false;
        self.presented_frame_details = None;
    }

    /// A linked seek can change the target before the old completion arrives.
    /// That completion will be ignored, so release its loading flag here.
    pub(crate) fn cancel_obsolete_frame(&mut self) {
        if self.frame_request.pending_name().is_some_and(|name|
            self.timeline.current().map(level2::Identifier::name) != Some(name))
        {
            self.frame_request.cancel();
            self.load_phase = None;
            self.loading = self.head_request.pending_name().is_some();
        }
    }

    pub fn product_unavailable(&self) -> bool {
        self.custom_product.is_none()
            && self.volume.as_ref().is_some_and(|volume| !volume.moments[self.moment.index()])
    }

    pub(crate) fn tdwr_archive_notice(&self) -> Option<&'static str> {
        if self.tdwr_archive_retry.is_some()
            && self.timeline.current().is_some_and(|frame| self.displays_frame(frame)) {
            Some("Retrying missing radar products")
        } else if !self.timeline.following && self.timeline.missing_tdwr_hours != 0
            && self.timeline.frames_key.as_ref().is_some_and(|(site, date)| {
                self.site.as_ref() == Some(site) && self.timeline.date == *date
            }) {
            Some("Retrying missing archive hours")
        } else {
            None
        }
    }

    /// Time linked panes should request. A new playhead or archive seek takes priority over a
    /// retained scan; only a cut from the selected, already-loaded volume overrides its head.
    pub fn linked_requested_time(&self) -> Option<DateTime<Utc>> {
        if let Some(target) = self.timeline.seek_target { return Some(target); }
        // Streamed cuts advance before the completed-volume listing catches up.
        if self.timeline.following && !self.timeline.playing && self.retained_station.is_none()
            && self.volume.as_ref().and_then(|volume| volume.live_status.as_ref())
                .is_some_and(|status| status.stream_active) {
            return self.displayed_time();
        }
        if let Some(source) = self.timeline.current() {
            if self.displays_frame(source) {
                if let Some(time) = self.displayed_time() { return Some(time); }
            }
            if let Some(time) = source.date_time() { return Some(time); }
        }
        self.displayed_time()
    }

    /// Compare the scan actually loaded, including a selected cut, with the linked target.
    /// A pending playhead fetch must not make the previously painted scan appear synchronized.
    pub fn alignment_offset_seconds(&self) -> Option<i64> {
        let target = self.timeline.alignment_target?;
        Some((self.displayed_time()? - target).num_seconds())
    }

    pub fn alignment_offset_milliseconds(&self) -> Option<i64> {
        Some((self.displayed_time()? - self.timeline.alignment_target?).num_milliseconds())
    }

    pub fn alignment_acceptable(&self, limit: Option<u32>) -> bool {
        match (self.timeline.alignment_target, limit) {
            (Some(target), Some(limit)) => self.displayed_time().is_some_and(|time| (time - target).abs() <= chrono::Duration::seconds(i64::from(limit))),
            _ => true,
        }
    }

    pub fn new(site: Option<String>, camera: crate::render::mercator::Camera) -> Self {
        let mut thresholds = [None; Moment::ALL.len()];
        let mut threshold_enabled = [false; Moment::ALL.len()];
        thresholds[Moment::Reflectivity.index()] = Some(crate::settings::DEFAULT_GATE_DBZ);
        threshold_enabled[Moment::Reflectivity.index()] = true;
        Self {
            camera,
            camera_motion: crate::camera_motion::Motion::default(),
            tile_detail: crate::tiles::DetailLevel::default(),
            site,
            moment: Moment::Reflectivity,
            custom_product: None,
            tilt: 0,
            cut_selection: None,
            recovery_cut: None,
            follow_low_cut: false,
            thresholds,
            threshold_enabled,
            appearance: Default::default(),
            satellite: Default::default(),
            frame_request: Default::default(),
            head_request: Default::default(),
            list_request: Default::default(),
            last_list_failure: None,
            tdwr_archive_retry: None,
            load_phase: None,
            buffering: false,
            largest_loop_scan: 0,
            failed_frame: None,
            frame_retry: None,
            preview_base_product: None,
            level2_upgrade: None,
            level2_candidates: Vec::new(),
            frame_history: Default::default(),
            skipped_frames: 0,
            last_skipped_at: None,
            volume: None,
            live_head: None,
            pending_presentation: None,
            presented_at: None,
            presented_live: false,
            pending_frame_details: None,
            presented_frame_details: None,
            recent: LruCache::new(NonZeroUsize::new(RECENT_VOLUMES).unwrap()),
            next_display: None,
            next_display_preloaded: false,
            loaded_site: None,
            retained_station: None,
            recenter_on_ready: false,
            camera_placed: false,
            timeline: crate::timeline::Timeline::default(),
            smooth: true,
            srv: false,
            dealias_override: None,
            storm_dir_deg: 240.0,
            storm_speed_kt: 25.0,
            motion_origin: None,
            basemap: crate::tiles::BasemapStyle::default(),
            abi_scene: None,
            show_radar: true,
            show_legend: true,
            loading: false,
            last_poll: None,
            last_radar_receipt: None,
            tdwr_revision: None,
            error: None,
            fetch_failures: 0,
            feed_recovery: FeedRecovery::default(),
            failover_from: None,
            fields_on: Default::default(),
            moments_seen: [false; Moment::ALL.len()],
        }
    }

    pub fn effective_dealias(&self, global: bool) -> bool {
        self.dealias_override.unwrap_or(global)
    }

    /// Processing identity is separate from the product and never describes TDWR as corrected.
    pub fn velocity_processing_label(&self, global: bool) -> Option<&'static str> {
        (self.moment == Moment::Velocity && !self.srv && self.custom_product.is_none()
            && !self.site.as_deref().is_some_and(wxdata::tdwr::is_tdwr))
            .then(|| if self.effective_dealias(global) { "Corrected velocity" } else { "Raw velocity" })
    }

    /// The active threshold for the current moment, if enabled.
    pub fn active_threshold(&self) -> Option<f32> {
        let i = self.moment.index();
        if self.threshold_enabled[i] {
            self.thresholds[i]
        } else {
            None
        }
    }

    /// Storm motion as (east, north) components in m/s, from the toolbox dir/speed (knots).
    /// `None` unless SRV is on and the velocity moment is active (SRV is velocity-only).
    pub fn storm_motion_uv(&self) -> Option<(f32, f32)> {
        if !self.srv || self.moment != Moment::Velocity {
            return None;
        }
        let speed_ms = self.storm_speed_kt / 1.943_844; // knots -> m/s
        let r = self.storm_dir_deg.to_radians();
        Some((speed_ms * r.sin(), speed_ms * r.cos())) // east = sin(bearing), north = cos
    }

    /// Clamp the tilt index to the loaded volume's elevation list.
    /// Show the volume named `name`, reusing the one this pane already binned if it has it.
    ///
    /// The playhead moving off a volume is not the same as being done with it — a loop comes back
    /// round. The displaced volume goes into [`Self::recent`] with its binned sweeps, and coming
    /// back to it is a hash lookup rather than a full az x gate rebin of every sweep on display.
    ///
    /// `scan` is only used when this pane has never binned that volume; it is an `Arc` from the
    /// app's decoded-volume cache either way, so the two paths hold the same allocation.
    pub fn note_frame_status(&mut self, name: String, state: crate::timeline::FrameStatus) {
        self.frame_history.retain(|(previous, _)| previous != &name);
        if self.frame_history.len() == 64 { self.frame_history.pop_front(); }
        self.frame_history.push_back((name, state));
    }

    /// Advance the cursor and retain why a frame was skipped, even after a cached scan
    /// replaced the transient failed request.
    pub fn advance_playback(&mut self) {
        if !self.timeline.playing { return; }
        let previous = self.timeline.playhead;
        let unavailable = self.timeline.current().map(|frame| frame.name())
            .filter(|name| self.failed_frame.as_deref() == Some(*name)
                || self.frame_history.iter().any(|(frame, status)| frame == *name
                    && *status == crate::timeline::FrameStatus::Unavailable))
            .map(str::to_owned);
        self.timeline.tick_cut();
        if self.timeline.playhead != previous {
            if let Some(name) = unavailable {
                self.note_playback_gap(name);
            }
        }
    }

    pub(crate) fn note_playback_gap(&mut self, name: String) {
        if self.failed_frame.as_deref() == Some(name.as_str()) { self.failed_frame = None; }
        self.note_frame_status(name, crate::timeline::FrameStatus::Skipped);
        self.skipped_frames += 1;
        self.last_skipped_at = Some(Instant::now());
    }

    pub fn has_decoded_frame(&self, name: &str) -> bool {
        (name.ends_with("_LIVE") && (self.live_head_id().as_ref().is_some_and(|id| id.name() == name)
            || self.timeline.current().is_some_and(|id| id.name() == name && self.displays_frame(id))))
            || self.volume.as_ref().is_some_and(|volume| volume.name == name) || self.recent.contains(name)
    }

    pub(crate) fn recent_scan(&self, name: &str) -> Option<Arc<Scan>> {
        self.recent.peek(name).map(|volume| Arc::clone(&volume.scan))
    }

    pub(crate) fn has_recent_scans(&self) -> bool { !self.recent.is_empty() }

    pub(crate) fn comparable_volume(&self, name: &str) -> Option<&Volume> {
        self.volume.as_ref().filter(|volume| volume.name == name)
            .or_else(|| self.recent.peek(name))
    }

    pub(crate) fn comparison_volume(&self, volume: &Volume, key: BinnedKey) -> Volume {
        let mut preview = Volume::new(Arc::clone(&volume.scan), volume.name.clone(), volume.time);
        preview.live_status = volume.live_status.clone();
        if let Some(sweep) = volume.shared_cached_sweep(key) {
            preview.binned.put(key, sweep);
        }
        preview
    }

    pub(crate) fn archive_marker_observation(&self, name: &str, shared_scan: Option<&Scan>) -> Option<DateTime<Utc>> {
        if !self.timeline.cut_playback && self.painted_frame_details().is_some_and(|frame| {
            frame["object"].as_str() == Some(name) && frame["tilt_index"].as_u64() == Some(self.tilt as u64)
                && frame["derived_product"].as_bool() == Some(self.custom_product.is_some())
                && serde_json::from_value::<Moment>(frame["moment"].clone()).ok() == Some(self.moment)
        }) {
            return self.presented_time();
        }
        let volume = self.volume.as_ref().filter(|volume| volume.name == name).or_else(|| self.recent.peek(name));
        if self.custom_product.is_some() { return volume.map(|volume| volume.time); }
        let observation = if let Some(volume) = volume {
            let choice = self.timeline.cut_playback.then(|| volume.cuts.iter().find(|cut|
                level2::cut_has_moment(&volume.scan, **cut, self.moment))).flatten();
            let tilt = choice.and_then(|cut| volume.elevations.iter().position(|angle| (angle - cut.elevation_deg).abs() < 0.15))
                .unwrap_or_else(|| volume.tilt_for_moment(self.moment, self.tilt.min(volume.elevations.len().saturating_sub(1))));
            volume.observation_time(self.moment, tilt, choice.map(|cut| cut.ended_at_ms))
        } else if let Some(scan) = shared_scan {
            let tilt = self.tilt.min(level2::elevation_angles(scan).len().saturating_sub(1));
            level2::observation_time_at(scan, self.moment, tilt, None)
        } else { None };
        observation.and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))
    }

    pub(crate) fn recent_velocity_sweep(
        &self, name: &str, scan: &Arc<Scan>, elevation: f32, dealias: bool, precision: bool,
    ) -> Option<(&BinnedSweep, DateTime<Utc>)> {
        let volume = self.recent.peek(name).filter(|cached| Arc::ptr_eq(&cached.scan, scan))?;
        let tilt = volume.elevations.iter().position(|angle| (angle - elevation).abs() < 0.15)?;
        let sweep = volume.cached_display_sweep((Moment::Velocity, tilt, dealias, None, precision))?;
        let time = volume.observation_time(Moment::Velocity, tilt, None)
            .and_then(|observation| DateTime::from_timestamp_millis(observation.newest_radial_ms))
            .unwrap_or(volume.time);
        Some((sweep, time))
    }

    pub(crate) fn cancel_next_display(&mut self) {
        self.next_display_preloaded = false;
        if let Some((name, key)) = self.next_display.take() {
            if let Some(volume) = self.recent.peek_mut(&name) { volume.pending_display.pop(&key); }
        }
    }

    pub(crate) fn take_loop_preload(&mut self) -> Option<(Arc<BinnedSweep>, DateTime<Utc>)> {
        if self.next_display_preloaded { return None; }
        let (name, key) = self.next_display.as_ref()?;
        let volume = self.recent.peek(name)?;
        let sweep = Arc::clone(volume.binned.peek(key)?);
        let time = volume.observation_time(key.0, key.1, key.3)
            .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms)).unwrap_or(volume.time);
        self.next_display_preloaded = true;
        Some((sweep, time))
    }

    pub(crate) fn recent_can_prepare_display(&self, name: &str, now: Instant) -> bool {
        self.recent.peek(name).is_none_or(|volume| {
            !volume.elevations.is_empty() && volume.moments[self.moment.index()]
                && !volume.next_display_retry.is_some_and(|(key, at)| {
                    key.0 == self.moment && key.4 == self.appearance.precision && now < at
                })
        })
    }

    /// Prepare one selected sweep inside the same pane cache used by regular presentation.
    pub(crate) fn prepare_next_display(
        &mut self, id: &level2::Identifier, scan: Arc<Scan>, dealias: bool, pin_low_cut: bool,
        spawner: &crate::rt::Spawner, ctx: &egui::Context,
    ) -> Option<bool> {
        let name = id.name();
        if self.recent.peek(name).is_none_or(|volume| !Arc::ptr_eq(&volume.scan, &scan)) {
            let time = id.date_time()?;
            self.recent.put(name.to_owned(), Volume::new(scan, name.to_owned(), time));
        }
        let volume = self.recent.peek(name).expect("next volume was cached");
        let Some(last) = volume.elevations.len().checked_sub(1) else {
            self.cancel_next_display();
            return None;
        };
        if !volume.moments[self.moment.index()] {
            self.cancel_next_display();
            return None;
        }
        let tilt = pin_low_cut.then(|| volume.low_cut()).flatten().unwrap_or(self.tilt.min(last));
        let tilt = volume.tilt_for_moment(self.moment, tilt);
        let key = (self.moment, tilt, dealias, None, self.appearance.precision);
        if volume.cached_display_sweep(key).is_some() { return Some(true); }
        if self.next_display.as_ref().is_none_or(|(old, previous)| old != name || *previous != key) {
            self.cancel_next_display();
            self.next_display = Some((name.to_owned(), key));
        }
        let volume = self.recent.get_mut(name).expect("next volume was cached");
        let now = Instant::now();
        if volume.next_display_retry.is_some_and(|(failed, at)| failed == key && now < at) {
            return None;
        }
        match volume.prepare_display(key, spawner, ctx) {
            Ok(prepared) => Some(prepared.is_some()),
            Err(error) => {
                log::debug!("display preparation failed for {name}: {error}");
                volume.next_display_retry = Some((key, now + crate::app::FRAME_RETRY_BACKOFF));
                None
            }
        }
    }

    /// A live timeline slot refers to the currently buffered revision, not an archive filename.
    pub fn displays_frame(&self, frame: &level2::Identifier) -> bool {
        self.volume.as_ref().is_some_and(|volume| volume.name == frame.name()
            || (self.live_head_id().as_ref() == Some(frame)
                && self.live_head.as_ref().is_some_and(|head| Arc::ptr_eq(&volume.scan, &head.scan)))
            || (self.timeline.playing && self.timeline.frames.len() > 1
                && frame.name().ends_with("_LIVE") && frame.site() == self.displayed_station()
                && frame.date_time().is_some_and(|time| volume.live_status.as_ref()
                    .and_then(|status| status.volume_start_ms.map(|ms| ms.div_euclid(1000))) == Some(time.timestamp()))))
    }

    pub fn live_head_id(&self) -> Option<level2::Identifier> {
        let start = chrono::DateTime::from_timestamp_millis(self.live_head.as_ref()?.status.volume_start_ms?)?;
        Some(level2::Identifier::new(format!("{}{}_LIVE", self.site.as_deref()?, start.format("%Y%m%d_%H%M%S"))))
    }

    /// Accept ingestion independently of playback; the latest snapshot alone bounds retention.
    pub fn receive_live(&mut self, mut update: wxdata::live::Update) -> bool {
        let Some(start) = update.status.volume_start_ms.and_then(chrono::DateTime::from_timestamp_millis) else { return false; };
        let Some(site) = self.site.as_deref() else { return false; };
        if self.live_head.as_ref().is_some_and(|head| head.time > update.time
            || head.status.volume_start_ms > update.status.volume_start_ms) {
            return false;
        }
        let id = level2::Identifier::new(format!("{site}{}_LIVE", start.format("%Y%m%d_%H%M%S")));
        if !self.timeline.set_live_head(id) { return false; }
        if let Some(previous) = &self.live_head {
            if self.volume.as_ref().is_none_or(|volume| !Arc::ptr_eq(&volume.scan, &previous.scan)) {
                update.changed.extend_from_slice(&previous.changed);
                update.changed.sort_by(f32::total_cmp);
                update.changed.dedup(); // include every skipped revision when reusing live display bins
            }
        }
        self.live_head = Some(update);
        true
    }

    /// The loop consumes its live slot normally; Return to Latest consumes it immediately.
    pub fn show_live_head_if_selected(&mut self) -> bool {
        if !self.timeline.following || (self.timeline.playing
            && self.timeline.current().map(level2::Identifier::name) != self.live_head_id().as_ref().map(level2::Identifier::name)) {
            return false;
        }
        let Some(head) = &self.live_head else { return false; };
        if self.volume.as_ref().is_some_and(|volume| Arc::ptr_eq(&volume.scan, &head.scan)) { return false; }
        if self.timeline.playing && !self.timeline.starting_live_loop && self.timeline.frames.len() > 1
            && !self.product_unavailable()
            && self.timeline.current().is_some_and(|frame| self.displays_frame(frame))
        {
            return false; // The painted volume stays fixed through its hold, including new chunks.
        }
        let (scan, name, time, changed, status) = (head.scan.clone(), head.name.clone(), head.time, head.changed.clone(), head.status.clone());
        let continuing = self.volume.as_ref().is_some_and(|volume| volume.live
            && volume.live_status.as_ref().is_some_and(|old| old.volume_start_ms == status.volume_start_ms));
        if continuing {
            self.volume.as_mut().unwrap().apply_live(scan, name, time, &changed, status);
        } else {
            self.show_volume(scan, name, time);
            let volume = self.volume.as_mut().unwrap();
            volume.live = true;
            volume.live_status = Some(status);
        }
        self.frame_request.cancel();
        self.load_phase = None;
        self.loading = false;
        self.error = None;
        self.fetch_failures = 0;
        self.pin_low_cut();
        self.clamp_tilt();
        self.refresh_moments();
        true
    }

    pub fn station_ready(&mut self) {
        self.retained_station = None;
        if std::mem::take(&mut self.recenter_on_ready) {
            if let Some(site) = self.site.as_deref() {
                crate::ui::site_dialog::center_on_site(&mut self.camera, site);
            }
        }
    }

    /// Retain at most one previous scan, with its original station identity. Never use that
    /// volume as a live-merge base for the new station or put it in the new station's recent LRU.
    pub fn begin_station_switch(&mut self) {
        if self.timeline.shared_source.as_ref().is_some_and(|source| source.site() != self.site.as_deref()) {
            self.timeline.shared_source = None;
        }
        #[cfg(target_arch = "wasm32")]
        { self.timeline.offline_replay = None; }
        self.live_head = None;
        self.timeline.clear_live_head();
        self.timeline.buffered_live_end = None;
        self.largest_loop_scan = 0;
        if self.site.is_none() {
            self.volume = None;
            self.retained_station = None;
        } else if self.volume.is_some() && self.retained_station.is_none() {
            self.retained_station = self.loaded_site.clone();
        }
        self.loaded_site = self.site.clone();
        self.last_radar_receipt = None;
        self.feed_recovery = FeedRecovery::default();
        self.tdwr_revision = None;
        self.tdwr_archive_retry = None;
        self.head_request.cancel();
        self.list_request.cancel();
        self.timeline.listing = false;
        self.last_list_failure = None;
        self.recenter_on_ready = false;
        self.timeline.frames_key = None;
        self.frame_history.clear();
        self.forget_recent();
        self.cut_selection = None;
        self.frame_request.cancel();
        self.load_phase = None;
        self.failed_frame = None;
        self.frame_retry = None;
        self.buffering = false;
    }

    /// Install a saved frame list after invalidating requests for the previous timeline.
    pub fn restore_replay_frames(&mut self, site: String, date: chrono::NaiveDate, frames: Vec<level2::Identifier>) {
        self.site = Some(site.clone());
        self.begin_station_switch();
        // A live Level III preview would make the next source sync clear the
        // restored frames and fetch a whole archive day, even while offline.
        self.preview_base_product = None;
        self.moments_seen = [false; Moment::ALL.len()];
        self.loading = false;
        self.error = None;
        self.recovery_cut = None;
        let previous = std::mem::take(&mut self.timeline);
        self.timeline.date = date;
        self.timeline.frames = frames;
        self.timeline.frames_key = Some((site, date));
        self.timeline.following = false;
        self.timeline.playing = previous.playing;
        self.timeline.speed = previous.speed;
        self.timeline.loop_enabled = previous.loop_enabled;
        self.timeline.cut_playback = previous.cut_playback;
    }

    /// Report the provider of the displayed scan, even while an alternate feed is being checked.
    pub fn radar_source_label(&self) -> &str {
        self.painted_frame_details().and_then(|frame| frame["source"].as_str())
            .unwrap_or_else(|| self.decoded_radar_source_label())
    }

    pub(crate) fn painted_nexrad_level(&self) -> Option<crate::settings::RadarDataLevel> {
        use crate::settings::RadarDataLevel;
        let frame = self.painted_frame_details()?;
        let site = frame["site"].as_str()?;
        if !wxdata::sites::is_nexrad(site) { return None; }
        // A streamed Level II scan has a chunk key, not a site-prefixed archive object.
        if frame["chunk_key"].is_string() || frame["stream_active"].as_bool() == Some(true) {
            return Some(RadarDataLevel::LevelII);
        }
        let name = frame["object"].as_str()?;
        Some(if wxdata::level3::is_base_frame(name) { RadarDataLevel::LevelIII } else { RadarDataLevel::LevelII })
    }

    fn decoded_radar_source_label(&self) -> &'static str {
        let site = self.displayed_station();
        if !site.is_some_and(wxdata::sites::is_nexrad) { return "Radar feed"; }
        match self.volume.as_ref() {
            Some(volume) if wxdata::level3::is_base_frame(&volume.name) => "NEXRAD Level III",
            Some(volume) if volume.name.ends_with("_IEM.bz2") => "Iowa State",
            Some(volume) if volume.live_status.as_ref().is_some_and(|status| status.stream_active) => "NOAA live",
            _ => "NOAA S3",
        }
    }

    /// Invalidate old feed replies and listings without removing the last valid image.
    pub fn recovered_provider(&mut self) {
        self.live_head = None;
        self.timeline.clear_live_head();
        self.list_request.cancel();
        self.frame_request.cancel();
        self.timeline.listing = false;
        self.timeline.frames_key = None;
        self.last_list_failure = None;
        self.load_phase = None;
        self.failed_frame = None;
        self.frame_retry = None;
        self.buffering = false;
        self.error = None;
        self.fetch_failures = 0;
        if let Some(volume) = &mut self.volume { volume.end_live(); }
    }

    /// A source change invalidates asynchronous replies, but preserves the camera and requested time.
    pub fn reset_radar_provider(&mut self) {
        if !self.timeline.following && self.timeline.seek_target.is_none() {
            self.timeline.seek_target = self.timeline.current().and_then(|id| id.date_time());
        }
        self.begin_station_switch();
        self.volume = None;
        self.retained_station = None;
        self.timeline.frames.clear();
        self.timeline.playhead = 0;
        self.loading = false;
        self.last_poll = None;
        self.error = None;
        self.fetch_failures = 0;
    }

    pub fn show_volume(&mut self, scan: Arc<Scan>, name: String, time: DateTime<Utc>) {
        self.tdwr_archive_retry = None;
        self.frame_history.retain(|(previous, _)| previous != &name);
        let was_retained = self.retained_station.is_some();
        self.station_ready();
        self.frame_request.cancel();
        self.load_phase = None;
        self.failed_frame = None;
        if self.frame_retry.as_ref().is_some_and(|(frame, _)| frame == &name) { self.frame_retry = None; }
        let restored_cut = self.recovery_cut.take();
        self.cut_selection = None;
        if self.next_display.as_ref().is_some_and(|(frame, _)| frame == &name) { self.next_display = None; }
        let vol = match self.recent.pop(&name) {
            Some(cached) if Arc::ptr_eq(&cached.scan, &scan) => cached,
            _ => Volume::new(scan, name, time),
        };
        if let Some(old) = self.volume.replace(vol) {
            // Not a volume still being written, and not a stale copy of the one just shown.
            if !was_retained && !old.live && !wxdata::dwd::is_partial_frame(&old.name)
                && old.name != self.volume.as_ref().expect("just set").name {
                self.recent.put(old.name.clone(), old);
            }
        }
        if let Some(cut) = restored_cut { self.restore_cut(cut, time); }
        self.pin_low_cut();
    }

    pub(crate) fn restore_cut(&mut self, cut: RecoveryCut, time: DateTime<Utc>) {
        self.cut_selection = (cut.site == self.site && time.timestamp_millis() == cut.volume_ms)
            .then_some(cut.selection).filter(|(ended, moment, tilt)| {
            *moment == self.moment && *tilt == self.tilt && self.volume.as_ref().is_some_and(|volume| {
                volume.cuts.iter().any(|cut| cut.ended_at_ms == *ended
                    && level2::cut_has_moment(&volume.scan, *cut, *moment)
                    && volume.elevations.get(*tilt).is_some_and(|elevation| (*elevation - cut.elevation_deg).abs() < 0.15))
            })
        });
    }

    /// A public feed can revise a frame without changing its archive name. Discard the older
    /// binned allocation so the next loop lap uses the newly decoded scan from the shared cache.
    pub fn forget_recent_frame(&mut self, name: &str) {
        self.recent.pop(name);
        if self.next_display.as_ref().is_some_and(|(frame, _)| frame == name) { self.next_display = None; }
    }

    /// Follow the lowest standard NEXRAD cut while live. Repeated cuts share the same tilt
    /// index; the decoder selects the newest sweep at that angle even before a volume completes.
    pub fn pin_low_cut(&mut self) {
        if !self.follow_low_cut || !self.timeline.following {
            return;
        }
        if let Some(index) = self.volume.as_ref().and_then(Volume::low_cut) {
            self.tilt = index;
        }
    }

    pub fn selected_cut_ms(&self) -> Option<i64> {
        self.cut_selection
            .filter(|(_, moment, tilt)| {
                self.custom_product.is_none() && *moment == self.moment && *tilt == self.tilt
            })
            .map(|(end, _, _)| end)
    }

    /// Resolve the cut cursor against the displayed completed volume. The timeline keeps volume
    /// identifiers for loading; this supplies its ordered subframes only once that volume arrives.
    pub fn sync_cut_playback(&mut self) {
        if !self.timeline.cut_playback {
            return;
        }
        if self.custom_product.is_some() {
            self.timeline.enable_cut_playback(false);
            self.cut_selection = None;
            return;
        }
        let cuts = self.volume.as_ref().and_then(|volume| {
            (volume.live_status.is_none()
                && self.timeline.current().is_some_and(|id| id.name() == volume.name))
            .then(|| {
                volume
                    .cuts
                    .iter()
                    .copied()
                    .filter(|cut| level2::cut_has_moment(&volume.scan, *cut, self.moment))
                    .collect::<Vec<_>>()
            })
        });
        let Some(cuts) = cuts else {
            self.timeline.set_cut_count(0);
            self.cut_selection = None;
            return;
        };
        self.timeline.set_cut_count(cuts.len());
        let Some(cut) = cuts.get(self.timeline.cut_index) else {
            self.cut_selection = None;
            return;
        };
        if let Some(tilt) = self.volume.as_ref().and_then(|volume| {
            volume
                .elevations
                .iter()
                .position(|angle| (*angle - cut.elevation_deg).abs() < 0.15)
        }) {
            self.tilt = tilt;
            self.cut_selection = Some((cut.ended_at_ms, self.moment, tilt));
        } else {
            self.cut_selection = None;
        }
    }

    /// Forget every kept volume. The site changed, so none of them is of anywhere being looked at.
    pub fn forget_recent(&mut self) {
        self.recent.clear();
        self.next_display = None;
    }

    pub fn live_stream_ended(&mut self) {
        self.last_poll = None;
        if let Some(head) = &mut self.live_head { head.status.stream_active = false; }
        if let Some(volume) = &mut self.volume {
            volume.end_live();
        }
    }

    pub fn clamp_tilt(&mut self) {
        if let Some(v) = &self.volume {
            if !v.elevations.is_empty() && self.tilt >= v.elevations.len() {
                self.tilt = v.elevations.len() - 1;
            }
        }
    }

    /// Keep the beam near its previous height when switching between products with different
    /// elevation sets (for example Dublin's separate reflectivity and velocity scans).
    pub fn clamp_tilt_to_moment(&mut self) {
        let Some(volume) = &self.volume else { return };
        self.tilt = volume.tilt_for_moment(self.moment, self.tilt);
    }

    /// What this site's radar sends: the union over every volume seen since the site was
    /// selected, or "everything" before the first one lands.
    pub fn moments(&self) -> [bool; Moment::ALL.len()] {
        if self.moments_seen.iter().any(|m| *m) {
            self.moments_seen
        } else {
            [true; Moment::ALL.len()]
        }
    }

    /// Remember available products without replacing the user's requested measurement.
    pub fn refresh_moments(&mut self) {
        let Some(v) = &self.volume else { return };
        for (seen, got) in self.moments_seen.iter_mut().zip(v.moments) {
            *seen |= got;
        }
        self.clamp_tilt_to_moment();
    }

    /// Number of tilts in this pane's own loaded volume (0 if none).
    pub fn elevation_count(&self) -> usize {
        self.volume.as_ref().map_or(0, |v| v.elevations.len())
    }

    /// Clamp the tilt index to `count` tilts (used when a pane binds another pane's volume).
    pub fn clamp_tilt_to(&mut self, count: &usize) {
        if *count > 0 && self.tilt >= *count {
            self.tilt = *count - 1;
        }
    }
}

#[derive(Clone)]
pub(crate) struct MotionOrigin {
    pub previous: (f32, f32),
    pub cell: Option<Box<wxdata::level3::Cell>>,
    pub source: &'static str,
    pub site: String,
    pub observed: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub direction: f32,
    pub speed: f32,
}

impl MotionOrigin {
    pub fn matches(&self, view: &MapView) -> bool {
        view.site.as_ref() == Some(&self.site) && view.storm_dir_deg == self.direction
            && view.storm_speed_kt == self.speed
    }
}

impl MapView {
    pub(crate) fn clear_storm_motion(&mut self) {
        if let Some(origin) = self.motion_origin.take() {
            if (self.storm_dir_deg, self.storm_speed_kt) == (origin.direction, origin.speed) {
                (self.storm_dir_deg, self.storm_speed_kt) = origin.previous;
            }
        }
    }

    pub(crate) fn expire_storm_motion(&mut self) {
        let Some(origin) = &self.motion_origin else { return };
        if !origin.matches(self) || (self.timeline.following && Utc::now() >= origin.until)
            || self.presented_time().is_some_and(|t| t < origin.observed || t >= origin.until) {
            self.clear_storm_motion();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn manual_cut_survives_loading_its_volume_after_recovery() {
        let scan = std::sync::Arc::new(wxdata::level2::decode_volume(include_bytes!("../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec()).unwrap());
        let mut view = super::MapView::new(Some("KDMX".into()), crate::render::mercator::Camera::at_lonlat(-93.7, 41.7, 6.0));
        let time = chrono::Utc::now();
        view.show_volume(scan.clone(), "fixture".into(), time);
        let cut = view.volume.as_ref().unwrap().cuts.iter().find(|cut| wxdata::level2::cut_has_moment(&scan, **cut, wxdata::level2::Moment::Reflectivity)).copied().unwrap();
        let tilt = view.volume.as_ref().unwrap().elevations.iter().position(|angle| (*angle - cut.elevation_deg).abs() < 0.15).unwrap();
        view.volume = None;
        view.tilt = tilt;
        view.recovery_cut = Some(super::RecoveryCut { site: view.site.clone(), volume_ms: time.timestamp_millis(), selection: (cut.ended_at_ms, wxdata::level2::Moment::Reflectivity, tilt) });
        view.show_volume(scan.clone(), "fixture".into(), time);
        assert_eq!(view.selected_cut_ms(), Some(cut.ended_at_ms));
        view.recovery_cut = Some(super::RecoveryCut { site: view.site.clone(), volume_ms: time.timestamp_millis(), selection: (cut.ended_at_ms + 1, wxdata::level2::Moment::Reflectivity, tilt) });
        view.show_volume(scan, "fixture".into(), time);
        assert_eq!(view.cut_selection, None);
    }

    #[test]
    fn a_growing_live_volume_keeps_its_binned_tilts() {
        use super::tilts_only_grew;
        // The ordinary case: a chunk lands and appends the next sweep. Every index that already
        // has a binned sweep still means the same elevation, so the cache survives.
        assert!(tilts_only_grew(&[0.5, 0.5, 0.9], &[0.5, 0.5, 0.9, 1.3]));
        // Nothing new yet is still "only grew".
        assert!(tilts_only_grew(&[0.5, 0.9], &[0.5, 0.9]));
        // A fresh volume from an empty list.
        assert!(tilts_only_grew(&[], &[0.5]));
        // Recomputed angles wobble slightly; that is not a re-order.
        assert!(tilts_only_grew(&[0.5, 0.9], &[0.52, 0.88, 1.3]));
        // A VCP change re-orders the prefix — index 1 now means a different tilt, so every binned
        // sweep at an index is suspect and the cache has to go.
        assert!(!tilts_only_grew(&[0.5, 0.9, 1.3], &[0.5, 1.3, 0.9]));
        // Tilts disappearing is not growth either.
        assert!(!tilts_only_grew(&[0.5, 0.9, 1.3], &[0.5, 0.9]));
    }

    use super::*;
    use crate::render::mercator::Camera;

    use nexrad_model::data::{
        MomentData, PulseWidth, Radial, RadialStatus, Sweep, VolumeCoveragePattern,
    };

    #[test]
    fn only_completed_low_reflectivity_cuts_confirm_rain_arrival() {
        let vcp = VolumeCoveragePattern::new(
            212, 0, 0.5, PulseWidth::Short, false, 0, false, 0, false, false, 0, false, false, vec![],
        );
        let sweep = |number, angle, time, status| {
            let dbz = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106u8]);
            Sweep::new(number, vec![Radial::new(
                time, 1, 0.0, 0.5, status, number, angle, Some(dbz),
                None, None, None, None, None, None,
            )])
        };
        let low = sweep(1, 0.5, 1000, RadialStatus::ElevationEnd);
        let high = sweep(2, 1.4, 2000, RadialStatus::ElevationEnd);
        let partial = sweep(3, 0.5, 3000, RadialStatus::ElevationStart);
        let done = sweep(3, 0.5, 4000, RadialStatus::ElevationEnd);
        let volume = |sweeps| {
            let mut volume = Volume::new(Arc::new(Scan::new(vcp.clone(), sweeps)), "scan".into(), Utc::now());
            volume.live = true;
            volume
        };
        assert_eq!(volume(vec![low.clone(), high.clone(), partial]).completed_low_reflectivity_cut(), Some(1000));
        assert_eq!(volume(vec![low, high, done]).completed_low_reflectivity_cut(), Some(4000));
    }

    fn live_status() -> wxdata::live::ScanStatus {
        wxdata::live::ScanStatus {
            provider: "test",
            volume_start_ms: Some(0),
            chunk_key: None,
            chunk_last_modified_ms: None,
            vcp: 212,
            cuts_received: 1,
            cuts_expected: 14,
            radials_received: 360,
            current_elevation_deg: Some(0.5),
            latency: std::time::Duration::ZERO,
            oldest_radial_age: Some(std::time::Duration::ZERO),
            sails_cuts: 0,
            mrle_cuts: 0,
            retries: 0,
            stream_active: true,
        }
    }

    fn streamed_update(start: DateTime<Utc>, seconds: i64) -> wxdata::live::Update {
        let time = start + chrono::Duration::seconds(seconds);
        let mut status = live_status();
        status.volume_start_ms = Some(start.timestamp_millis());
        wxdata::live::Update {
            name: format!("{}-{seconds:03}-I", start.format("%Y%m%d-%H%M%S")),
            time, scan: scan_at_millis(&[0.5], time.timestamp_millis()), changed: vec![0.5], status,
        }
    }

    #[test]
    fn a_linked_seek_releases_superseded_requests_without_cancelling_a_head_poll() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        let id = "KTLX20130520_120000_V06";
        view.timeline.frames.push(level2::Identifier::new(id.into()));
        view.loading = true;
        let generation = view.frame_request.start(id.into());
        view.cancel_obsolete_frame();
        assert!(view.frame_request.matches(id, generation));
        view.timeline.frames.clear();
        view.cancel_obsolete_frame();
        assert!(!view.loading && !view.frame_request.matches(id, generation));
        view.loading = true;
        view.frame_request.start(id.into());
        let head = view.head_request.start("KTLX".into());
        view.cancel_obsolete_frame();
        assert!(view.loading && view.head_request.matches("KTLX", head));
    }

    #[test]
    fn live_hold_allows_a_missing_product_to_recover_on_the_next_chunk() {
        let history = level2::Identifier::new("KTLX20130520_120000_V06".into());
        let start = history.date_time().unwrap() + chrono::Duration::minutes(5);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.frames.push(history);
        view.moment = Moment::Velocity;
        assert!(view.receive_live(streamed_update(start, 10)));
        assert!(view.show_live_head_if_selected());
        assert!(view.product_unavailable());
        view.timeline.playing = true;
        let mut update = streamed_update(start, 20);
        update.scan = Arc::new(level2::decode_volume(
            include_bytes!("../../wxdata/tests/data/kfws-velocity-sweep.bin").to_vec()).unwrap());
        assert!(view.receive_live(update));
        assert!(view.show_live_head_if_selected());
        assert!(!view.product_unavailable());
        assert!(view.receive_live(streamed_update(start, 30)));
        assert!(!view.show_live_head_if_selected(), "a ready product holds through the frame");
    }

    #[test]
    fn live_loop_ingests_without_moving_history_and_uses_head_without_archiving_partial() {
        let old = level2::Identifier::new("KTLX20130520_120000_V06".into());
        let start = old.date_time().unwrap() + chrono::Duration::minutes(5);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.set_frames(vec![old.clone()], ("KTLX".into(), old.date_time().unwrap().date_naive()));
        view.timeline.playing = true;
        view.show_volume(scan_at_millis(&[0.5], (start - chrono::Duration::minutes(5)).timestamp_millis()), old.name().into(), old.date_time().unwrap());
        let history = view.volume.as_ref().unwrap().scan.clone();
        assert!(view.receive_live(streamed_update(start, 10)));
        assert!(!view.show_live_head_if_selected());
        assert_eq!(view.timeline.current().unwrap().name(), old.name());
        assert!(Arc::ptr_eq(&view.volume.as_ref().unwrap().scan, &history));
        assert!(view.receive_live(streamed_update(start, 20)));
        assert_eq!(view.timeline.frames.len(), 2, "chunk revisions share one live slot");
        assert!(!view.receive_live(streamed_update(start, 15)), "late response rejected");
        view.timeline.playhead = 1;
        assert!(view.show_live_head_if_selected());
        assert_eq!(view.volume.as_ref().unwrap().time, start + chrono::Duration::seconds(20));
        assert!(view.volume.as_ref().unwrap().live);
        view.show_volume(history, old.name().into(), old.date_time().unwrap());
        assert!(view.recent.iter().all(|(_, volume)| !volume.live), "partial never retained as completed history");
        view.timeline.go_head();
        assert!(view.show_live_head_if_selected(), "Return Latest consumes already acquired head");
        view.live_stream_ended();
        assert!(!view.live_head.as_ref().unwrap().status.stream_active);
        view.recovered_provider();
        assert!(view.live_head.is_none());
        assert!(view.timeline.frames.iter().all(|id| !id.name().ends_with("_LIVE")));
    }

    #[test]
    fn live_loop_recognizes_the_drawn_head_after_ingestion_rolls_over() {
        let history = level2::Identifier::new("KTLX20130520_120000_V06".into());
        let start = history.date_time().unwrap() + chrono::Duration::minutes(5);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.frames.push(history);
        assert!(view.receive_live(streamed_update(start, 10)));
        assert!(view.show_live_head_if_selected());
        let selected = view.timeline.current().unwrap().clone();
        view.timeline.playing = true;
        view.timeline.sync_live_lap();
        assert!(view.receive_live(streamed_update(start + chrono::Duration::minutes(5), 20)));
        assert!(view.timeline.current() == Some(&selected));
        assert!(view.displays_frame(&selected));
        assert!(!view.show_live_head_if_selected());
    }

    #[test]
    fn historical_scrub_rejects_live_ingestion_and_station_switch_discards_buffer() {
        let start = DateTime::from_timestamp(1_369_051_200, 0).unwrap();
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.following = false;
        assert!(!view.receive_live(streamed_update(start, 10)));
        assert!(view.live_head.is_none());
        view.timeline.following = true;
        assert!(view.receive_live(streamed_update(start, 20)));
        view.site = Some("KDMX".into());
        view.begin_station_switch();
        assert!(view.live_head.is_none());
        assert!(view.timeline.frames.iter().all(|id| !id.name().ends_with("_LIVE")));
    }

    #[test]
    fn returning_to_live_invalidates_all_skipped_revisions_while_history_is_loading() {
        let old = level2::Identifier::new("KTLX20130520_120000_V06".into());
        let start = old.date_time().unwrap() + chrono::Duration::minutes(5);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.frames = vec![old];
        let mut initial = streamed_update(start, 10);
        initial.scan = scan_at_millis(&[0.5, 1.5], initial.time.timestamp_millis());
        assert!(view.receive_live(initial));
        assert!(view.show_live_head_if_selected());
        let before = view.volume.as_mut().unwrap().shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        view.timeline.playing = true;
        view.timeline.playhead = 0;
        view.loading = true; // the previous live volume stays visible while history downloads
        let mut low = streamed_update(start, 20);
        low.scan = scan_at_millis(&[0.5, 1.5], low.time.timestamp_millis());
        assert!(view.receive_live(low));
        assert!(!view.show_live_head_if_selected());
        let mut high = streamed_update(start, 30);
        high.scan = scan_at_millis(&[0.5, 1.5], high.time.timestamp_millis());
        high.changed = vec![1.5];
        assert!(view.receive_live(high));
        view.timeline.go_head();
        assert!(view.show_live_head_if_selected());
        let after = view.volume.as_mut().unwrap().shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        assert!(!Arc::ptr_eq(&before, &after), "skipped low-tilt revision must invalidate old pixels");
        assert!(!view.loading);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn display_preparation_is_deduplicated_and_matches_native_binning() {
        let scan = scan_at(&[0.5]);
        let expected = level2::bin_scan_display_at(&scan, Moment::Reflectivity, 0, false, None, true).unwrap();
        let mut volume = Volume::new(scan, "test".into(), Utc::now());
        let spawner = crate::rt::Spawner::new(tokio::runtime::Handle::current());
        let ctx = egui::Context::default();
        let key = (Moment::Reflectivity, 0, false, None, true);
        assert!(volume.prepare_display(key, &spawner, &ctx).unwrap().is_none());
        assert_eq!(volume.pending_display.len(), 1);
        // Until the runtime can run the task, repeated renders reuse the one request.
        assert!(volume.prepare_display(key, &spawner, &ctx).unwrap().is_none());
        assert_eq!(volume.pending_display.len(), 1);
        let prepared = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if let Some(sweep) = volume.prepare_display(key, &spawner, &ctx).unwrap() { break sweep; }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }).await.unwrap();
        assert_eq!(prepared.data, expected.data);
        assert_eq!(prepared.data16, expected.data16);
        assert_eq!(prepared.radar_lat, expected.radar_lat);
        assert_eq!(volume.pending_display.len(), 0);
        let again = volume.prepare_display(key, &spawner, &ctx).unwrap().unwrap();
        assert!(Arc::ptr_eq(&prepared, &again));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn station_playback_preserves_the_prepared_sweep_when_it_reaches_the_pane() {
        let scan = scan_at(&[0.5]);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        let spawner = crate::rt::Spawner::new(tokio::runtime::Handle::current());
        let ctx = egui::Context::default();
        let key = (Moment::Reflectivity, 0, false, None, view.appearance.precision);
        let name = "KTLX20261130_120000_V06";
        let id = level2::Identifier::new(name.to_owned());
        assert_eq!(view.prepare_next_display(&id, scan.clone(), false, false, &spawner, &ctx), Some(false));
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while view.prepare_next_display(&id, scan.clone(), false, false, &spawner, &ctx) == Some(false) {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }).await.unwrap();
        let ready = view.recent.peek(name).unwrap().binned.peek(&key).unwrap().clone();
        let (staged, _) = view.take_loop_preload().expect("the ready sweep can stage for rewind");
        assert!(Arc::ptr_eq(&staged, &ready));
        assert!(view.take_loop_preload().is_none(), "one GPU preload per target");
        view.show_volume(view.recent_scan(name).unwrap(), name.into(), id.date_time().unwrap());
        assert!(Arc::ptr_eq(&ready, view.volume.as_ref().unwrap().binned.peek(&key).unwrap()));
        assert!(view.next_display.is_none());
    }

    #[test]
    fn a_live_revision_discards_even_completed_old_display_jobs() {
        let scan = scan_at(&[0.5]);
        let mut volume = Volume::new(scan.clone(), "old".into(), Utc::now());
        let key = (Moment::Reflectivity, 0, false, None, false);
        let (tx, result) = std::sync::mpsc::channel();
        let (abort, _registration) = futures_util::future::AbortHandle::new_pair();
        let observed = abort.clone();
        tx.send(Ok(level2::bin_scan_display_at(&scan, Moment::Reflectivity, 0, false, None, false).unwrap())).unwrap();
        volume.pending_display.put(key, PendingDisplay { result, abort });
        volume.apply_live(scan_at(&[0.5]), "new".into(), Utc::now(), &[0.5], live_status());
        assert!(volume.pending_display.is_empty());
        assert!(!volume.binned.contains(&key));
        assert!(observed.is_aborted());
    }

    #[test]
    fn returning_to_a_cached_product_cancels_obsolete_display_work() {
        let scan = scan_at(&[0.5]);
        let mut volume = Volume::new(scan.clone(), "test".into(), Utc::now());
        let a = (Moment::Reflectivity, 0, false, None, false);
        volume.binned_display_at(a.0, a.1, a.2, a.3, a.4).unwrap();
        let (tx, result) = std::sync::mpsc::channel();
        let (abort, _) = futures_util::future::AbortHandle::new_pair();
        let observed = abort.clone();
        volume.pending_display.put((Moment::Velocity, 0, false, None, false), PendingDisplay { result, abort });
        tx.send(Err(anyhow::anyhow!("obsolete product"))).unwrap();
        assert!(volume.display_pending());
        volume.cancel_display_jobs();
        assert!(!volume.display_pending(), "a completed B job must not hold playback on cached A");
        assert!(volume.binned.contains(&a));
        assert!(observed.is_aborted());
    }

    /// A scan with one radial per given elevation, carrying reflectivity only.
    fn scan_at(elevations: &[f32]) -> Arc<Scan> {
        scan_at_millis(elevations, 1_000)
    }

    fn scan_at_millis(elevations: &[f32], first_ms: i64) -> Arc<Scan> {
        let sweeps: Vec<Sweep> = elevations
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106u8]);
                let radial = Radial::new(
                    first_ms + i as i64 * 1_000,
                    0,
                    0.0,
                    0.5,
                    RadialStatus::ScanStart,
                    (i + 1) as u8,
                    *e,
                    Some(data),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
                Sweep::new((i + 1) as u8, vec![radial])
            })
            .collect();
        let vcp = VolumeCoveragePattern::new(
            212,
            0,
            0.5,
            PulseWidth::Short,
            false,
            0,
            false,
            0,
            false,
            false,
            0,
            false,
            false,
            Vec::new(),
        );
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        Arc::new(Scan::with_site(site, vcp, sweeps))
    }

    #[test]
    fn custom_product_inputs_share_gate_storage_and_survive_cache_eviction() {
        let mut volume = Volume::new(scan_at(&[0.5]), "fixture".into(), Utc::now());
        let first = volume.shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        let second = volume.shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        let bytes = first.data.clone();
        volume.binned.clear();
        assert_eq!(first.data, bytes);
        assert_eq!(second.data, bytes);
    }

    #[test]
    fn memory_inventory_counts_shared_scan_payloads_once() {
        let first = scan_at(&[0.5, 1.5]);
        let second = scan_at(&[0.5]);
        let scans = [first.clone(), first.clone(), second.clone()];
        let mut inventory = crate::radar_memory::Inventory::default();
        assert_eq!(inventory.bytes(scans.iter()), 3);
        assert_eq!(inventory.bytes([first].iter()), 2);
    }

    #[test]
    fn low_cut_follow_is_live_only_and_leaves_missing_tilts_alone() {
        let mut view = MapView::new(
            Some("KTLX".into()),
            Camera::at_lonlat(-97.28, 35.33, 7.0),
        );
        view.follow_low_cut = true;
        view.tilt = 1;
        view.show_volume(scan_at(&[0.5, 1.5]), "live".into(), Utc::now());
        assert_eq!(view.tilt, 0);

        view.timeline.following = false;
        view.tilt = 1;
        view.pin_low_cut();
        assert_eq!(view.tilt, 1, "archive browsing keeps its selected tilt");

        view.timeline.following = true;
        view.show_volume(scan_at(&[1.5, 2.5]), "other".into(), Utc::now());
        assert_eq!(view.tilt, 1, "a radar without a 0.5° cut keeps its tilt");
    }

    #[test]
    fn linked_comparison_uses_loaded_scan_instead_of_pending_playhead() {
        let mut view = MapView::new(None, Camera::at_lonlat(0.0, 0.0, 3.0));
        let target = chrono::DateTime::from_timestamp_millis(600_000).unwrap();
        view.timeline.alignment_target = Some(target);
        assert!(!view.alignment_acceptable(Some(120)));
        view.volume = Some(Volume::new(scan_at_millis(&[0.5], (target - chrono::Duration::seconds(180)).timestamp_millis()), "old".into(), target));
        assert_eq!(view.displayed_time(), Some(target - chrono::Duration::seconds(180)));
        assert_eq!(view.alignment_offset_seconds(), Some(-180));
        assert!(!view.alignment_acceptable(Some(120)));
        view.volume = Some(Volume::new(scan_at_millis(&[0.5], (target - chrono::Duration::seconds(120)).timestamp_millis()), "new".into(), target));
        assert!(view.alignment_acceptable(Some(120)));
        view.volume = Some(Volume::new(scan_at_millis(&[0.5], (target - chrono::Duration::milliseconds(120_001)).timestamp_millis()), "outside".into(), target));
        assert_eq!(view.alignment_offset_milliseconds(), Some(-120_001));
        assert!(!view.alignment_acceptable(Some(120)), "a fractional second beyond the limit is outside the window");
        view.timeline.alignment_target = None;
        assert!(view.alignment_acceptable(Some(0)));
    }

    #[test]
    fn linked_request_uses_new_playhead_before_old_scan_finishes_loading() {
        let mut view = MapView::new(None, Camera::at_lonlat(0.0, 0.0, 3.0));
        let old = wxdata::level2::Identifier::new("KTLX20130520_000000_V06".into());
        let next = wxdata::level2::Identifier::new("KTLX20130520_000500_V06".into());
        let old_time = old.date_time().unwrap();
        let next_time = next.date_time().unwrap();
        view.timeline.frames = vec![old, next];
        view.timeline.playhead = 1;
        view.volume = Some(Volume::new(scan_at_millis(&[0.5], old_time.timestamp_millis()), view.timeline.frames[0].name().into(), old_time));
        assert_eq!(view.displayed_time(), Some(old_time));
        assert_eq!(view.linked_requested_time(), Some(next_time));
        let tomorrow = next_time + chrono::Duration::days(1);
        view.timeline.seek_target = Some(tomorrow);
        assert_eq!(view.linked_requested_time(), Some(tomorrow));
        view.timeline.seek_target = None;
        view.volume.as_mut().unwrap().name = view.timeline.frames[1].name().into();
        view.volume.as_mut().unwrap().time = next_time + chrono::Duration::seconds(30);
        assert_eq!(view.linked_requested_time(), view.displayed_time());
    }

    #[test]
    fn linked_live_comparison_follows_streamed_cuts_before_the_archive_listing() {
        let mut view = MapView::new(None, Camera::at_lonlat(0.0, 0.0, 3.0));
        let completed = wxdata::level2::Identifier::new("KTLX20130520_000000_V06".into());
        let listed_time = completed.date_time().unwrap();
        let live_time = listed_time + chrono::Duration::minutes(13);
        view.timeline.frames = vec![completed];
        view.timeline.following = true;
        view.volume = Some(Volume::new(scan_at_millis(&[0.5], live_time.timestamp_millis()), "live-chunks".into(), live_time));
        view.volume.as_mut().unwrap().live_status = Some(live_status());
        assert_eq!(view.linked_requested_time(), Some(live_time));
        view.retained_station = Some("KTLX".into());
        assert_eq!(view.linked_requested_time(), Some(listed_time));
        view.retained_station = None;
        view.timeline.seek_target = Some(listed_time);
        assert_eq!(view.linked_requested_time(), Some(listed_time));
        view.timeline.seek_target = None;
        view.timeline.playing = true;
        assert_eq!(view.linked_requested_time(), Some(listed_time));
        view.timeline.playing = false;
        view.timeline.following = false;
        assert_eq!(view.linked_requested_time(), Some(listed_time));
    }

    #[test]
    fn dublin_clock_follows_the_selected_moments_cut() {
        let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106]);
        let make = |time, number, reflectivity, velocity| Radial::new(
            time, 0, 0.0, 1.0, RadialStatus::ScanStart, number, 0.5,
            reflectivity, velocity, None, None, None, None, None,
        );
        let vcp = scan_at(&[0.5]).coverage_pattern().clone();
        let site = nexrad_model::meta::Site::new(*b"IEDU", 53.43, -6.24, 99, 0);
        let scan = Arc::new(Scan::with_site(site, vcp, vec![
            Sweep::new(1, vec![make(10_000, 1, Some(data.clone()), None)]),
            Sweep::new(2, vec![make(5_000, 2, None, Some(data))]),
        ]));
        let mut view = MapView::new(Some("IEDUB".into()), Camera::at_lonlat(-6.24, 53.43, 7.0));
        view.volume = Some(Volume::new(scan, "IEDUB-ref~vel".into(),
            chrono::DateTime::from_timestamp_millis(10_000).unwrap()));
        assert_eq!(view.displayed_time().unwrap().timestamp_millis(), 10_000);
        view.moment = Moment::Velocity;
        assert_eq!(view.displayed_time().unwrap().timestamp_millis(), 5_000);
    }

    #[test]
    fn dublin_product_switch_uses_only_its_available_tilts() {
        let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![106]);
        let make = |number, angle, reflectivity, velocity| Radial::new(
            number as i64 * 1_000, 0, 0.0, 1.0, RadialStatus::ScanStart, number, angle,
            reflectivity, velocity, None, None, None, None, None,
        );
        let vcp = scan_at(&[0.5]).coverage_pattern().clone();
        let site = nexrad_model::meta::Site::new(*b"IEDU", 53.43, -6.24, 99, 0);
        let scan = Arc::new(Scan::with_site(site, vcp, vec![
            Sweep::new(1, vec![make(1, 0.5, Some(data.clone()), None)]),
            Sweep::new(2, vec![make(2, 1.1, Some(data.clone()), None)]),
            Sweep::new(3, vec![make(3, 0.5, None, Some(data.clone()))]),
            Sweep::new(4, vec![make(4, 2.2, None, Some(data))]),
        ]));
        let mut view = MapView::new(Some("IEDUB".into()), Camera::at_lonlat(-6.24, 53.43, 7.0));
        view.volume = Some(Volume::new(scan, "IEDUB-ref~vel".into(), Utc::now()));
        let volume = view.volume.as_ref().unwrap();
        assert_eq!(volume.elevations, vec![0.5, 1.1, 2.2]);
        assert_eq!(volume.available_tilts(Moment::Reflectivity), vec![0, 1]);
        assert_eq!(volume.available_tilts(Moment::Velocity), vec![0, 2]);
        view.tilt = 2;
        view.moment = Moment::Reflectivity;
        view.clamp_tilt_to_moment();
        assert_eq!(view.tilt, 1);
        view.moment = Moment::Velocity;
        view.clamp_tilt_to_moment();
        assert_eq!(view.tilt, 0);
    }

    #[test]
    fn cut_selection_tracks_product_and_resets_on_volume_change() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.28, 35.33, 7.0));
        view.show_volume(scan_at(&[0.5]), "first".into(), Utc::now());
        view.cut_selection = Some((1_000, Moment::Reflectivity, 0));
        assert_eq!(view.selected_cut_ms(), Some(1_000));
        view.moment = Moment::Velocity;
        assert_eq!(view.selected_cut_ms(), None);
        view.moment = Moment::Reflectivity;
        view.show_volume(scan_at(&[0.5]), "second".into(), Utc::now());
        assert_eq!(view.selected_cut_ms(), None);
    }

    #[test]
    fn cut_playback_uses_decoded_collection_order_and_tilt() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.28, 35.33, 7.0));
        let id = wxdata::level2::Identifier::new("KTLX20260819_000000_V06".into());
        let next = wxdata::level2::Identifier::new("KTLX20260819_000500_V06".into());
        view.timeline.set_frames(vec![id.clone(), next.clone()], ("KTLX".into(), view.timeline.date));
        view.show_volume(scan_at(&[0.5, 1.5]), id.name().into(), Utc::now());
        view.timeline.enable_cut_playback(true);
        view.sync_cut_playback();
        assert_eq!((view.timeline.cut_count, view.selected_cut_ms(), view.tilt), (2, Some(1_000), 0));
        view.timeline.step_cut(1);
        view.sync_cut_playback();
        assert_eq!((view.selected_cut_ms(), view.tilt), (Some(2_000), 1));
        view.timeline.step_cut(1);
        view.sync_cut_playback();
        assert_eq!(view.selected_cut_ms(), None, "old volume is not the new playhead");
        view.show_volume(scan_at(&[0.5, 1.5]), next.name().into(), Utc::now());
        view.sync_cut_playback();
        assert_eq!((view.timeline.cut_count, view.selected_cut_ms()), (2, Some(1_000)));
    }

    /// A lap of a loop must not re-bin what it binned last lap. This is the whole wave: before it,
    /// `Volume::new` on every playhead move meant the binned cache started empty every frame.
    #[test]
    fn coming_back_to_a_volume_reuses_its_binned_sweeps() {
        let now = chrono::Utc::now();
        let mut view = MapView::new(
            Some("KTLX".into()),
            crate::render::mercator::Camera::at_lonlat(-97.28, 35.33, 7.0),
        );
        let scan_a = scan_at(&[0.5, 1.5]);
        let scan_b = scan_at(&[0.5, 1.5]);
        let sample = |volume: &mut Volume| volume.shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        view.show_volume(Arc::clone(&scan_a), "a".into(), now);
        assert!(view.volume.as_ref().unwrap().binned.is_empty());
        let first_a = sample(view.volume.as_mut().unwrap());
        assert_eq!(view.volume.as_ref().unwrap().binned.len(), 1);
        view.show_volume(Arc::clone(&scan_b), "b".into(), now);
        let first_b = sample(view.volume.as_mut().unwrap());
        view.show_volume(Arc::clone(&scan_a), "a".into(), now);
        assert_eq!(view.volume.as_ref().unwrap().name, "a");
        assert!(Arc::ptr_eq(&first_a, &sample(view.volume.as_mut().unwrap())), "second lap must retain the actual binned allocation");
        view.forget_recent();
        view.show_volume(Arc::clone(&scan_b), "b".into(), now);
        assert!(!Arc::ptr_eq(&first_b, &sample(view.volume.as_mut().unwrap())), "site reset must discard the old allocation");

        // A volume still being written must never be kept: half its tilts may not have arrived,
        // and showing it again later in place of the complete archive volume loses them.
        view.forget_recent();
        view.show_volume(scan_at(&[0.5, 1.5]), "live".into(), now);
        view.volume.as_mut().unwrap().apply_live(
            scan_at(&[0.5]),
            "live".into(),
            now,
            &[],
            live_status(),
        );
        view.show_volume(scan_at(&[0.5, 1.5]), "next".into(), now);
        view.show_volume(scan_at(&[0.5, 1.5]), "live".into(), now);
        assert_eq!(
            view.volume.as_ref().unwrap().elevations,
            vec![0.5, 1.5],
            "the half-written live volume was kept and shown again"
        );

        // Retain allocations so pointer reuse cannot hide a re-bin. These assertions are
        // local to this test, unlike process-wide telemetry shared by parallel test threads.
        let names: Vec<String> = (0..10).map(|i| format!("frame-{i}")).collect();
        let mut fresh = Vec::new();
        for _ in 0..3 {
            for name in &names {
                let mut volume = Volume::new(scan_at(&[0.5, 1.5]), name.clone(), now);
                fresh.push(sample(&mut volume));
            }
        }
        let unique: std::collections::HashSet<_> = fresh.iter().map(Arc::as_ptr).collect();
        assert_eq!(unique.len(), 30, "fresh volumes allocate on every lap");
        let mut view = MapView::new(Some("KTLX".into()), crate::render::mercator::Camera::at_lonlat(-97.28, 35.33, 7.0));
        let scans: std::collections::HashMap<_, _> = names.iter().map(|name| (name.clone(), scan_at(&[0.5, 1.5]))).collect();
        let mut retained = std::collections::HashMap::new();
        for _ in 0..3 {
            for name in &names {
                view.show_volume(Arc::clone(&scans[name]), name.clone(), now);
                let sweep = sample(view.volume.as_mut().unwrap());
                if let Some(previous) = retained.get(name) { assert!(Arc::ptr_eq(previous, &sweep)); }
                else { retained.insert(name.clone(), sweep); }
            }
        }
        assert_eq!(retained.len(), 10, "one allocation per volume, then two free laps");
    }

    #[test]
    fn twenty_one_frame_loop_keeps_its_display_bins_for_the_next_lap() {
        let now = chrono::Utc::now();
        let mut view = MapView::new(
            Some("KTLX".into()),
            crate::render::mercator::Camera::at_lonlat(-97.28, 35.33, 7.0),
        );
        let scans: Vec<_> = (0..21).map(|_| scan_at(&[0.5])).collect();
        let mut first_bin = None;
        for (idx, scan) in scans.iter().enumerate() {
            view.show_volume(Arc::clone(scan), format!("frame-{idx}"), now);
            let bin = view.volume.as_mut().unwrap()
                .shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
            if idx == 0 { first_bin = Some(bin); }
        }
        view.show_volume(Arc::clone(&scans[0]), "frame-0".into(), now);
        let reused = view.volume.as_mut().unwrap()
            .shared_binned_display_at(Moment::Reflectivity, 0, None, false).unwrap();
        assert!(Arc::ptr_eq(&first_bin.unwrap(), &reused));
    }

    #[test]
    fn a_revised_frame_replaces_its_recent_scan() {
        let now = Utc::now();
        let mut view = MapView::new(Some("TDFW".into()), Camera::at_lonlat(-96.918, 33.065, 7.0));
        let old = scan_at(&[0.5]);
        let replacement = scan_at(&[0.5, 1.5]);
        view.show_volume(Arc::clone(&old), "same".into(), now);
        view.show_volume(scan_at(&[0.5]), "other".into(), now);
        view.show_volume(Arc::clone(&replacement), "same".into(), now);
        assert!(Arc::ptr_eq(&view.volume.as_ref().unwrap().scan, &replacement));
        assert!(!Arc::ptr_eq(&view.volume.as_ref().unwrap().scan, &old));
    }

    /// A live volume that has only just started has no tilts in it yet. Applying it emptied the
    /// tilt list and made the next bin fail with "tilt 0 out of range".
    #[test]
    fn a_tiltless_live_update_does_not_replace_the_volume_on_screen() {
        let now = chrono::Utc::now();
        let mut vol = Volume::new(scan_at(&[0.5, 1.5]), "a".into(), now);
        assert_eq!(vol.elevations, vec![0.5, 1.5]);
        vol.apply_live(scan_at(&[]), "b".into(), now, &[], live_status());
        assert_eq!(vol.elevations, vec![0.5, 1.5], "kept the tilts it had");
        assert_eq!(vol.name, "a", "and the volume they came from");
        // A real volume still applies.
        vol.apply_live(scan_at(&[0.5]), "c".into(), now, &[], live_status());
        assert_eq!(vol.elevations, vec![0.5]);
        assert_eq!(vol.name, "c");
        vol.end_live();
        assert!(!vol.live_status.as_ref().unwrap().stream_active);
    }

    #[test]
    fn ending_a_live_stream_requests_archive_fallback_immediately() {
        let now = chrono::Utc::now();
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        let mut volume = Volume::new(scan_at(&[0.5]), "live".into(), now);
        volume.live_status = Some(live_status());
        view.volume = Some(volume);
        view.last_poll = Some(Instant::now());
        view.live_stream_ended();
        assert!(view.last_poll.is_none());
        assert!(!view.volume.unwrap().live_status.unwrap().stream_active);
    }

    /// Early in a live volume only reflectivity has arrived; the dual-pol rows must not blink out
    /// of the sidebar and come back once a scan.
    #[test]
    fn moment_availability_is_remembered_across_volumes() {
        let mut v = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        // Nothing loaded yet: assume the radar sends everything rather than hiding rows.
        assert_eq!(v.moments(), [true; Moment::ALL.len()]);
        v.moment = Moment::Velocity;
        v.volume = Some(Volume::new(scan_at(&[0.5]), "a".into(), chrono::Utc::now()));
        v.refresh_moments();
        assert_eq!(v.moment, Moment::Velocity, "even the first partial scan must retain the requested measurement");
        assert!(v.product_unavailable());
        let refl_only = v.moments();
        assert!(refl_only[Moment::Reflectivity.index()]);
        assert!(!refl_only[Moment::Velocity.index()], "REF-only volume");
        // A later volume carrying velocity adds to the union and never subtracts from it.
        v.moments_seen[Moment::Velocity.index()] = true;
        v.moment = Moment::Velocity;
        v.volume = Some(Volume::new(scan_at(&[0.5]), "b".into(), chrono::Utc::now()));
        v.refresh_moments();
        assert!(v.moments()[Moment::Velocity.index()], "still velocity");
        // The union offers the product without relabeling reflectivity as velocity in a partial scan.
        assert!(!v.volume.as_ref().unwrap().moments[Moment::Velocity.index()]);
        assert_eq!(v.moment, Moment::Velocity);
        assert!(v.product_unavailable());
    }

    #[test]
    fn radar_level_tracks_the_painted_scan_during_a_switch() {
        use crate::settings::RadarDataLevel::{LevelII, LevelIII};
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.loaded_site = view.site.clone();
        for (token, name, previous, expected) in [
            (1, "KTLX20261209_190000_N0B", None, LevelIII),
            (2, "KTLX20261209_190300_V06", Some(LevelIII), LevelII),
            (3, "KTLX20261209_190500_N0G", Some(LevelII), LevelIII),
        ] {
            view.show_volume(scan_at(&[0.5]), name.into(), Utc::now());
            view.stage_presentation(token);
            assert_eq!(view.painted_nexrad_level(), previous);
            view.acknowledge_presentation(token);
            assert_eq!(view.painted_nexrad_level(), Some(expected));
        }
        view.show_radar = false;
        assert_eq!(view.painted_nexrad_level(), None, "a hidden sweep cannot label an MRMS map");
    }

    #[test]
    fn radar_level_requires_a_known_nexrad_source() {
        for (site, name) in [
            ("TOKC", "TOKC20260801_172713_TDWR"),
            ("KTLX", "imported-file.bin"),
        ] {
            let mut view = MapView::new(Some(site.into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
            view.show_volume(scan_at(&[0.5]), name.into(), Utc::now());
            view.stage_presentation(1);
            view.acknowledge_presentation(1);
            assert!(view.presented_time().is_some());
            assert_eq!(view.painted_nexrad_level(), None);
        }
    }

    #[test]
    fn displayed_clock_uses_selected_radials_and_preserves_painted_identity() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        let volume_time = DateTime::from_timestamp(999, 0).unwrap();
        view.show_volume(scan_at(&[0.5, 1.5]), "KTLX-fixture".into(), volume_time);
        assert_eq!(view.displayed_time().unwrap().timestamp_millis(), 1_000);
        view.stage_presentation(701);
        view.acknowledge_presentation(701);
        view.tilt = 1;
        assert_eq!(view.displayed_time().unwrap().timestamp_millis(), 2_000);
        assert_eq!(view.presented_time().unwrap().timestamp_millis(), 1_000);
        assert_eq!(view.painted_frame_details().unwrap()["tilt_index"], 0);
        view.stage_presentation(702);
        view.acknowledge_presentation(701);
        assert_eq!(view.painted_frame_details().unwrap()["tilt_index"], 0);
        view.acknowledge_presentation(702);
        assert_eq!(view.painted_frame_details().unwrap()["tilt_index"], 1);
        let mut status = live_status();
        status.chunk_key = Some("KTLX/999/20261118-120000-003-I".into());
        view.volume.as_mut().unwrap().apply_live(scan_at(&[0.5]), "20261118-120000-003-I".into(), volume_time, &[0.5], status);
        view.tilt = 0;
        assert_eq!(view.displayed_time().unwrap().timestamp_millis(), 1_000);
        assert_eq!(view.volume.as_ref().unwrap().observation_times.borrow().len(), 1);
        view.stage_presentation(703);
        assert!(wxdata::stats::radar_events().iter().any(|event| event.stage == "upload_requested"
            && event.details["token"] == 703 && event.object == "KTLX/999/20261118-120000-003-I"));
        view.acknowledge_presentation(703);
        assert!(view.painted_frame_details().unwrap()["object"].is_null());
        assert_eq!(view.painted_nexrad_level(), Some(crate::settings::RadarDataLevel::LevelII));
    }

    #[test]
    fn displayed_clock_waits_for_paint_and_clears_with_the_image() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.custom_product = Some("fixture".into());
        let first = DateTime::from_timestamp(1_000, 0).unwrap();
        let second = DateTime::from_timestamp(1_300, 0).unwrap();
        view.show_volume(scan_at(&[0.5]), "first".into(), first);
        view.stage_presentation(41);
        assert_eq!(view.presented_time(), None, "decoded data is not a painted image");
        view.acknowledge_presentation(41);
        assert_eq!(view.presented_time(), Some(first));
        view.show_volume(scan_at(&[0.5]), "second".into(), second);
        assert_eq!(view.displayed_time(), Some(second), "fetch alignment still sees decoded state");
        assert_eq!(view.presented_time(), Some(first), "background preparation retains the old image clock");
        view.stage_presentation(42);
        view.acknowledge_presentation(41);
        assert_eq!(view.presented_time(), Some(first), "an old paint cannot acknowledge a new scan");
        view.acknowledge_presentation(42);
        assert_eq!(view.presented_time(), Some(second));
        view.clear_presentation();
        view.acknowledge_presentation(42);
        assert_eq!(view.presented_time(), None, "hidden and replaced GPU images have no displayed time");
        view.stage_presentation(42);
        assert_eq!(view.presented_time(), None, "revealing a retained texture still waits for paint");
        view.acknowledge_presentation(42);
        assert_eq!(view.presented_time(), Some(second));
    }

    #[test]
    fn odim_clock_labels_observed_radial_acquisition() {
        let bytes = include_bytes!("../../wxdata/tests/data/dwd-boo-tilt00.h5");
        let (time, scan) = wxdata::odim::decode(bytes.to_vec()).unwrap();
        let mut view = MapView::new(Some("DBOO".into()), Camera::at_lonlat(10.0, 54.0, 8.0));
        view.show_volume(Arc::new(scan), "dwd-fixture".into(), time);
        assert_eq!(view.time_basis(), "Selected sweep's newest radial; sectors can have different ages");
    }

    #[test]
    fn cell_motion_tracks_unambiguous_scans_and_expires_without_overwriting_manual_edits() {
        use wxdata::level3::{Cell, StormScan};
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.timeline.following = false;
        let t = DateTime::UNIX_EPOCH;
        let cell = Cell { id: "A1".into(), time: Some(t), ..Default::default() };
        let origin = MotionOrigin {
            source: "Cell", site: "KTLX".into(), previous: (90., 10.), observed: t,
            until: t + chrono::Duration::minutes(15), direction: 80., speed: 25.,
            cell: Some(Box::new(cell.clone())),
        };
        view.motion_origin = Some(origin.clone());
        view.storm_dir_deg = 80.;
        view.storm_speed_kt = 25.;
        let time = t + chrono::Duration::minutes(5);
        let next = Cell { time: Some(time), mvt_deg: Some(75.), mvt_kt: Some(32.), ..cell };
        let scan = StormScan { time, cells: vec![next] };
        view.presented_at = Some(t);
        view.advance_cell_motion(&scan);
        assert_eq!(view.storm_dir_deg, 80.);
        view.presented_at = Some(time);
        view.advance_cell_motion(&scan);
        assert_eq!((view.storm_dir_deg, view.storm_speed_kt), (75., 32.));
        view.presented_at = Some(time + chrono::Duration::minutes(15));
        view.expire_storm_motion();
        assert_eq!((view.storm_dir_deg, view.storm_speed_kt), (90., 10.));
        view.motion_origin = Some(origin);
        view.storm_dir_deg = 180.;
        view.expire_storm_motion();
        assert_eq!(view.storm_dir_deg, 180.);
        assert!(view.motion_origin.is_none());
    }

    #[test]
    fn storm_motion_uv_is_velocity_only_and_directional() {
        let mut v = MapView::new(None, Camera::at_lonlat(-97.0, 35.0, 8.0));
        v.moment = Moment::Velocity;
        // Off by default.
        assert_eq!(v.storm_motion_uv(), None);
        // Due east (090°) at ~19.4 kt = 10 m/s: east component ~10, north ~0.
        v.srv = true;
        v.storm_dir_deg = 90.0;
        v.storm_speed_kt = 19.438_44;
        let (e, n) = v.storm_motion_uv().unwrap();
        assert!((e - 10.0).abs() < 0.05, "east {e}");
        assert!(n.abs() < 0.05, "north {n}");
        // SRV never applies to non-velocity moments.
        v.moment = Moment::Reflectivity;
        assert_eq!(v.storm_motion_uv(), None);
    }

    #[test]
    fn feed_recovery_requires_repeated_errors_and_limits_alternate_probes() {
        use level2::Level2Provider::{Iem, S3};
        let now = Utc::now();
        let clock = Instant::now();
        let mut feed = FeedRecovery::default();
        let old = Some(now - chrono::Duration::minutes(2));
        assert!(!feed.observe(S3, false, None, old, now, clock).retry);
        assert!(feed.observe(S3, false, None, old, now, clock).retry);
        assert_eq!(feed.requested(), Iem);
        assert!(!feed.observe(Iem, false, None, old, now, clock).accept);
        assert_eq!(feed.provider, S3);
        assert!(!feed.observe(S3, false, None, old, now, clock + std::time::Duration::from_secs(299)).retry);
        assert!(feed.observe(S3, false, None, old, now, clock + std::time::Duration::from_secs(300)).retry);
    }

    #[test]
    fn feed_recovery_checks_stale_success_and_never_rewinds_the_scan() {
        use level2::Level2Provider::{Iem, S3};
        let now = Utc::now();
        let clock = Instant::now();
        let old = now - chrono::Duration::minutes(12);
        let mut feed = FeedRecovery::default();
        assert!(feed.observe(S3, true, Some(old), Some(old), now, clock).retry);
        let older = old - chrono::Duration::minutes(1);
        assert!(!feed.observe(Iem, true, Some(older), Some(old), now, clock).accept);
        assert_eq!(feed.provider, S3);
        let later = clock + std::time::Duration::from_secs(300);
        assert!(feed.observe(S3, true, Some(old), Some(old), now, later).retry);
        assert!(feed.observe(Iem, true, Some(now), Some(old), now, later).switched);
        assert_eq!(feed.provider, Iem);
        // A loop may be displaying an older frame, but the delivered head still prevents rewind.
        assert!(!feed.observe(Iem, true, Some(old), Some(older), now, later).accept);
        assert!(!feed.observe(Iem, false, None, Some(old), now, later).retry);
    }

    #[test]
    fn feed_recovery_can_recover_back_to_s3_and_healthy_polls_reset_failures() {
        use level2::Level2Provider::{Iem, S3};
        let now = Utc::now();
        let clock = Instant::now();
        let mut feed = FeedRecovery { provider: Iem, ..Default::default() };
        assert!(!feed.observe(Iem, false, None, None, now, clock).retry);
        assert!(!feed.observe(Iem, true, Some(now), None, now, clock).retry);
        assert!(!feed.observe(Iem, false, None, Some(now), now, clock).retry);
        assert!(feed.observe(Iem, false, None, Some(now), now, clock).retry);
        assert_eq!(feed.requested(), S3);
        assert!(feed.observe(S3, true, Some(now), Some(now), now, clock).switched);
        assert_eq!(feed.provider, S3);
    }

    #[test]
    fn feed_recovery_preserves_station_image_and_rejects_old_frame_and_list_replies() {
        let camera = Camera::at_lonlat(-97.0, 35.0, 8.0);
        let mut view = MapView::new(Some("KTLX".into()), camera);
        view.loaded_site = view.site.clone();
        let scan = scan_at(&[0.5]);
        view.show_volume(Arc::clone(&scan), "KTLX20261031_120000".into(), Utc::now());
        let list = view.list_request.start("KTLX:2026-10-31".into());
        let frame = view.frame_request.start("old".into());
        view.feed_recovery.provider = level2::Level2Provider::Iem;
        view.recovered_provider();
        assert!(!view.list_request.matches("KTLX:2026-10-31", list));
        assert!(!view.frame_request.matches("old", frame));
        assert!(Arc::ptr_eq(&view.volume.as_ref().unwrap().scan, &scan));
        assert_eq!(view.radar_source_label(), "NOAA S3");
        assert_eq!(view.site.as_deref(), Some("KTLX"));
        assert_eq!(view.camera.center, camera.center);
        assert_eq!(view.camera.zoom, camera.zoom);
        view.begin_station_switch();
        assert_eq!(view.feed_recovery.provider, level2::Level2Provider::S3);
        assert!(view.feed_recovery.probe.is_none());
    }

    #[test]
    fn saved_replay_supersedes_same_and_different_station_requests() {
        for old_site in ["KDMX", "KTLX"] {
            let mut view = MapView::new(Some(old_site.into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
            view.loaded_site = view.site.clone();
            let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
            let identity = format!("{old_site}:{day}");
            let list = view.list_request.start(identity.clone());
            let head = view.head_request.start(old_site.into());
            let frame = view.frame_request.start("old".into());
            view.timeline.listing = true;
            view.loading = true;
            view.timeline.seek_target = Some(Utc::now());
            view.timeline.replay = Some((200, 300));
            view.preview_base_product = Some(Moment::Reflectivity);
            let names = ["KTLX20261103_170000_V06", "KTLX20261103_170500_V06"];
            view.restore_replay_frames("KTLX".into(), day,
                names.iter().map(|name| level2::Identifier::new((*name).into())).collect());
            assert!(view.preview_base_product.is_none());
            assert_eq!(view.loaded_site, view.site); // The next sync must not clear these frames.
            assert_eq!(view.timeline.frames_key, Some(("KTLX".into(), day)));
            assert_eq!(view.timeline.frames.iter().map(|id| id.name()).collect::<Vec<_>>(), names);
            assert!(!view.list_request.matches(&identity, list));
            assert!(!view.head_request.matches(old_site, head));
            assert!(!view.frame_request.matches("old", frame));
            assert!(!view.loading && !view.timeline.listing && !view.timeline.following);
            assert!(view.timeline.seek_target.is_none() && view.timeline.replay.is_none());
            assert_eq!(view.timeline.playhead, 0);
        }
    }

    #[test]
    fn provider_switch_rejects_queued_replies_and_preserves_history_location() {
        let camera = Camera::at_lonlat(-97.0, 35.0, 8.0);
        let mut view = MapView::new(Some("KTLX".into()), camera);
        view.loaded_site = view.site.clone();
        let id = wxdata::level2::Identifier::new("KTLX20261031_120000".into());
        let target = id.date_time().unwrap();
        view.timeline.following = false;
        view.timeline.frames = vec![id];
        view.show_volume(scan_at(&[0.5]), "old".into(), target);
        view.loading = true;
        view.last_poll = Some(Instant::now());
        let head = view.head_request.start("KTLX".into());
        let list = view.list_request.start("KTLX:2026-10-31".into());
        let frame = view.frame_request.start("old".into());
        view.reset_radar_provider();
        assert!(!view.head_request.matches("KTLX", head));
        assert!(!view.list_request.matches("KTLX:2026-10-31", list));
        assert!(!view.frame_request.matches("old", frame));
        assert!(view.volume.is_none());
        assert!(view.timeline.frames.is_empty());
        assert_eq!(view.timeline.seek_target, Some(target));
        assert!(!view.timeline.following);
        assert_eq!(view.camera.center, camera.center);
        assert_eq!(view.camera.zoom, camera.zoom);
        assert_eq!(view.site.as_deref(), Some("KTLX"));
        assert!(!view.loading);
        assert!(view.last_poll.is_none());
    }

    #[test]
    fn station_switch_retains_one_identified_scan_and_replacement_discards_old_site_cache() {
        let old = scan_at(&[0.5]);
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.loaded_site = view.site.clone();
        view.show_volume(Arc::clone(&old), "old".into(), Utc::now());
        view.tdwr_revision = Some("old-key-set".into());
        view.site = Some("KDMX".into());
        view.begin_station_switch();
        assert!(view.tdwr_revision.is_none());
        assert!(Arc::ptr_eq(&view.volume.as_ref().unwrap().scan, &old));
        assert_eq!(view.retained_station.as_deref(), Some("KTLX"));
        assert_eq!(view.displayed_station(), Some("KTLX"));
        view.site = Some("KOUN".into());
        view.begin_station_switch();
        assert_eq!(view.retained_station.as_deref(), Some("KTLX"));
        view.show_volume(scan_at(&[0.5]), "replacement".into(), Utc::now());
        assert!(view.retained_station.is_none());
        assert_eq!(view.displayed_station(), Some("KOUN"));
        assert!(!view.has_decoded_frame("old"), "old station must not enter new station's recent LRU");
        view.site = None;
        view.begin_station_switch();
        assert!(view.volume.is_none());
        assert_eq!(view.displayed_station(), None);
    }

    #[test]
    fn binned_budget_evicts_old_tilts_but_preserves_the_newest_display_bin() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        view.show_volume(scan_at(&[0.5, 1.5]), "fixture".into(), Utc::now());
        let volume = view.volume.as_mut().unwrap();
        volume.binned_display_at(Moment::Reflectivity, 0, false, None, false).unwrap();
        volume.binned_display_at(Moment::Reflectivity, 1, false, None, false).unwrap();
        let bytes = view.binned_cache_bytes();
        view.trim_binned_memory(1);
        let volume = view.volume.as_ref().unwrap();
        assert_eq!(volume.binned.len(), 1);
        assert_eq!(volume.binned.iter().next().unwrap().0.1, 1);
        assert!(view.binned_cache_bytes() < bytes);
    }

    #[test]
    fn unavailable_frame_history_is_bounded_and_success_removes_failure() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.0, 35.0, 8.0));
        for frame in 0..100 { view.note_frame_status(frame.to_string(), crate::timeline::FrameStatus::Unavailable); }
        assert_eq!(view.frame_history.len(), 64);
        view.note_frame_status("99".into(), crate::timeline::FrameStatus::Skipped);
        assert_eq!(view.frame_history.len(), 64);
        view.show_volume(scan_at(&[0.5]), "99".into(), Utc::now());
        assert!(!view.frame_history.iter().any(|(name, _)| name == "99"));
    }

    #[test]
    fn playback_keeps_skipped_status_after_the_transient_request_error_is_cleared() {
        let mut view = MapView::new(None, Camera::at_lonlat(0.0, 0.0, 3.0));
        let missing = wxdata::level2::Identifier::new("KTLX20130520_000000_V06".into());
        let next = wxdata::level2::Identifier::new("KTLX20130520_000500_V06".into());
        let name = missing.name().to_owned();
        view.timeline.frames = vec![missing, next];
        view.timeline.playing = true;
        view.note_frame_status(name.clone(), crate::timeline::FrameStatus::Unavailable);
        assert!(view.failed_frame.is_none());
        view.advance_playback();
        assert_eq!(view.timeline.playhead, 1);
        assert_eq!(view.skipped_frames, 1);
        assert!(view.frame_history.iter().any(|(frame, state)|
            frame == &name && *state == crate::timeline::FrameStatus::Skipped));
    }

    #[test]
    fn new_views_ship_with_the_reflectivity_floor() {
        let v = MapView::new(None, Camera::at_lonlat(-97.0, 35.0, 8.0));
        assert_eq!(v.active_threshold(), Some(16.0));
    }

    #[test]
    fn diagnostic_state_preserves_public_reproduction_without_private_selectors() {
        let mut view = MapView::new(Some("KTLX".into()), Camera::at_lonlat(-97.123456, 35.654321, 8.0));
        view.loaded_site = Some("private-provider-token".into());
        view.custom_product = Some("private-product-name".into());
        view.error = Some("https://private.example/?key=secret".into());
        view.timeline.playing = true;
        let report = view.diagnostic_state();
        assert_eq!(report["selected_station"], "KTLX");
        assert!(report["loaded_station"].is_null());
        assert_eq!(report["playing"], true);
        assert_eq!(report["custom_product_selected"], true);
        let text = report.to_string();
        for private in ["private-provider-token", "private-product-name", "private.example", "secret", "97.123456", "35.654321"] {
            assert!(!text.contains(private), "diagnostic leaked {private}");
        }
    }
}
