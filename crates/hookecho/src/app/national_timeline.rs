//! National time selection stays separate from the live warning clock.
//! Only the selected mosaic is loaded. It never replaces the current MRMS
//! grid used by monitoring, measurements or other workspaces.
use super::{
    forecast_briefing::{spawn, Job},
    mrms_upload, HookEchoApp, Moment,
};
use crate::render::{FieldLayer, MrmsUpload};
use chrono::{DateTime, Duration, Timelike, Utc};
use wxdata::{
    field::FieldFrame,
    hrrr,
    mrms::{self, MrmsField},
};

type Time = DateTime<Utc>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    History(u8),
    Now,
    Projection(u8),
    Lead(u8),
}

impl Step {
    pub(super) fn label(self) -> String {
        match self {
            Self::History(m) => format!("MRMS  −{m} min"),
            Self::Now => "Live radar".into(),
            Self::Projection(m) => format!("Motion  +{m} min"),
            Self::Lead(h) => format!("HRRR  +{h}h"),
        }
    }
}

// The lead is relative to the HRRR cycle, not to the local clock.
pub(super) const FIRST_LEAD: u8 = 3;
pub(super) const LAST_LEAD: u8 = 18;
pub(super) const NEAR: [Step; 7] = [
    Step::History(60),
    Step::History(45),
    Step::History(30),
    Step::History(15),
    Step::Now,
    Step::Projection(15),
    Step::Projection(30),
];

struct Preview {
    step: Step,
    target: Time,
    reference: Option<Time>,
    job: Option<Job<MrmsField>>,
    upload: Option<super::uploads::ReflectivityUpload>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct Timeline {
    preview: Option<Preview>,
    model: Option<Job<FieldFrame>>,
    pub(super) comparison_error: Option<String>,
    pub(super) pinned_run: Option<Time>,
}

impl Timeline {
    pub(super) fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    pub(super) fn comparing(&self) -> bool {
        self.model.is_some()
    }

    pub(super) fn preview_status(&self) -> Option<(Time, Option<Time>, Option<&str>)> {
        let p = self.preview.as_ref()?;
        Some((
            p.target,
            p.reference,
            p.error.as_deref(),
        ))
    }

    pub(super) fn loading(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| p.job.is_some())
    }
}

impl HookEchoApp {
    pub(super) fn national_step(&self) -> Step {
        if self.national_forecast() {
            Step::Lead(self.hrrr_fcst_hour)
        } else {
            self.national_timeline
                .preview
                .as_ref()
                .map_or(Step::Now, |p| p.step)
        }
    }

    pub(super) fn select_national_step(&mut self, step: Step, ctx: &egui::Context) {
        let now = Utc::now();
        if let Step::Lead(lead) = step {
            let run = self
                .national_forecast()
                .then(|| {
                    self.national_timeline
                        .pinned_run
                        .or_else(|| self.national_forecast_stamp()?.run_time)
                })
                .flatten();
            if !self.national_forecast() {
                self.set_national_source(true);
            }
            self.national_timeline.pinned_run = run;
            self.select_national_hour(lead);
            return;
        }
        self.set_national_source(false);
        if step == Step::Now {
            return;
        }
        let http = self.http.clone();
        let cap = self.field_texture_cap().min(2048);
        let live = self
            .fields
            .get(&FieldLayer::Mrms)
            .and_then(|s| s.frame.clone());
        let reference = live.as_ref().map(|frame| frame.stamp.valid_time);
        let (target, base) = match step {
            Step::History(m) => (now - Duration::minutes(m.into()), None),
            Step::Projection(m) => (
                reference.unwrap_or(now) + Duration::minutes(m.into()),
                reference,
            ),
            _ => unreachable!(),
        };
        let job = spawn(self, ctx, async move {
            if matches!(step, Step::History(_)) {
                return mosaic(&http, target, cap).await;
            }
            let live = live.ok_or_else(|| anyhow::anyhow!("Waiting for fresh MRMS radar"))?;
            let end = live.stamp.valid_time;
            anyhow::ensure!(
                (Duration::zero()..=Duration::minutes(8)).contains(&(now - end)),
                "MRMS is too old to project"
            );
            // Roughly 5 km cells. Never compare a downsampled mosaic against
            // the full-resolution grid, or retain another 100 MB of native data.
            let edge = cap.min(1400);
            let previous = mosaic(&http, end - Duration::minutes(12), edge).await?;
            wxdata::task::blocking(move || {
                let small = live.field().decimated_display(edge);
                project(
                    &previous,
                    small.as_ref().unwrap_or_else(|| live.field()),
                    target,
                )
            })
            .await?
        });
        self.national_timeline.preview = Some(Preview {
            step,
            target,
            reference: base,
            job: Some(job),
            error: None,
            upload: None,
        });
    }

    pub(super) fn compare_national_forecast(&mut self, ctx: &egui::Context) {
        if self.national_timeline.comparing() {
            self.national_timeline.model = None;
            return;
        }
        self.pause_national_loop();
        self.national_timeline.comparison_error = None;
        let http = self.http.clone();
        let (run, valid) = comparison_times(Utc::now());
        self.national_timeline.model = Some(spawn(self, ctx, async move {
            let (model, _) = hrrr::exact_reflectivity(&http, run, 3).await?;
            anyhow::ensure!(model.field.time == valid, "HRRR valid time mismatch");
            Ok(model.into_reflectivity_frame())
        }));
    }

    pub(super) fn update_national_timeline(&mut self, ctx: &egui::Context) {
        if !self.lean_national_active() {
            if !self.comparing_forecast() {
                self.national_timeline = Timeline::default();
            }
            return;
        }
        if let Some(p) = &mut self.national_timeline.preview {
            if let Some(result) = p.job.as_ref().and_then(Job::take) {
                p.job = None;
                match result {
                    Ok(grid) => {
                        // Retain only the display indices. The native mosaic for
                        // measurement is independent of this timeline preview.
                        p.target = grid.time;
                        p.upload = Some(super::uploads::ReflectivityUpload::new(
                            mrms_upload(&grid, self.palettes.table(Moment::Reflectivity)), self.palettes.gen,
                        ));
                    }
                    Err(err) => p.error = Some(err),
                }
            }
            if matches!(p.step, Step::Projection(_)) && p.target <= Utc::now() {
                p.job = None;
                p.upload = None;
                p.error = Some("Projection expired".into());
            }
        }
        if let Some(result) = self.national_timeline.model.as_ref().and_then(Job::take) {
            self.national_timeline.model = None;
            match result {
                Ok(model) => {
                    self.clear_environment_point();
                    if let Some(cached) = self.national_timeline.preview.as_mut().and_then(|p| p.upload.as_mut()) {
                        cached.requeue();
                    }
                    self.open_model_comparison(ctx, model);
                }
                Err(_) => {
                    self.national_timeline.comparison_error =
                        Some("Earlier HRRR run unavailable".into())
                }
            }
            ctx.request_repaint();
        }
    }

    // CompareMrms is a private texture used only when the paired maps are open.
    // A single-panel preview can safely borrow it without touching the live head.
    pub(super) fn prepare_national_preview(
        &mut self,
        uploads: &mut Vec<(FieldLayer, MrmsUpload)>,
        draws: &mut Vec<(FieldLayer, f32)>,
    ) {
        if !self.lean_national_active() {
            return;
        }
        let Some(p) = &mut self.national_timeline.preview else {
            return;
        };
        draws.clear();
        let Some(cached) = &mut p.upload else { return };
        if let Some(upload) = cached.take_update(&self.palettes, self.settings.gate_filter(true)) {
            uploads.push((FieldLayer::CompareMrms, upload));
        }
        draws.push((
            FieldLayer::CompareMrms,
            self.views[self.active].appearance.opacity,
        ));
    }
}

fn comparison_times(now: Time) -> (Time, Time) {
    // Allow five minutes for publication around the hour.
    let valid = (now - Duration::minutes(5))
        .with_minute(0)
        .unwrap()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    (valid - Duration::hours(3), valid)
}

async fn mosaic(http: &reqwest::Client, target: Time, cap: usize) -> anyhow::Result<MrmsField> {
    let tolerance = Duration::minutes(3);
    let keys = mrms::observation_keys(
        http,
        mrms::REFLECTIVITY,
        target - tolerance,
        target + tolerance,
    )
    .await?;
    let (at, key) = keys
        .into_iter()
        .min_by_key(|(t, _)| ((*t - target).abs(), *t))
        .ok_or_else(|| anyhow::anyhow!("No MRMS scan within 3 minutes"))?;
    let (frame, display) =
        mrms::fetch_frame_key_display(http, mrms::REFLECTIVITY, &key, cap).await?;
    let time = frame.stamp.valid_time;
    anyhow::ensure!(
        (time - target).abs() <= tolerance && (time - at).abs() <= Duration::minutes(1),
        "MRMS time mismatch"
    );
    Ok(display.unwrap_or_else(|| frame.field().clone()))
}

// Local echo translation, using two real scans. Search the previous mosaic for
// the closest matching pattern in each neighborhood. Only carry coherent echoes
// forward. Untracked patches stay transparent, including missing coverage.
fn project(older: &MrmsField, newer: &MrmsField, target: Time) -> anyhow::Result<MrmsField> {
    let elapsed = (newer.time - older.time).num_seconds();
    let ahead = (target - newer.time).num_seconds();
    anyhow::ensure!(
        (540..=900).contains(&elapsed) && (1..=1800).contains(&ahead),
        "Projection needs two recent radar scans"
    );
    let (nx, ny) = (newer.nx, newer.ny);
    anyhow::ensure!(
        nx == older.nx
            && ny == older.ny
            && older.lon_west == newer.lon_west
            && older.lon_east == newer.lon_east
            && older.lat_north == newer.lat_north
            && older.lat_south == newer.lat_south,
        "Radar grids changed"
    );
    let mut out = MrmsField {
        time: target,
        values: vec![f32::NAN; nx * ny],
        nx,
        ny,
        lon_west: newer.lon_west,
        lon_east: newer.lon_east,
        lat_north: newer.lat_north,
        lat_south: newer.lat_south,
    };
    const SIDE: usize = 24;
    let scale = ahead as f32 / elapsed as f32;
    let mut tracked = 0;
    for y0 in (0..ny).step_by(SIDE) {
        for x0 in (0..nx).step_by(SIDE) {
            let mut echoes = Vec::new();
            let mut energy = 0.;
            for y in y0..(y0 + SIDE).min(ny) {
                for x in x0..(x0 + SIDE).min(nx) {
                    let z = newer.values[y * nx + x];
                    if z.is_finite() && z >= 16. {
                        let w = (z - 10.).min(50.);
                        echoes.push((x, y, w));
                        energy += w * w;
                    }
                }
            }
            if echoes.len() < 5 {
                continue;
            }
            let mut best = (0., 0isize, 0isize);
            for dy in -6isize..=6 {
                for dx in -6isize..=6 {
                    let mut dot = 0.;
                    let mut old_energy = 0.;
                    let mut covered = 0;
                    for &(x, y, w) in &echoes {
                        let (u, v) = (x.wrapping_add_signed(-dx), y.wrapping_add_signed(-dy));
                        if u >= nx || v >= ny {
                            continue;
                        }
                        let old = older.values[v * nx + u];
                        if !old.is_finite() {
                            continue;
                        }
                        covered += 1;
                        let value = (old - 10.).clamp(0., 50.);
                        dot += w * value;
                        old_energy += value * value;
                    }
                    if covered * 4 < echoes.len() * 3 {
                        continue;
                    }
                    let similarity = 2. * dot / (energy + old_energy);
                    let score = similarity - 0.002 * (dx * dx + dy * dy) as f32;
                    if score > best.0 {
                        best = (score, dx, dy);
                    }
                }
            }
            if best.0 < 0.75 {
                continue;
            }
            let dx = (best.1 as f32 * scale).round() as isize;
            let dy = (best.2 as f32 * scale).round() as isize;
            for (x, y, _) in echoes {
                let (u, v) = (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
                if u >= nx || v >= ny {
                    continue;
                }
                let at = v * nx + u;
                if newer.values[at].is_finite() {
                    out.values[at] = out.values[at].max(newer.values[y * nx + x]);
                    tracked += 1;
                }
            }
        }
    }
    anyhow::ensure!(tracked > 0, "No echoes with reliable motion");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_hour_model_matches_a_completed_hour_across_midnight() {
        let now = "2026-12-15T00:04:59Z".parse().unwrap();
        let (run, valid) = comparison_times(now);
        assert_eq!(run, "2026-12-14T20:00:00Z".parse::<Time>().unwrap());
        assert_eq!(valid - run, Duration::hours(3));
        assert_eq!(
            comparison_times(now + Duration::seconds(1)).1,
            valid + Duration::hours(1)
        );
    }

    fn sweep(time: Time, left: usize) -> MrmsField {
        let mut grid = MrmsField {
            nx: 24,
            ny: 24,
            values: vec![0.; 576],
            lon_west: -98.,
            lon_east: -97.,
            lat_north: 35.,
            lat_south: 34.,
            time,
        };
        for y in 5..10 {
            for x in left..left + 4 {
                grid.values[y * 24 + x] = 40.;
            }
        }
        grid
    }

    #[test]
    fn motion_uses_real_scan_spacing_and_rejects_missing_or_misaligned_frames() {
        let now = Time::from_timestamp(7200, 0).unwrap();
        let end = now + Duration::minutes(30);
        let live = sweep(now, 10);
        let mut old = sweep(now - Duration::minutes(12), 8);
        let projected = project(&old, &live, end).unwrap();
        assert_eq!(projected.time, end);
        assert_eq!(projected.values[6 * 24 + 15], 40.);
        assert!(projected.values[6 * 24 + 10].is_nan());
        assert!(project(&live, &live, end).is_err());
        old.values.fill(f32::NAN);
        assert!(project(&old, &live, end).is_err());
        old.lon_west -= 1.;
        assert!(project(&old, &live, end).is_err());
    }

    #[test]
    fn stationary_echo_stays_put() {
        let now = Time::from_timestamp(7200, 0).unwrap();
        let live = sweep(now, 10);
        let old = sweep(now - Duration::minutes(12), 10);
        let projected = project(&old, &live, now + Duration::minutes(15)).unwrap();
        assert_eq!(projected.values[6 * 24 + 10], 40.);
        assert!(projected.values[6 * 24 + 9].is_nan());
    }
}
