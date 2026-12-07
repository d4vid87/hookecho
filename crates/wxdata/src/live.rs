//! Live Level 2 chunk streaming.
//!
//! NEXRAD publishes a volume as a sequence of small "chunks" to an S3 bucket during the scan
//! itself, so a display can update sweep-by-sweep instead of waiting ~5 min for the archived
//! volume. [`stream`] drives `nexrad-data`'s pull-based [`ChunkIterator`], assembles the
//! accumulated chunks into a [`Scan`] as each radial block arrives, merges it into the running
//! volume, and hands the caller a full updated [`Scan`] via `on_update`.
//!
//! All merged state lives on this task; the UI thread only ever receives a finished `Scan`.

use crate::level2::{elevation_angles, Moment, Scan};
use nexrad_data::aws::realtime::{
    assemble_volume, download_chunk, Chunk, ChunkIdentifier, ChunkIterator, ChunkType,
};
use nexrad_model::data::{Radial, Sweep};
use std::sync::Arc;
use std::time::Duration;

/// Public live Level II provider. Additional providers implement the same call surface here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    AwsChunks,
}

pub const PUBLIC_PROVIDER: Provider = Provider::AwsChunks;

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::AwsChunks => "AWS NEXRAD live chunks",
        }
    }

    pub async fn stream<F>(
        self,
        site: String,
        base: Arc<Scan>,
        active: impl Fn() -> bool,
        on_update: F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(Update),
    {
        match self {
            Self::AwsChunks => stream_aws_chunks(site, base, active, on_update).await,
        }
    }
}

impl ScanStatus {
    pub fn summary(&self) -> String {
        let cuts = if self.cuts_expected == 0 {
            format!("{} cuts", self.cuts_received)
        } else {
            format!("{}/{} cuts", self.cuts_received, self.cuts_expected)
        };
        let oldest = self.oldest_radial_age.map_or(String::new(), |age| {
            format!(" · oldest gate {}s", age.as_secs())
        });
        let sails = if self.sails_cuts > 0 {
            format!(" · SAILS {}", self.sails_cuts)
        } else {
            String::new()
        };
        let mrle = if self.mrle_cuts > 0 {
            format!(" · MRLE {}", self.mrle_cuts)
        } else {
            String::new()
        };
        let elevation = self
            .current_elevation_deg
            .map_or(String::new(), |angle| format!(" · {angle:.1}°"));
        let transport = if self.stream_active {
            if self.retries == 0 {
                String::new()
            } else {
                format!(" · {} retries", self.retries)
            }
        } else {
            " · archive fallback".to_string()
        };
        format!(
            "VCP {}{elevation} · {cuts} · newest radial {}s old at update{oldest}{sails}{mrle}{transport}",
            self.vcp,
            self.latency.as_secs()
        )
    }
}

/// A merged live volume ready to display.
#[derive(Clone)]
pub struct Update {
    /// A synthetic name identifying this update (volume prefix + sequence).
    pub name: String,
    /// Newest decoded radial acquisition time across this merged scan, not upload time.
    /// The selected moment/tilt's time is available through `level2::observation_time_at`.
    pub time: chrono::DateTime<chrono::Utc>,
    /// Shared with the streaming task's running volume and one bounded pane head; partial
    /// snapshots never enter the completed archive cache.
    pub scan: Arc<Scan>,
    /// Elevation angles (deg) whose sweeps changed vs. the previous update — the app uses
    /// this to evict only the affected tilts from its binned-sweep cache.
    pub changed: Vec<f32>,
    pub status: ScanStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScanStatus {
    pub provider: &'static str,
    /// Timestamp encoded in the current live volume's object prefix, independent of upload time.
    pub volume_start_ms: Option<i64>,
    /// Exact S3 object key, including site, rolling volume directory, prefix and chunk sequence.
    pub chunk_key: Option<String>,
    /// HTTP Last-Modified metadata for this chunk, never substituted for acquisition time.
    pub chunk_last_modified_ms: Option<i64>,
    pub vcp: u16,
    pub cuts_received: usize,
    pub cuts_expected: usize,
    pub radials_received: usize,
    pub current_elevation_deg: Option<f32>,
    /// Age of the newest decoded radial across the scan at emission, not transport latency.
    pub latency: Duration,
    pub oldest_radial_age: Option<Duration>,
    pub sails_cuts: u8,
    pub mrle_cuts: u8,
    pub retries: u32,
    pub stream_active: bool,
}

/// Stream live chunks for `site`, starting from `base` (the last polled volume), calling
/// `on_update` with a full merged [`Scan`] as each radial block arrives.
///
/// `active` is polled before each chunk fetch; returning false ends the stream cleanly, so a
/// backgrounded phone stops pulling chunks over mobile data and stops holding a timer awake (the
/// app passes its foreground gate and restarts the stream on resume), and so a caller with no way
/// to abort a spawned task can still stop one. A closure rather than a `fn` pointer for that
/// second reason: the caller needs to capture the generation counter it cancels with. This crate
/// still knows nothing about windowing or platforms.
///
/// Returns `Ok(())` only if the iterator ends cleanly (it normally runs until aborted);
/// any error returns so the caller can fall back to interval polling.
///
/// Runs on the web too: the waits go through [`crate::task::sleep`] (a `setTimeout` there) and the
/// backfill through `futures_util`, so nothing in here reaches for tokio directly.
async fn stream_aws_chunks<F>(
    site: String,
    base: Arc<Scan>,
    active: impl Fn() -> bool,
    mut on_update: F,
) -> anyhow::Result<()>
where
    F: FnMut(Update),
{
    if !active() {
        return Ok(());
    }
    crate::stats::radar_event("stream_discovery_start", &site, serde_json::json!({}));
    let init = ChunkIterator::start(&site)
        .await
        .map_err(|e| anyhow::anyhow!("chunk iterator start: {e}"))?;
    crate::stats::radar_event("stream_initial_ready", &chunk_key(&init.latest_chunk.identifier),
        serde_json::json!({"bytes": init.latest_chunk.chunk.data().len(), "start_chunk_received": init.start_chunk.is_some()}));
    let mut it = init.iterator;

    // Assemble the current volume: start chunk + backfilled middle chunks + the joined chunk.
    let mut chunks: Vec<Chunk<'static>> = Vec::new();
    if let Some(sc) = init.start_chunk {
        chunks.push(sc.chunk);
    }
    let joined = &init.latest_chunk.identifier;
    let latest_seq = joined.sequence();
    let volume = *joined.volume();
    let prefix = *joined.date_time_prefix();
    // Backfill the middle chunks so the first frame is a full volume. Up to ~53 of them, and
    // serially that was the whole reason a live site took seconds to show anything; six at a time
    // keeps the radio busy without opening a connection per chunk. Gaps are tolerated (a missing
    // chunk just omits its radials), but order matters, so results are re-sorted by sequence.
    // `join_all` rather than a tokio `JoinSet`: these are pure I/O waits, so one task driving six
    // of them is the same wall clock, and it is the only shape the single-threaded web build has.
    let mut backfill: Vec<(usize, Chunk<'static>)> = Vec::new();
    for window in (2..latest_seq).collect::<Vec<_>>().chunks(6) {
        if !active() {
            return Ok(());
        }
        let gets = window.iter().map(|&seq| {
            let site = site.clone();
            async move {
                let id = ChunkIdentifier::new(
                    site.clone(),
                    volume,
                    prefix,
                    seq,
                    ChunkType::Intermediate,
                    None,
                );
                let key = chunk_key(&id);
                crate::stats::radar_event("request_start", &key, serde_json::json!({"stage": "chunk_backfill"}));
                let downloaded = download_chunk(&site, &id).await.ok()?;
                crate::stats::radar_event("download_complete", &key, serde_json::json!({"bytes": downloaded.1.data().len()}));
                Some((seq, downloaded.1))
            }
        });
        backfill.extend(
            futures_util::future::join_all(gets)
                .await
                .into_iter()
                .flatten(),
        );
    }
    backfill.sort_by_key(|(seq, _)| *seq);
    chunks.extend(backfill.into_iter().map(|(_, ch)| ch));
    chunks.push(init.latest_chunk.chunk);
    if !active() {
        return Ok(());
    }

    let mut merged = base;
    let mut volume = init.latest_chunk.identifier.volume().as_number();
    // First emit assembles the whole backfilled volume; after that each arriving block is assembled
    // with the start chunk, which carries the VCP and site metadata assembly needs. Re-decoding
    // every accumulated chunk was O(n^2) over a volume, and the chunk count grows to ~55.
    let mut cuts_received = 0;
    emit(
        &it,
        &chunks,
        &mut merged,
        &mut cuts_received,
        EmitKind::Initial,
        0,
        &mut on_update,
    )
    .await;
    let mut window_start = chunks.len();

    let mut fails = 0u32;
    let mut retries = 0u32;
    const DISCOVERY_INTERVAL: Duration = Duration::from_secs(30);
    let mut reconcile_after = crate::clock::Instant::now() + DISCOVERY_INTERVAL;
    let mut discovery_misses = 0;
    loop {
        let wait = it
            .time_until_next()
            .and_then(|d| d.to_std().ok())
            .unwrap_or(Duration::from_secs(2))
            .clamp(Duration::from_secs(1), Duration::from_secs(15))
            .min(reconcile_after.saturating_duration_since(crate::clock::Instant::now()));
        // Sliced, not one long sleep: a cancelled stream that only notices at the end of a
        // fifteen-second wait keeps pulling chunks for a site the user already left.
        if !crate::task::sleep_while(wait, &active).await {
            // Backgrounded: end the stream rather than idle in it. Idling would keep a timer
            // (and this task) alive across the whole background period; the caller restarts the
            // stream when the app comes back, which is what it already does after any other
            // stream end.
            return Ok(());
        }

        let rediscover = crate::clock::Instant::now() >= reconcile_after;
        let next = if rediscover {
            retries = retries.saturating_add(1);
            let result = it.reconcile().await;
            reconcile_after = crate::clock::Instant::now() + DISCOVERY_INTERVAL;
            result
        } else {
            it.try_next().await
        };
        match next {
            Ok(Some(dc)) => {
                crate::stats::radar_event("chunk_received", &chunk_key(&dc.identifier), serde_json::json!({"bytes": dc.chunk.data().len()}));
                fails = 0;
                reconcile_after = crate::clock::Instant::now() + DISCOVERY_INTERVAL;
                discovery_misses = 0;
                let seq = dc.identifier.sequence();
                let ctype = dc.identifier.chunk_type();
                let vol = dc.identifier.volume().as_number();
                // Start chunk is the normal rollover marker, but a stream that joins mid-volume
                // (or misses the Start) would otherwise keep assembling the previous volume's
                // chunks alongside the new one's.
                if ctype == ChunkType::Start || vol != volume {
                    chunks.clear(); // volume rollover: start a fresh accumulator
                    window_start = 0;
                    cuts_received = 0;
                }
                volume = vol;
                chunks.push(dc.chunk);
                let sweep_done = it.chunk_metadata(seq).is_some_and(|m| m.is_last_in_sweep());
                // The fetch itself can outlast the cancellation: a sweep assembled for a site the
                // caller has already left is a stale frame handed to a live view.
                if active() {
                    let window: Vec<Chunk<'static>> = chunks
                        .first()
                        .filter(|_| window_start > 0)
                        .into_iter()
                        .chain(chunks[window_start..].iter())
                        .cloned()
                        .collect();
                    emit(
                        &it,
                        &window,
                        &mut merged,
                        &mut cuts_received,
                        if sweep_done || ctype == ChunkType::End {
                            EmitKind::Cut
                        } else {
                            EmitKind::Block
                        },
                        retries,
                        &mut on_update,
                    )
                    .await;
                    window_start = chunks.len();
                }
            }
            Ok(None) if rediscover => {
                discovery_misses += 1;
                if discovery_misses == 3 {
                    anyhow::bail!("live chunk listing stopped advancing");
                }
            }
            Ok(None) => { /* not available yet; loop and wait again */ }
            Err(e) => {
                fails += 1;
                retries = retries.saturating_add(1);
                if !tolerate_failure(fails) {
                    return Err(anyhow::anyhow!("chunk stream: {e}"));
                }
                // A blip (S3 hiccup, laptop lid, Wi-Fi handover) used to kill the stream for
                // good: the caller fell back to polling and its restart re-downloaded the whole
                // ~53-chunk backfill. Retrying in place keeps the iterator and the accumulator.
                log::debug!("chunk stream error ({fails}), retrying: {e}");
                if !crate::task::sleep_while(Duration::from_secs(2), &active).await {
                    return Ok(());
                }
            }
        }
    }
}

/// Pack a chunk window into one buffer: a `u32` little-endian length in front of each payload.
///
/// The Web Worker bridge moves one `ArrayBuffer` per job, and a chunk window is several buffers.
/// A length-prefixed concatenation is the whole protocol — both sides are the same build of the
/// same module, so there is no version to negotiate, exactly as with the postcard `Scan` coming
/// back.
pub fn frame<'a>(payloads: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for data in payloads {
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// Unpack [`frame_chunks`], assemble, and re-encode the partial [`Scan`] as postcard.
///
/// The worker's half of the live path, mirroring `level2::decode_and_encode`. Exported to JS by
/// `hookecho::assemble_live_chunks`; public and target-independent so the framing has a test that
/// runs in CI. (`postcard` is a wasm-only dependency, so this half is too.)
#[cfg(target_arch = "wasm32")]
pub fn assemble_and_encode(framed: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut chunks = Vec::new();
    for data in split_framed(framed)? {
        chunks.push(Chunk::new(data.to_vec()).map_err(|e| anyhow::anyhow!("chunk: {e}"))?);
    }
    let scan = assemble_volume(chunks).map_err(|e| anyhow::anyhow!("assemble: {e}"))?;
    postcard::to_allocvec(&scan).map_err(|e| anyhow::anyhow!("encode scan: {e}"))
}

/// The inverse of [`frame`]: the chunk payloads, borrowed out of `framed`.
///
/// A truncated buffer is an error rather than a short read — the two sides of this are one
/// `postMessage`, so a length that runs off the end means the framing is wrong, not that more is
/// coming.
pub fn split_framed(framed: &[u8]) -> anyhow::Result<Vec<&[u8]>> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < framed.len() {
        let len = framed
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| anyhow::anyhow!("framed chunks: truncated length"))?;
        at += 4;
        let data = framed
            .get(at..at + len)
            .ok_or_else(|| anyhow::anyhow!("framed chunks: truncated chunk"))?;
        at += len;
        out.push(data);
    }
    Ok(out)
}

/// Whether a chunk fetch error at `consecutive` failures in a row should be retried rather than
/// ending the stream. Transient network trouble is the common case; a sustained run of failures
/// means the fallback poller should take over.
fn tolerate_failure(consecutive: u32) -> bool {
    consecutive < 5
}

fn chunk_key(id: &ChunkIdentifier) -> String {
    format!("{}/{}/{}", id.site(), id.volume().as_number(), id.name())
}

/// Assemble `chunks`, merge into `merged`, and emit if anything changed. Assembly failure
/// (e.g. a still-incomplete block) is skipped; the next block self-heals.
async fn emit<F: FnMut(Update)>(
    it: &ChunkIterator,
    chunks: &[Chunk<'static>],
    merged: &mut Arc<Scan>,
    cuts_received: &mut usize,
    kind: EmitKind,
    retries: u32,
    on_update: &mut F,
) {
    let object = it.current().map(chunk_key).unwrap_or_else(|| "live".to_owned());
    crate::stats::radar_event("assemble_queued", &object, serde_json::json!({"chunks": chunks.len()}));
    // Assembling incoming blocks is the heaviest CPU on this
    // task; `block_in_place` moves it off the async worker so chunk polling and every other
    // fetch on that thread keep running. (Requires the multi-threaded runtime, which is what the
    // app and the headless harness both build.)
    #[cfg(not(target_arch = "wasm32"))]
    let assembled = crate::task::in_place(|| {
        crate::stats::radar_event("assemble_start", &object, serde_json::json!({}));
        assemble_volume(chunks.iter().cloned())
    })
        .map_err(|e| anyhow::anyhow!("{e}"));
    // In the browser there is no other thread to move it to: "off the async worker" would be the
    // thread drawing the map for as long as the tab is open. Send the
    // window to the same Web Worker the archive decode uses, and assemble inline only if there
    // is no worker to send it to.
    #[cfg(target_arch = "wasm32")]
    let assembled =
        match crate::wasm_worker::assemble_chunks(frame(chunks.iter().map(|c| c.data())), &object).await {
            Ok(wire) => crate::level2::scan_from_wire(&wire),
            Err(crate::wasm_worker::Error::Unavailable) => {
                assemble_volume(chunks.iter().cloned()).map_err(|e| anyhow::anyhow!("{e}"))
            }
            Err(e) => Err(anyhow::anyhow!("{e}")),
        };
    crate::stats::radar_event("assemble_complete", &object, serde_json::json!({"ok": assembled.is_ok()}));
    let partial = match assembled {
        Ok(s) => s,
        Err(e) => {
            log::debug!("assemble skipped: {e}");
            return;
        }
    };
    let partial_cuts = partial
        .sweeps()
        .iter()
        .filter(|sweep| !sweep.radials().is_empty())
        .count();
    let current_elevation_deg = partial
        .sweeps()
        .iter()
        .rev()
        .find(|sweep| !sweep.radials().is_empty())
        .and_then(|sweep| sweep.elevation_angle_degrees());
    let (cuts_expected, sails_cuts, mrle_cuts) = {
        let vcp = partial.coverage_pattern();
        (
            vcp.number_of_elevation_cuts(),
            vcp.sails_cuts(),
            vcp.mrle_cuts(),
        )
    };
    match kind {
        EmitKind::Initial => *cuts_received = partial_cuts,
        EmitKind::Cut if partial_cuts > 0 => *cuts_received += 1,
        EmitKind::Block | EmitKind::Cut => {}
    }
    if cuts_expected > 0 {
        *cuts_received = (*cuts_received).min(cuts_expected);
    }
    // Duplicate windows need no owned snapshot or radial copies.
    if merged.coverage_pattern_number() == partial.coverage_pattern_number()
        && partial.sweeps().iter().all(|sweep| merged.sweeps().contains(sweep))
    {
        return;
    }
    let (new_scan, changed) = merge_scan(merged, partial);
    if changed.is_empty() {
        return; // nothing new since the last emit; `merged` already holds this content
    }
    let vcp = new_scan.coverage_pattern_number().number();
    let radials_received = new_scan
        .sweeps()
        .iter()
        .map(|sweep| sweep.radials().len())
        .sum();
    let now = chrono::Utc::now();
    let oldest_radial_age = oldest_radial_age_at(&new_scan, now);
    *merged = Arc::new(new_scan);
    let Some(time) = newest_radial_time(merged).and_then(chrono::DateTime::from_timestamp_millis) else {
        return;
    };
    let name = it.current().map_or_else(|| String::from("live"), |id| id.name().to_string());
    crate::stats::radar_event("live_update_ready", &object, serde_json::json!({"newest_radial_ms": time.timestamp_millis(), "changed_elevations": changed}));
    on_update(Update {
        name,
        time,
        scan: Arc::clone(merged),
        changed,
        status: ScanStatus {
            provider: PUBLIC_PROVIDER.label(),
            volume_start_ms: it.current().map(|id| id.date_time_prefix().and_utc().timestamp_millis()),
            chunk_key: it.current().map(chunk_key),
            chunk_last_modified_ms: it.current().and_then(|id| id.upload_date_time()).map(|time| time.timestamp_millis()),
            vcp,
            cuts_received: *cuts_received,
            cuts_expected,
            radials_received,
            current_elevation_deg,
            latency: (now - time).to_std().unwrap_or_default(),
            oldest_radial_age,
            sails_cuts,
            mrle_cuts,
            retries,
            stream_active: true,
        },
    });
}

#[derive(Clone, Copy)]
enum EmitKind {
    Initial,
    Block,
    Cut,
}

/// Keep the prior completed pass under a new partial pass for at most two normal volume cycles.
/// Every retained radial keeps its original collection timestamp, so the status reports its age.
const RETAIN_PRIOR_MS: i64 = 10 * 60_000;

fn newest_radial_time(scan: &Scan) -> Option<i64> {
    scan.sweeps().iter().flat_map(|sweep| sweep.radials())
        .map(|radial| radial.collection_timestamp()).max()
}

fn oldest_radial_age_at(
    scan: &Scan,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Duration> {
    scan.sweeps()
        .iter()
        .flat_map(|sweep| sweep.radials())
        .filter_map(|radial| chrono::DateTime::from_timestamp_millis(radial.collection_timestamp()))
        .filter_map(|collected| (now - collected).to_std().ok())
        .max()
}

/// Stitch a partial sweep onto the base sweep of the same tilt, newest radial wins per azimuth.
///
/// This is the seam fix. A chunk can straddle a sweep boundary, so the chunks assembled for one
/// sweep can also carry the first radials of the next one. Those early radials land in `merged`,
/// and the window for the *next* boundary no longer contains the chunk they came from — so the
/// sweep assembled there is missing its own beginning. Replacing wholesale threw the early
/// radials away and drew the volume with a wedge of empty azimuths: the seam.
fn stitch(base: &Sweep, partial: &Sweep, cutoff_ms: i64) -> Sweep {
    // Select borrowed winners first so overwritten gate arrays are never cloned.
    let mut by_az: std::collections::BTreeMap<u16, &Radial> = base
        .radials()
        .iter()
        .filter(|radial| radial.collection_timestamp() > cutoff_ms)
        .map(|r| (r.azimuth_number(), r))
        .collect();
    for radial in partial.radials().iter().filter(|r| r.collection_timestamp() > cutoff_ms) {
        let replace = by_az
            .get(&radial.azimuth_number())
            .is_none_or(|old| radial.collection_timestamp() >= old.collection_timestamp());
        if replace {
            by_az.insert(radial.azimuth_number(), radial);
        }
    }
    Sweep::new(partial.elevation_number(), by_az.into_values().cloned().collect())
}

/// A repeated low cut may have a new elevation number; split surveillance/Doppler cuts at the
/// same angle must stay separate because they carry different moments.
fn same_cut_type(a: &Sweep, b: &Sweep) -> bool {
    Moment::ALL.iter().all(|moment| {
        let carries = |sweep: &Sweep| sweep.radials().iter().any(|r| moment.select(r).is_some());
        carries(a) == carries(b)
    })
}

/// Merge `partial` into `base`, newest-wins by elevation number.
///
/// A VCP change replaces the volume wholesale (tilt set changed). Otherwise each partial
/// sweep replaces the base sweep with the same elevation number only when it actually differs
/// (`Sweep: PartialEq`), keeping split cuts and the tilt list stable mid-stream. Returns the
/// merged scan and the angles of the sweeps that changed.
/// Unchanged sweeps share radial storage across snapshots.
pub fn merge_scan(base: &Scan, partial: Scan) -> (Scan, Vec<f32>) {
    let latest_prior = newest_radial_time(base);
    let latest_incoming = newest_radial_time(&partial);
    let same_vcp = base.coverage_pattern_number() == partial.coverage_pattern_number();
    if !same_vcp && latest_incoming < latest_prior {
        // A delayed block from a prior strategy must not roll the entire volume backward.
        return (base.clone(), Vec::new());
    }
    let cutoff_ms = latest_prior.max(latest_incoming).unwrap_or(i64::MIN).saturating_sub(RETAIN_PRIOR_MS);
    let mut changed = if same_vcp { Vec::new() } else { elevation_angles(base) };
    let mut sweeps = if same_vcp { base.sweeps().to_vec() } else { Vec::new() };
    let mut changed_nums: Vec<u8> = Vec::new();
    for ps in partial.sweeps() {
        if !ps.radials().iter().any(|r| r.collection_timestamp() > cutoff_ms) {
            continue;
        }
        let en = ps.elevation_number();
        match sweeps.iter().position(|s| s.elevation_number() == en) {
            Some(i) => {
                if &sweeps[i] != ps {
                    let stitched = stitch(&sweeps[i], ps, cutoff_ms);
                    if sweeps[i] != stitched {
                        if let Some(angle) = sweeps[i].elevation_angle_degrees().filter(|old| {
                            stitched.elevation_angle_degrees().is_none_or(|new| (new - old).abs() >= 0.15)
                        }) {
                            changed.push(angle);
                        }
                        sweeps[i] = stitched;
                        changed_nums.push(en);
                    }
                }
            }
            None => {
                let previous = sweeps.iter().filter(|s| {
                    s.elevation_angle_degrees().zip(ps.elevation_angle_degrees())
                        .is_some_and(|(a, b)| (a - b).abs() < 0.15)
                        && same_cut_type(s, ps)
                }).max_by_key(|s| s.radials().iter().map(|r| r.collection_timestamp()).max());
                let next = previous.map_or_else(
                    || ps.clone(),
                    |old| stitch(old, ps, cutoff_ms),
                );
                sweeps.push(next);
                changed_nums.push(en);
            }
        }
    }

    let sweeps = sweeps.into_iter().filter_map(|sweep| {
        if sweep.radials().iter().all(|r| r.collection_timestamp() > cutoff_ms) {
            return Some(sweep);
        }
        let radials: Vec<_> = sweep.radials().iter().filter(|r| r.collection_timestamp() > cutoff_ms)
            .cloned().collect();
        changed.extend(sweep.elevation_angle_degrees());
        if radials.is_empty() {
            return None;
        }
        let clipped = Sweep::new(sweep.elevation_number(), radials);
        changed.extend(clipped.elevation_angle_degrees());
        Some(clipped)
    }).collect();
    let metadata = if same_vcp { base } else { &partial };
    let vcp = metadata.coverage_pattern().clone();
    let scan = match metadata.site() {
        Some(s) => Scan::with_site(s.clone(), vcp, sweeps),
        None => Scan::new(vcp, sweeps),
    };
    changed.extend(changed_nums
        .iter()
        .filter_map(|en| {
            scan.sweeps()
                .iter()
                .find(|s| s.elevation_number() == *en)
                .and_then(|s| s.elevation_angle_degrees())
        }));
    (scan, changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexrad_model::data::{MomentData, PulseWidth, Radial, RadialStatus, VolumeCoveragePattern};

    fn vcp(n: u16) -> VolumeCoveragePattern {
        VolumeCoveragePattern::new(
            n,
            1,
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
        )
    }

    #[test]
    fn scan_status_summary_reports_progress_and_latency() {
        let mut status = ScanStatus {
            provider: "test",
            volume_start_ms: Some(0),
            chunk_key: None,
            chunk_last_modified_ms: None,
            vcp: 212,
            cuts_received: 3,
            cuts_expected: 14,
            radials_received: 720,
            current_elevation_deg: Some(0.5),
            latency: Duration::from_secs(8),
            oldest_radial_age: Some(Duration::from_secs(12)),
            sails_cuts: 2,
            mrle_cuts: 0,
            retries: 0,
            stream_active: true,
        };
        assert_eq!(
            status.summary(),
            "VCP 212 · 0.5° · 3/14 cuts · newest radial 8s old at update · oldest gate 12s · SAILS 2"
        );
        status.retries = 2;
        assert!(status.summary().ends_with(" · 2 retries"));
        status.stream_active = false;
        assert!(status.summary().ends_with(" · archive fallback"));
    }

    // A sweep covering `azimuths` (as azimuth numbers), collected at `t_ms`.
    fn wedge(elevation_number: u8, azimuths: std::ops::Range<u16>, t_ms: i64) -> Sweep {
        wedge_with_moment(elevation_number, azimuths, t_ms, Moment::Reflectivity)
    }

    fn wedge_with_moment(
        elevation_number: u8,
        azimuths: std::ops::Range<u16>,
        t_ms: i64,
        moment: Moment,
    ) -> Sweep {
        let radials = azimuths
            .map(|az| {
                let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![100]);
                let (reflectivity, velocity) = if moment == Moment::Velocity {
                    (None, Some(data))
                } else {
                    (Some(data), None)
                };
                Radial::new(
                    t_ms,
                    az,
                    az as f32 * 0.5,
                    0.5,
                    RadialStatus::ScanStart,
                    elevation_number,
                    0.5,
                    reflectivity,
                    velocity,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            })
            .collect();
        Sweep::new(elevation_number, radials)
    }

    // A sweep at the given elevation number/angle carrying a single reflectivity value.
    fn sweep(elevation_number: u8, angle: f32, refl_raw: u8) -> Sweep {
        let data = MomentData::from_fixed_point(1, 2125, 250, 8, 2.0, 66.0, vec![refl_raw]);
        let radial = Radial::new(
            0,
            90,
            90.0,
            0.5,
            RadialStatus::ScanStart,
            elevation_number,
            angle,
            Some(data),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        Sweep::new(elevation_number, vec![radial])
    }

    #[test]
    fn merge_replaces_changed_sweep_keeps_others() {
        let base = Scan::new(vcp(212), vec![sweep(1, 0.5, 100), sweep(2, 1.5, 100)]);
        // Partial re-sends tilt 1 unchanged and tilt 2 with new data.
        let partial = Scan::new(vcp(212), vec![sweep(1, 0.5, 100), sweep(2, 1.5, 150)]);
        let (merged, changed) = merge_scan(&base, partial);
        assert_eq!(merged.sweeps().len(), 2);
        // Only tilt 2 (~1.5deg) changed.
        assert_eq!(changed.len(), 1);
        assert!(
            (changed[0] - 1.5).abs() < 0.01,
            "changed angle {:?}",
            changed
        );
    }

    #[test]
    fn merge_appends_new_tilt() {
        let base = Scan::new(vcp(212), vec![sweep(1, 0.5, 100)]);
        let partial = Scan::new(vcp(212), vec![sweep(3, 2.4, 120)]);
        let (merged, changed) = merge_scan(&base, partial);
        assert_eq!(merged.sweeps().len(), 2, "new tilt appended");
        assert_eq!(changed.len(), 1);
    }

    #[test]
    fn vcp_change_replaces_wholesale() {
        let base = Scan::new(vcp(212), vec![sweep(1, 0.5, 100), sweep(2, 1.5, 100)]);
        let partial = Scan::new(vcp(35), vec![sweep(1, 0.5, 100)]);
        let (merged, _) = merge_scan(&base, partial);
        assert_eq!(merged.coverage_pattern_number(), vcp(35).pattern_number());
        assert_eq!(merged.sweeps().len(), 1, "wholesale replace");
    }

    #[test]
    fn a_partial_sweep_does_not_punch_a_hole_in_the_one_already_merged() {
        // The seam: a chunk straddled the boundary, so the first 120 azimuths of tilt 1 were
        // already merged, and the window for this boundary only assembles the rest.
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 120..720, 12_000)]);
        let (merged, changed) = merge_scan(&base, partial);
        assert_eq!(changed.len(), 1);
        let r = merged.sweeps()[0].radials();
        assert_eq!(r.len(), 720, "sweep lost radials — this is the seam");
        assert!(
            r.windows(2)
                .all(|w| w[1].azimuth_number() == w[0].azimuth_number() + 1),
            "radials must stay sorted and gapless"
        );
    }

    #[test]
    fn a_new_partial_volume_retains_and_ages_prior_azimuths() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..720, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 0..120, 301_000)]);
        let (merged, _) = merge_scan(&base, partial);
        assert_eq!(merged.sweeps()[0].radials().len(), 720);
        assert_eq!(merged.sweeps()[0].radials()[0].collection_timestamp(), 301_000);
        assert_eq!(merged.sweeps()[0].radials()[120].collection_timestamp(), 1_000);
        assert_eq!(
            oldest_radial_age_at(
                &merged,
                chrono::DateTime::from_timestamp_millis(301_000).unwrap(),
            ),
            Some(Duration::from_secs(300)),
        );
    }

    #[test]
    fn partial_live_scan_progress_keeps_new_old_and_unreceived_distinct() {
        use crate::level2::{azimuth_age, AzimuthAge, Moment};
        let base = Scan::new(vcp(212), vec![wedge(1, 0..4, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 0..2, 301_000)]);
        let (merged, _) = merge_scan(&base, partial);
        let ages = azimuth_age(&merged, Moment::Reflectivity, 0, 300_000).unwrap();
        assert_eq!(ages[0], AzimuthAge::Current);
        assert_eq!(ages[1], AzimuthAge::Current);
        assert_eq!(ages[2], AzimuthAge::Older);
        assert_eq!(ages[3], AzimuthAge::Older);
        assert_eq!(ages[4], AzimuthAge::Missing);
    }

    #[test]
    fn repeated_low_cut_with_new_elevation_number_retains_older_azimuths() {
        use crate::level2::{azimuth_age, bin_scan, AzimuthAge, Moment};
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.33, -97.28, 380, 0);
        let base = Scan::with_site(site, vcp(212), vec![wedge(1, 0..720, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(4, 0..120, 301_000)]);
        let (merged, changed) = merge_scan(&base, partial);
        assert_eq!(changed.len(), 1);
        assert_eq!(merged.sweeps().len(), 2, "keep cut chronology intact");
        assert_eq!(merged.sweeps()[1].elevation_number(), 4);
        assert_eq!(merged.sweeps()[1].radials().len(), 720);
        let reversed = Scan::new(vcp(212), merged.sweeps().iter().rev().cloned().collect());
        let cuts = crate::level2::cut_chronology(&reversed);
        assert_eq!(cuts.iter().map(|cut| cut.elevation_number).collect::<Vec<_>>(), vec![1, 4]);
        assert_eq!(cuts[1].started_at_ms, 301_000,
            "retained prior radials must not backdate the revisit");
        let ages = azimuth_age(&merged, Moment::Reflectivity, 0, 300_000).unwrap();
        assert_eq!(ages[0], AzimuthAge::Current);
        assert_eq!(ages[120], AzimuthAge::Older);
        let image = bin_scan(&merged, Moment::Reflectivity, 0).unwrap();
        assert!(image.data[120 * image.gate_count] > 1, "older sector disappeared from display");

        let (merged, _) = merge_scan(&merged, Scan::new(vcp(212), vec![wedge(4, 120..240, 302_000)]));
        let ages = azimuth_age(&merged, Moment::Reflectivity, 0, 300_000).unwrap();
        assert_eq!(merged.sweeps()[1].radials().len(), 720);
        assert_eq!(ages[180], AzimuthAge::Current);
        assert_eq!(ages[240], AzimuthAge::Older);
    }

    #[test]
    fn repeated_split_cut_does_not_borrow_radials_from_another_moment() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..720, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge_with_moment(2, 0..120, 301_000, Moment::Velocity)]);
        let (merged, _) = merge_scan(&base, partial);
        assert_eq!(merged.sweeps()[1].radials().len(), 120);
        assert!(merged.sweeps()[1].radials().iter().all(|r| r.reflectivity().is_none()));
    }

    #[test]
    fn cut_chronology_uses_latest_collection_when_sweeps_overlap() {
        let long_cut = stitch(&wedge(5, 0..1, 1_000), &wedge(5, 1..2, 500_000), 0);
        let scan = Scan::new(vcp(212), vec![long_cut, wedge(4, 0..1, 301_000)]);
        let cuts = crate::level2::cut_chronology(&scan);
        assert_eq!(cuts.iter().map(|cut| cut.elevation_number).collect::<Vec<_>>(), vec![4, 5]);
        assert_eq!(cuts[1].ended_at_ms, 500_000);
    }

    #[test]
    fn an_expired_prior_volume_does_not_fill_new_gaps() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..720, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 0..120, 901_000)]);
        let (merged, _) = merge_scan(&base, partial);
        assert_eq!(merged.sweeps()[0].radials().len(), 120);
    }

    #[test]
    fn expires_individual_azimuths_without_discarding_recent_neighbors() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..3, 1_000)]);
        let (base, _) = merge_scan(&base, Scan::new(vcp(212), vec![wedge(1, 0..1, 590_000)]));
        let (scan, changed) = merge_scan(&base, Scan::new(vcp(212), vec![wedge(1, 1..2, 602_000)]));
        let observed: Vec<_> = scan.sweeps()[0].radials().iter()
            .map(|radial| (radial.azimuth_number(), radial.collection_timestamp())).collect();
        assert_eq!(observed, vec![(0, 590_000), (1, 602_000)]);
        assert!(changed.contains(&0.5));
    }

    #[test]
    fn expires_untouched_tilts_and_invalidates_their_cached_display() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..3, 1_000), sweep(7, 4.5, 100)]);
        let (scan, changed) = merge_scan(&base, Scan::new(vcp(212), vec![wedge(1, 0..1, 901_000)]));
        assert_eq!(scan.sweeps().len(), 1, "untouched tilt has expired");
        assert!(changed.contains(&4.5));
    }

    #[test]
    fn merging_one_sweep_shares_the_unchanged_radials() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..3, 1_000), sweep(2, 1.5, 100)]);
        let (scan, _) = merge_scan(&base, Scan::new(vcp(212), vec![wedge(1, 0..1, 2_000)]));
        assert_eq!(base.sweeps()[1], scan.sweeps()[1]);
        assert!(std::ptr::eq(base.sweeps()[1].radials(), scan.sweeps()[1].radials()));
        assert_eq!(base.sweeps()[0].radials()[0].collection_timestamp(), 1_000);
        assert_eq!(scan.sweeps()[0].radials()[0].collection_timestamp(), 2_000);
    }

    #[test]
    fn stitching_prefers_the_newer_radial_for_an_azimuth_it_already_has() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 60..180, 9_000)]);
        let (merged, _) = merge_scan(&base, partial);
        let r = merged.sweeps()[0].radials();
        assert_eq!(r.len(), 180, "overlap must dedupe, not duplicate");
        assert_eq!(r[60].collection_timestamp(), 9_000);
    }

    #[test]
    fn reordered_and_duplicated_blocks_converge_without_corrupting_azimuths() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let (scan, _) = merge_scan(&base, Scan::new(vcp(212), vec![wedge(1, 240..360, 3_000)]));
        assert_eq!(scan.sweeps()[0].radials().len(), 240);
        assert!(scan.sweeps()[0].radials().iter().all(|radial|
            !(120..240).contains(&radial.azimuth_number())), "a missing chunk remains a missing sector");
        let (scan, _) = merge_scan(&scan, Scan::new(vcp(212), vec![wedge(1, 120..240, 2_000)]));
        let (scan, _) = merge_scan(&scan, Scan::new(vcp(212), vec![wedge(1, 200..300, 1_500)]));
        let radials = scan.sweeps()[0].radials();
        assert_eq!(radials.len(), 360);
        assert!(radials
            .windows(2)
            .all(|pair| { pair[1].azimuth_number() == pair[0].azimuth_number() + 1 }));
        assert_eq!(radials[250].collection_timestamp(), 3_000);
        let (duplicate, changed) = merge_scan(&scan, Scan::new(vcp(212), vec![wedge(1, 120..240, 2_000)]));
        assert_eq!(duplicate, scan);
        assert!(changed.is_empty(), "duplicate arrival creates no false update");
    }

    #[test]
    fn repeated_elevation_in_one_window_merges_each_partial_in_order() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let partial = Scan::new(
            vcp(212),
            vec![wedge(1, 120..240, 2_000), wedge(1, 60..180, 3_000)],
        );
        let (scan, changed) = merge_scan(&base, partial);
        let radials = scan.sweeps()[0].radials();
        assert_eq!(radials.len(), 240);
        assert_eq!(radials[30].collection_timestamp(), 1_000);
        assert_eq!(radials[90].collection_timestamp(), 3_000);
        assert_eq!(radials[210].collection_timestamp(), 2_000);
        assert_eq!(changed, vec![0.5, 0.5]);
        assert_eq!(base.sweeps()[0].radials().len(), 120);
    }

    #[test]
    fn delayed_older_vcp_does_not_replace_newer_observations() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 901_000)]);
        let partial = Scan::new(vcp(35), vec![wedge(1, 0..120, 1_000)]);
        let (scan, changed) = merge_scan(&base, partial);
        assert_eq!(scan, base);
        assert!(changed.is_empty());
    }

    #[test]
    fn delayed_expired_cut_does_not_replace_newer_observations() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 901_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let (scan, changed) = merge_scan(&base, partial);
        assert_eq!(scan, base);
        assert!(changed.is_empty());
    }

    #[test]
    fn delayed_overlapping_block_does_not_emit_false_change() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 9_000)]);
        let partial = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000)]);
        let (scan, changed) = merge_scan(&base, partial);
        assert_eq!(scan, base);
        assert!(changed.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test(flavor = "multi_thread")]
    async fn emitted_time_comes_from_radials_even_when_upload_time_is_missing() {
        use nexrad_data::aws::realtime::{RetryPolicy, VolumeIndex};
        let archive = nexrad_data::volume::File::new(include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec());
        let expected = archive.scan().unwrap();
        let observed = newest_radial_time(&expected).unwrap();
        let prefix = chrono::DateTime::from_timestamp_millis(observed).unwrap().naive_utc();
        for published in [None, Some(chrono::DateTime::from_timestamp_millis(observed + 60_000).unwrap())] {
            let id = ChunkIdentifier::new("KDMX".to_string(), VolumeIndex::new(999), prefix, 1, ChunkType::Start, published);
            let it = ChunkIterator::from_chunk("KDMX", id, RetryPolicy::default_download(), RetryPolicy::default_discovery());
            let mut base = Arc::new(Scan::with_site(expected.site().unwrap().clone(), expected.coverage_pattern().clone(), Vec::new()));
            let mut cuts = 0;
            let mut update = None;
            emit(&it, &[Chunk::new(archive.data().to_vec()).unwrap()], &mut base, &mut cuts, EmitKind::Initial, 0, &mut |frame| update = Some(frame)).await;
            let update = update.expect("fixture emitted");
            assert_eq!(update.time.timestamp_millis(), observed);
            assert_eq!(update.status.chunk_last_modified_ms, published.map(|time| time.timestamp_millis()));
            assert_eq!(update.status.chunk_key.as_deref(), Some(format!("KDMX/999/{}", update.name).as_str()));
            assert_eq!(update.scan.as_ref(), &expected);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn inactive_stream_does_not_begin_discovery() {
        stream_aws_chunks("invalid".to_string(), Arc::new(Scan::new(vcp(212), Vec::new())), || false,
            |_| panic!("cancelled stream emitted")).await.unwrap();
    }

    #[test]
    fn an_identical_partial_leaves_the_base_and_changed_tilts_unchanged() {
        let base = Scan::new(vcp(212), vec![wedge(1, 0..120, 1_000), sweep(2, 1.5, 150)]);
        let partial = Scan::new(vcp(212), vec![base.sweeps()[0].clone()]);
        let (scan, changed) = merge_scan(&base, partial);
        assert_eq!(scan, base);
        assert!(changed.is_empty());
    }

    #[test]
    fn chunk_assembly_matches_the_same_archived_level2_fixture() {
        let archive = nexrad_data::volume::File::new(
            include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec(),
        );
        let expected = archive.scan().expect("archive fixture decodes");
        let records = archive.records().expect("archive fixture has records");
        let mut start =
            archive.data()[..std::mem::size_of::<nexrad_data::volume::Header>()].to_vec();
        start.extend_from_slice(records[0].data());
        let mut chunks = vec![Chunk::new(start).expect("start chunk")];
        chunks.extend(
            records[1..]
                .iter()
                .map(|record| Chunk::new(record.data().to_vec()).expect("data chunk")),
        );
        let actual = assemble_volume(chunks).expect("chunks assemble");
        assert_eq!(actual, expected);
    }
}

#[cfg(test)]
mod retry_tests {
    use super::{frame, split_framed, tolerate_failure};

    #[test]
    fn transient_failures_retry_then_give_up() {
        assert!(tolerate_failure(1));
        assert!(tolerate_failure(4));
        assert!(!tolerate_failure(5));
        assert!(!tolerate_failure(9));
    }

    /// The framing carries a chunk window across `postMessage` and back. Chunk *contents* are
    /// opaque to it — what has to hold is that n buffers in are the same n buffers out, including
    /// an empty one, which a naive "read until the end" split gets wrong.
    #[test]
    fn framing_round_trips_a_chunk_window() {
        let payloads: Vec<Vec<u8>> = vec![b"AR2V0006.001".to_vec(), vec![], vec![0xff; 300]];
        let framed = frame(payloads.iter().map(|p| p.as_slice()));
        let out = split_framed(&framed).expect("well-formed framing splits");
        assert_eq!(out.len(), payloads.len());
        for (got, want) in out.iter().zip(&payloads) {
            assert_eq!(*got, want.as_slice());
        }
        assert!(split_framed(&framed[..framed.len() - 1]).is_err());
        assert!(split_framed(&framed[..2]).is_err());
        assert!(split_framed(&[])
            .expect("empty framing is an empty window")
            .is_empty());
    }
}
