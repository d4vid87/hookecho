//! Render snapshots and animated loops, and manage their on-disk lifetime.

use super::Server;
use std::time::{Duration, Instant};

/// How long a rendered radar PNG is reused. A volume is ~5 minutes wide, so is this.
pub(super) const SNAPSHOT_TTL: Duration = Duration::from_secs(300);
/// Edge length of the national mosaic. Wider than a site frame because it carries the whole
/// country, and it is the one image on the landing page.
const NATIONAL_PX: u32 = 1400;
/// Zoom for that frame. The verifier's 4.0 frames CONUS at 1000 px; a wider image at the same
/// zoom just adds ocean, so this buys the extra pixels back as detail.
const NATIONAL_ZOOM: f64 = 4.5;

/// The render knobs every image endpoint shares, parsed out of a query string.
pub(super) struct Frame {
    pub(super) site: String,
    pub(super) moment: wxdata::level2::Moment,
    basemap: crate::tiles::BasemapStyle,
    px: u32,
    zoom: Option<f64>,
    zoom_tag: String,
    pub(super) tilt: usize,
    /// Built-in alternate palette by name, or `None` for the product's default table.
    palette: Option<String>,
}

impl Frame {
    pub(super) fn parse(query: &str) -> anyhow::Result<Frame> {
        let site = crate::cloud::param(query, "site").unwrap_or_else(|| "KTLX".to_string());
        let product = crate::cloud::param(query, "product").unwrap_or_else(|| "REF".to_string());
        if !site.chars().all(|c| c.is_ascii_alphanumeric()) {
            anyhow::bail!("bad site");
        }
        let moment = wxdata::level2::Moment::from_code(&product.to_ascii_uppercase())
            .ok_or_else(|| anyhow::anyhow!("unknown product '{product}'"))?;
        // A bare sweep on a blank field is unreadable on a dashboard; the keyless dark vector map
        // is the sane default, and `basemap=none` gets the bare sweep back.
        let basemap = crate::tiles::BasemapStyle::from_slug(
            &crate::cloud::param(query, "basemap").unwrap_or_else(|| "dark".to_string()),
        );
        // A dashboard wants a tile it can fit, and a widget wants its own framing; both are one
        // parameter each on a render that was already happening.
        let size: Option<u32> = crate::cloud::param(query, "size").and_then(|v| v.parse().ok());
        let zoom: Option<f64> = crate::cloud::param(query, "zoom").and_then(|v| v.parse().ok());
        // Elevation index, not degrees: the same number the app's tilt picker uses. A volume has
        // at most a couple of dozen sweeps, and asking past the end is a missing render, not a
        // crash.
        let tilt: usize = crate::cloud::param(query, "tilt")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
            .min(30);
        // Palettes are chosen by exact name from the built-in tables for this product, and
        // an unknown one is a 400 rather than a silent fallback — the caller asked for a specific
        // picture. A name is never a path: this must not become a way to read a file off the
        // server, so nothing here touches the filesystem.
        let palette = match crate::cloud::param(query, "palette") {
            Some(name) => {
                if crate::colormap::named_default(moment) != Some(name.as_str())
                    && !crate::colormap::alt_names(moment).any(|n| n == name)
                {
                    anyhow::bail!("unknown palette '{name}' for {}", moment.short_name());
                }
                Some(name)
            }
            None => None,
        };
        Ok(Frame {
            site,
            moment,
            basemap,
            px: size.unwrap_or(1000).clamp(256, 2048),
            zoom,
            zoom_tag: zoom.map_or_else(|| "auto".to_string(), |z| format!("{z:.2}")),
            tilt,
            palette,
        })
    }

    /// Everything that changes the pixels, in one string — the cache key and the filename both
    /// have to carry all of it. The basemap used to be missing from the filename, so two styles
    /// of the same site raced over one file on disk.
    fn tag(&self) -> String {
        // The palette belongs here for the same reason the basemap does: two callers asking for
        // the same site with different tables would otherwise race over one file on disk.
        let palette = self.palette.as_deref().map_or("std".to_string(), |p| {
            p.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect()
        });
        format!(
            "{}-{}-{}-{}-{}-{}-{}",
            self.site,
            self.moment.short_name(),
            self.basemap.slug(),
            self.px,
            self.zoom_tag,
            self.tilt,
            palette
        )
    }
}

/// Render one frame to `out` and hand back the PNG bytes. `at` picks an archived volume; `None`
/// is the latest one.
///
/// The renderer builds its own runtime, so it can only be called from a plain thread — which this
/// is, one connection per thread.
fn render_png(
    server: &Server,
    f: &Frame,
    at: Option<chrono::DateTime<chrono::Utc>>,
    out: &std::path::Path,
) -> anyhow::Result<Vec<u8>> {
    // `HH:MM`, with the colon: the archive picker parses on it, and a bare `1230` silently falls
    // through to "the latest volume" — which is a loop of the same frame six times.
    let hhmm = at.map(|t| t.format("%H:%M").to_string());
    {
        let Some(_one_at_a_time) = try_render(server, out)? else {
            return Ok(std::fs::read(out)?);
        };
        // Global knobs on the renderer, set under the same lock that serializes the render.
        crate::headless::set_output(Some((f.px, f.px)), f.zoom);
        // Anything this server hands out is a picture someone will look at away from the app, so
        // it carries its warnings, its caption and its scale. The CLI verifiers do not.
        crate::headless::set_extras(true);
        // Set on every render, `Some` or `None`: an unset palette has to clear whatever the
        // previous caller left behind, exactly like the zoom override.
        crate::headless::set_palette(f.palette.clone());
        crate::headless::run(
            out.to_string_lossy().as_ref(),
            &f.site,
            f.moment,
            f.tilt,
            true,
            None,
            None,
            at.map(|t| t.date_naive()),
            hhmm.as_deref(),
            f.basemap,
            false,
        )?;
    }
    Ok(std::fs::read(out)?)
}

/// The render lock, or `None` when somebody else has it and this frame already exists on disk.
///
/// A crawler walking the site directory asks for a few hundred renders at once. Queued on one
/// mutex the last of them waits an hour — long past the point where the CDN in front gives up, so
/// one crawl turns into an error page for everybody. A request that finds the renderer busy
/// therefore does not wait: it serves whatever is on disk, however old, and is fast about it. A
/// frame that has never been rendered at all is the only case left that can fail.
fn try_render<'a>(
    server: &'a Server,
    out: &std::path::Path,
) -> anyhow::Result<Option<std::sync::MutexGuard<'a, ()>>> {
    match server.render.try_lock() {
        Ok(guard) => Ok(Some(guard)),
        Err(_) if out.is_file() => {
            log::debug!("renderer busy; serving stale {}", out.display());
            Ok(None)
        }
        Err(_) => anyhow::bail!("renderer busy, and this frame has never been rendered"),
    }
}

/// Where rendered frames are kept between requests.
fn snapshot_dir() -> anyhow::Result<std::path::PathBuf> {
    let dir = crate::paths::cache_dir()
        .ok_or_else(|| anyhow::anyhow!("no cache directory"))?
        .join("snapshots");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The bytes of a rendered file that is younger than `SNAPSHOT_TTL`, if there is one.
///
/// Anything unreadable, empty, or without a usable modified time is treated as absent — a missing
/// cache entry is a re-render, never an error.
fn fresh_on_disk(path: &std::path::Path) -> Option<Vec<u8>> {
    let age = std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()?;
    if age >= SNAPSHOT_TTL {
        return None;
    }
    std::fs::read(path).ok().filter(|b| !b.is_empty())
}

/// A radar PNG through the same off-screen renderer the `--headless` verifier uses.
///
// ponytail: one render at a time. `palette=` selects a built-in alternate by name; a caller's
// own `.pal` file is not accepted, because a name can never become a path.
pub(super) fn snapshot(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let f = Frame::parse(query)?;
    let key = format!("/snapshot.png?{}", f.tag());
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let dir = snapshot_dir()?;
    prune_snapshots_hourly(&dir);
    let out = dir.join(format!("snapshot-{}.png", f.tag()));
    // Disk is the cache that survives a restart, and the loop path already reuses frames off it.
    // Without this a process that has just started — or one whose LRU dropped this key — re-renders
    // a file written seconds ago, which is the expensive half of the request.
    let png = match fresh_on_disk(&out) {
        Some(bytes) => bytes,
        None => render_png(server, &f, None, &out)?,
    };
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), png.clone()));
    Ok(png)
}

/// The MRMS national mosaic, rendered here rather than hotlinked from the NWS.
///
/// One frame for everybody — there is nothing to vary — so the key, the file and the TTL are all
/// fixed. MRMS publishes every couple of minutes and this holds a render for five, which is still
/// fresher than the ten-minute GIF it replaces.
pub(super) fn national(server: &Server) -> anyhow::Result<Vec<u8>> {
    let key = "/national.png".to_string();
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let out = snapshot_dir()?.join("national.png");
    let png = match fresh_on_disk(&out) {
        Some(bytes) => bytes,
        None => match try_render(server, &out)? {
            Some(_one_at_a_time) => {
                crate::headless::set_output(
                    Some((NATIONAL_PX, NATIONAL_PX)),
                    Some(NATIONAL_ZOOM),
                );
                crate::headless::set_extras(true);
                crate::headless::set_palette(None);
                crate::headless::run_mrms(out.to_string_lossy().as_ref())?;
                archive_national_frame(&out);
                std::fs::read(&out)?
            }
            None => std::fs::read(&out)?,
        },
    };
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), png.clone()));
    Ok(png)
}

/// How many national renders the ring keeps. The warm timer runs every four minutes, so fifteen
/// is about an hour of weather — long enough to see a line move, short enough to encode quickly.
const NATIONAL_FRAMES: usize = 15;

fn national_frame_dir() -> anyhow::Result<std::path::PathBuf> {
    let dir = snapshot_dir()?.join("national-frames");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The sorted ring, oldest first. Names carry the UTC minute, so sorting them is sorting by time.
fn national_frames() -> anyhow::Result<Vec<std::path::PathBuf>> {
    let mut frames: Vec<_> = std::fs::read_dir(national_frame_dir()?)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    frames.sort();
    Ok(frames)
}

/// Keep a copy of a freshly rendered mosaic, and drop the oldest once the ring is full.
///
/// Best effort on purpose: the mosaic itself is already on disk and answered, and a full disk or
/// a racing render must not turn `/national.png` into an error page.
fn archive_national_frame(rendered: &std::path::Path) {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M");
    let copy = || -> anyhow::Result<()> {
        let dir = national_frame_dir()?;
        std::fs::copy(rendered, dir.join(format!("national-{stamp}.png")))?;
        let frames = national_frames()?;
        for old in frames.iter().rev().skip(NATIONAL_FRAMES) {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    };
    if let Err(e) = copy() {
        log::warn!("national frame not archived: {e}");
    }
}

/// The national mosaic as an hour of motion — the same renders `/national.png` already made,
/// muxed rather than re-rendered, so the loop costs a video encode and nothing else.
pub(super) fn national_clip(server: &Server) -> anyhow::Result<Vec<u8>> {
    let key = "/national.mp4".to_string();
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let frames = national_frames()?;
    if frames.len() < 2 {
        anyhow::bail!("not enough national frames yet");
    }
    let out = snapshot_dir()?.join("national.mp4");
    // Re-encode only when the ring has moved on since the last one.
    let newest = frames
        .last()
        .and_then(|p| p.metadata().ok()?.modified().ok());
    let encoded = out.metadata().ok().and_then(|m| m.modified().ok());
    if !matches!((encoded, newest), (Some(e), Some(n)) if e >= n) {
        let images: Vec<_> = frames
            .iter()
            .filter_map(|p| {
                Some(
                    image::load_from_memory(&std::fs::read(p).ok()?)
                        .ok()?
                        .to_rgba8(),
                )
            })
            .collect();
        crate::loopexport::encode_mp4(&images, 6, &out)?;
    }
    let body = std::fs::read(&out)?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

/// Rendered loop frames older than this are never wanted again — the window only slides forward.
const LOOP_FRAME_TTL: Duration = Duration::from_secs(2 * 3600);

/// A radar loop as a GIF (or MP4), for the dashboard that wants motion rather than a still.
///
/// This is the Home Assistant camera endpoint: point a `generic` camera or a picture card at it
/// and the last half hour animates. Each frame is a full render, so the answer is cached for the
/// same window a snapshot is, and frames already on disk are reused — a poll a minute later
/// renders one new frame, not six.
///
pub(super) fn loop_clip(
    server: &Server,
    query: &str,
    format: crate::loopexport::LoopFormat,
) -> anyhow::Result<Vec<u8>> {
    let f = Frame::parse(query)?;
    // Six frames is half an hour of storm, and the ceiling is there because each one is a full
    // render on a machine that is probably also serving snapshots.
    let count: usize = crate::cloud::param(query, "frames")
        .and_then(|v| v.parse().ok())
        .unwrap_or(6)
        .clamp(2, 12);
    let fps: u32 = crate::cloud::param(query, "fps")
        .and_then(|v| v.parse().ok())
        .unwrap_or(2)
        .clamp(1, 10);
    let source_timing = match crate::cloud::param(query, "timing").as_deref() {
        None | Some("fixed") => false,
        Some("source") => true,
        Some(other) => anyhow::bail!("unknown timing '{other}' (use fixed or source)"),
    };
    let ext = match format {
        crate::loopexport::LoopFormat::Gif => "gif",
        crate::loopexport::LoopFormat::Mp4 => "mp4",
    };

    let end = crate::cloud::param(query, "time")
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map(|time| time.with_timezone(&chrono::Utc))
                .map_err(|_| anyhow::anyhow!("time must be RFC3339"))
        })
        .transpose()?
        .unwrap_or_else(chrono::Utc::now);
    let date = crate::cloud::param(query, "date")
        .map(|value| {
            chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .map_err(|_| anyhow::anyhow!("date must be YYYY-MM-DD"))
        })
        .transpose()?
        .unwrap_or_else(|| end.date_naive());
    let objects = server
        .rt
        .block_on(wxdata::level2::list_volumes(&f.site, date))?;
    let times = select_loop_times(&objects, end, count);
    anyhow::ensure!(times.len() >= 2, "not enough radar frames for a loop");
    let newest = times.last().expect("at least two frames").timestamp();
    let timing_tag = if source_timing { "source" } else { "fixed" };
    let key = format!(
        "/loop.{ext}?{}-{count}-{fps}-{newest}-{timing_tag}",
        f.tag()
    );
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }

    let dir = snapshot_dir()?;
    let mut frames = Vec::with_capacity(count);
    let mut frame_delays: Vec<u32> = Vec::with_capacity(count);
    let mut last: Option<Vec<u8>> = None;
    let delays_ms = loop_delays(&times, fps, source_timing);
    for (index, at) in times.into_iter().enumerate() {
        let out = dir.join(format!("loop-{}-{}.png", f.tag(), at.format("%Y%m%d-%H%M")));
        // An archived frame never changes, so one already on disk is the answer. Only the newest
        // step is rendered on a repeat poll.
        let png = match std::fs::read(&out) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            _ => render_png(server, &f, Some(at), &out)?,
        };
        // Two steps can land on the same volume — a site scanning every 3.5 minutes has no frame
        // newer than the one three minutes old, so the head of the window repeats it. Identical
        // consecutive frames are a stutter in the loop, not information.
        if last.as_deref() == Some(png.as_slice()) {
            if let Some(delay) = frame_delays.last_mut() {
                *delay = (*delay + delays_ms[index]).min(15 * 60 * 1_000);
            }
            continue;
        }
        frames.push(image::load_from_memory(&png)?.to_rgba8());
        frame_delays.push(delays_ms[index]);
        last = Some(png);
    }
    prune_loop_frames(&dir);
    prune_stale(&dir, "snapshot-", SNAPSHOT_FILE_TTL);

    let clip = dir.join(format!("loop-{}.{ext}", f.tag()));
    match format {
        crate::loopexport::LoopFormat::Gif => {
            crate::loopexport::encode_gif_timed(&frames, &frame_delays, &clip)?
        }
        crate::loopexport::LoopFormat::Mp4 => {
            crate::loopexport::encode_mp4_timed(&frames, &frame_delays, &clip)?
        }
    }
    let body = std::fs::read(&clip)?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

fn loop_delays(times: &[chrono::DateTime<chrono::Utc>], fps: u32, source: bool) -> Vec<u32> {
    let mut delays = vec![1_000 / fps.max(1); times.len()];
    if source {
        for (index, pair) in times.windows(2).enumerate() {
            delays[index] = (pair[1] - pair[0])
                .num_milliseconds()
                .clamp(100, 15 * 60 * 1_000) as u32;
        }
        if times.len() > 1 {
            delays[times.len() - 1] = delays[times.len() - 2];
        }
    }
    delays
}

fn select_loop_times(
    objects: &[wxdata::level2::Identifier],
    end: chrono::DateTime<chrono::Utc>,
    count: usize,
) -> Vec<chrono::DateTime<chrono::Utc>> {
    let mut times: Vec<_> = objects
        .iter()
        .filter_map(|object| object.date_time())
        .filter(|time| *time <= end)
        .rev()
        .take(count)
        .collect();
    times.reverse();
    times
}

/// How long a rendered snapshot stays on disk. Longer than a loop frame's TTL because a snapshot
/// URL is shareable and may be fetched again; short enough that a headless box does not keep every
/// render it has ever served (186 MB observed).
const SNAPSHOT_FILE_TTL: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// Drop loop frames that have slid out of every window. Without this the cache directory grows by
/// a render every five minutes for as long as the box is up.
fn prune_loop_frames(dir: &std::path::Path) {
    prune_stale(dir, "loop-", LOOP_FRAME_TTL);
}

/// Sweep stale snapshot renders, at most once an hour. Reading the directory on every request
/// would be the wrong shape for a route this hot.
fn prune_snapshots_hourly(dir: &std::path::Path) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) {
        return;
    }
    *last = Some(Instant::now());
    prune_stale(dir, "snapshot-", SNAPSHOT_FILE_TTL);
}

/// Remove files in `dir` named `prefix*` last modified more than `ttl` ago.
///
/// Snapshots needed this too: only the GUI ever swept that directory, so a `--serve` box with no
/// window grew without bound.
fn prune_stale(dir: &std::path::Path, prefix: &str, ttl: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_name().to_string_lossy().starts_with(prefix) {
            continue;
        }
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().unwrap_or_default() > ttl)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_selection_uses_exact_archive_times_before_requested_end() {
        let objects = [0, 5, 10, 15]
            .into_iter()
            .map(|minute| {
                wxdata::level2::Identifier::new(format!(
                    "KTLX20240526_01{minute:02}00_V06"
                ))
            })
            .collect::<Vec<_>>();
        let end = "2024-05-26T01:12:00Z".parse().unwrap();
        let times = select_loop_times(&objects, end, 2);
        assert_eq!(
            times
                .iter()
                .map(|time| time.format("%H:%M").to_string())
                .collect::<Vec<_>>(),
            ["01:05", "01:10"]
        );
    }

    #[test]
    fn loop_timing_can_follow_source_intervals() {
        let times = ["01:00", "01:05", "01:12"]
            .map(|time| format!("2024-05-26T{time}:00Z").parse().unwrap());
        assert_eq!(loop_delays(&times, 2, false), [500, 500, 500]);
        assert_eq!(loop_delays(&times, 2, true), [300_000, 420_000, 420_000]);
    }

    #[test]
    fn a_palette_is_an_exact_builtin_name_or_a_refusal() {
        let rain = Frame::parse("site=KTLX&palette=Ben%27s%20BR").unwrap();
        assert_eq!(rain.palette.as_deref(), Some("Ben's BR"));
        let wind = Frame::parse("site=KTLX&product=VEL&palette=SamBV").unwrap();
        assert_eq!(wind.palette.as_deref(), Some("SamBV"));
        let cc = Frame::parse("site=KTLX&product=CC&palette=Stony%20Brook%20University").unwrap();
        let zdr = Frame::parse("site=KTLX&product=ZDR&palette=Stony%20Brook%20University").unwrap();
        assert_ne!(cc.tag(), zdr.tag());
        assert!(Frame::parse("site=KTLX&product=CC&palette=NWS%20St.%20Louis%20CC").is_ok());
        assert!(Frame::parse("site=KTLX&product=CC&palette=Russian%20CC").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=WDT%20CU%20ZDR").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=Classic%20ZDR").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=Russian%20CC").is_err());
        assert!(Frame::parse("site=KTLX&palette=SamBV").is_err());
        let classic = Frame::parse("site=KTLX&palette=Classic%20GRLevelX").unwrap();
        assert_eq!(classic.palette.as_deref(), Some("Classic GRLevelX"));
        assert!(Frame::parse("site=KTLX&product=VEL&palette=Classic%20GRLevelX").is_err());
        let name = crate::colormap::alt_names(wxdata::level2::Moment::Reflectivity)
            .next()
            .expect("reflectivity has an alternate");
        let q = format!("site=KTLX&palette={}", crate::cloud::urlencode(name));
        let f = Frame::parse(&q).unwrap();
        assert_eq!(f.palette.as_deref(), Some(name));
        // The palette changes the pixels, so it has to change the filename too.
        assert_ne!(f.tag(), Frame::parse("site=KTLX").unwrap().tag());
        assert!(
            !f.tag().contains(['/', '\\', ' ']),
            "tag becomes a filename"
        );

        // Not a name of a table this product has, not a path, not a near miss.
        assert!(Frame::parse("site=KTLX&palette=viridis").is_err());
        assert!(Frame::parse("site=KTLX&palette=../../etc/passwd").is_err());
        // The alternate belongs to reflectivity; spectrum width has none at all.
        assert!(Frame::parse(&format!("site=KTLX&product=SW&palette={name}")).is_err());
    }

    #[test]
    fn a_frame_carries_everything_that_changes_the_pixels() {
        let f = Frame::parse("site=KOUN&product=vel&size=512&zoom=8&tilt=2&basemap=light").unwrap();
        assert_eq!(f.site, "KOUN");
        assert_eq!(f.px, 512);
        assert_eq!(f.tilt, 2);
        // Two renders that differ in any knob must not share a cache key or a filename.
        let other =
            Frame::parse("site=KOUN&product=vel&size=512&zoom=8&tilt=3&basemap=light").unwrap();
        assert_ne!(f.tag(), other.tag());
        assert!(
            !f.tag().contains(['/', '\\', ' ']),
            "tag becomes a filename"
        );

        // Defaults are the dashboard case: latest reflectivity on the dark vector map.
        let d = Frame::parse("").unwrap();
        assert_eq!(d.site, "KTLX");
        assert_eq!(d.zoom_tag, "auto");

        // A site is pasted into a URL by whoever is looking; it also becomes a path segment.
        assert!(Frame::parse("site=../../etc").is_err());
        assert!(Frame::parse("product=NOPE").is_err());
    }

    /// A file just written is reused; one backdated past the TTL is not; a missing one is absent.
    #[test]
    fn only_young_files_are_reused() {
        let dir = std::env::temp_dir().join(format!("hookecho-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("snapshot.png");

        assert!(fresh_on_disk(&path).is_none(), "no file is no answer");
        std::fs::write(&path, b"pixels").unwrap();
        assert_eq!(fresh_on_disk(&path).as_deref(), Some(&b"pixels"[..]));

        // An empty file is what a half-finished render leaves behind, and it is not an answer.
        std::fs::write(&path, b"").unwrap();
        assert!(fresh_on_disk(&path).is_none());

        // Backdated past the TTL: the volume has moved on, so the pixels have to be rebuilt.
        std::fs::write(&path, b"pixels").unwrap();
        let old = std::time::SystemTime::now() - SNAPSHOT_TTL - Duration::from_secs(1);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(fresh_on_disk(&path).is_none(), "stale file was reused");

        std::fs::remove_dir_all(&dir).ok();
    }
}
