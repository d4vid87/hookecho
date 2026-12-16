//! Satellite is a background for the selected observation, not a workspace
//! product. Never change fields_on, the radar palette, or national navigation.
use crate::app::{
    field_upload_indexed,
    forecast_briefing::{spawn, Job},
    national_timeline::Step,
    HookEchoApp,
};
use crate::render::{field_ramps, mercator::world_to_lonlat, FieldLayer as FL, MrmsUpload};
use crate::timefmt::fmt_clock;
use crate::ui::a11y::Named as _;
use crate::ui::forecast_style as fs;
use chrono::{DateTime, Duration, Utc};
use egui::{Color32, RichText, Ui};
use wxdata::abi::{self, Satellite};
use wxdata::clock::Instant;
use wxdata::level2::Moment;

type Time = DateTime<Utc>;
const BANDS: [u8; 3] = [2, 13, 9];
const LABELS: [&str; 3] = ["Visible", "Infrared", "Water vapor"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Source {
    satellite: Satellite,
    band: u8,
}

impl Source {
    fn for_map(band: u8, longitude: f64, zoom: f64) -> Self {
        // East covers the continental overview. West improves the viewing
        // angle for local western maps. Use one projection across the pane.
        let satellite = if longitude < -110. && zoom >= 6. {
            Satellite::West
        } else {
            Satellite::East
        };
        Self { satellite, band }
    }

    fn index(self) -> usize {
        BANDS.iter().position(|&b| b == self.band).unwrap_or(1)
    }

    fn layer(self) -> FL {
        match self.band {
            2 => FL::GoesVisible,
            9 => FL::GoesMidWaterVapor,
            _ => FL::GoesC13,
        }
    }
}

struct Frame {
    end: Time,
    valid: Time,
    checked_through: Time,
    upload: MrmsUpload,
    // Keep the calibrated display grid for IR readings without retaining
    // full decoded imagery or deriving temperatures from palette indices.
    infrared: Option<wxdata::mrms::MrmsField>,
}

enum Lookup {
    New(Box<Frame>),
    Cached(Time),
    Gap,
}

struct Pending {
    at: Time,
    job: Job<Lookup>,
}

#[derive(PartialEq)]
struct Isolation {
    slot: usize,
    pane: usize,
    moment: Moment,
    site: Option<String>,
}

#[derive(Default)]
pub(in crate::app) struct State {
    source: Option<Source>,
    frames: Vec<Frame>,
    pending: Option<Pending>,
    gap: Option<(Time, Instant)>,
    uploaded: Option<(Source, Time)>,
    isolation: Option<Isolation>,
}

fn in_window(end: Time, valid: Time, at: Time) -> bool {
    valid <= end && end <= at && at - valid <= abi::CONUS_MAX_AGE
}

impl State {
    fn frame(&self, at: Time) -> Option<&Frame> {
        self.frames
            .iter()
            .filter(|f| in_window(f.end, f.valid, at))
            .max_by_key(|f| f.end)
    }

    fn gap(&self, at: Time) -> bool {
        self.gap.is_some_and(|(checked, when)| {
            (at - checked).abs() < Duration::minutes(3) && when.elapsed().as_secs() < 60
        })
    }

    fn accept(&mut self, at: Time, result: Result<Lookup, String>) {
        match result {
            Ok(Lookup::New(frame)) => {
                self.frames.push(*frame);
                // Bound retained memory even in an arbitrarily long archive.
                if self.frames.len() > 6 {
                    self.frames.remove(0);
                }
            }
            Ok(Lookup::Cached(end)) => {
                if let Some(frame) = self.frames.iter_mut().find(|f| f.end == end) {
                    frame.checked_through = frame.checked_through.max(at);
                }
            }
            Ok(Lookup::Gap) | Err(_) => self.gap = Some((at, Instant::now())),
        }
    }
}

impl HookEchoApp {
    pub(in crate::app) fn weather_reference_time(&self) -> Option<Time> {
        let pane = self.active;
        let view = self.views.get(pane)?;
        if self.comparing_forecast() || view.timeline.forecast_hour().is_some() {
            return None;
        }
        if self.lean_national_active() {
            match self.national_step() {
                Step::Projection(_) | Step::Lead(_) => return None,
                Step::History(_) => {
                    let (time, _, error) = self.national_timeline.preview_status()?;
                    return (!self.national_timeline.loading() && error.is_none()).then_some(time);
                }
                Step::Now => {}
            }
        }
        if view.show_radar {
            return view.displayed_time();
        }
        let layer = view.fields_on.iter().copied().find(|layer| {
            layer
                .descriptor()
                .is_some_and(|d| d.family == wxdata::field::FieldFamily::Mrms)
                && self.field_aligned(pane, *layer)
        })?;
        Some(
            self.field_state(pane, layer)?
                .metadata
                .as_ref()?
                .1
                .valid_time,
        )
    }

    fn satellite_source(&self) -> Source {
        let camera = self.views[self.active].camera;
        Source::for_map(
            self.layer_prefs().band,
            world_to_lonlat(camera.center.0, camera.center.1).0,
            camera.zoom,
        )
    }

    fn satellite_target(&self) -> Option<(Source, Time)> {
        if !self.layer_sat_on()
            || self.layer_prefs().opacity == 0
            || self.radar_only_active()
            || self.radar_blink_ready(self.active)
            || self.views[self.active]
                .fields_on
                .iter()
                .any(|l| l.is_native_abi())
        {
            return None;
        }
        Some((self.satellite_source(), self.weather_reference_time()?))
    }

    // Only mask the weather product while a usable satellite pixel is present
    // at the map center. Keep the original radar clock, settings and overlays.
    fn isolation_target(&self) -> Option<Isolation> {
        let frame = self.satellite_frame()?;
        let view = &self.views[self.active];
        let (lon, lat) = world_to_lonlat(view.camera.center.0, view.camera.center.1);
        let grid = &frame.upload;
        let [w, n, e, s, ..] = grid.uniform;
        let x = (lon as f32 - w) / (e - w);
        let y = (lat as f32 - n) / (s - n);
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return None;
        }
        let index = (y * (grid.ny - 1) as f32).round() as u32 * grid.nx
            + (x * (grid.nx - 1) as f32).round() as u32;
        if grid.data.get(index as usize).copied().unwrap_or(0) == 0
            || (self.layer_prefs().band == 2 && crate::astro::is_dark(lat, lon, frame.valid))
        {
            return None;
        }
        Some(Isolation {
            slot: self.layer_slot(),
            pane: self.active,
            moment: view.moment,
            site: view.site.clone(),
        })
    }

    pub(in crate::app) fn satellite_only(&self, pane: usize) -> bool {
        let state = &self.weather_layers.satellite;
        pane == self.active
            && state.isolation.is_some()
            && state.isolation == self.isolation_target()
    }

    pub(super) fn sync_layers_sat(&mut self, ctx: &egui::Context) {
        if !self.satellite_only(self.active) {
            self.weather_layers.satellite.isolation = None;
        }
        let target = self.satellite_target();
        let state = &mut self.weather_layers.satellite;
        let source = target.map(|(source, _)| source);
        if source != state.source {
            // Dropping the Job cancels the transfer, including on toggle-off.
            state.pending = None;
            state.frames.clear();
            state.gap = None;
            state.source = source;
        }
        let Some((source, at)) = target else { return };
        if let Some(pending) = &state.pending {
            if let Some(result) = pending.job.take() {
                state.accept(pending.at, result);
                state.pending = None;
            } else if (pending.at - at).abs() > Duration::minutes(60) {
                state.pending = None;
            } else {
                // Do not starve downloads by canceling on every radar loop step.
                return;
            }
        }
        if state.gap(at)
            || state
                .frame(at)
                .is_some_and(|f| at <= f.checked_through || at - f.end < Duration::minutes(5))
        {
            return;
        }
        let cached: Vec<_> = state.frames.iter().map(|frame| frame.end).collect();
        let http = self.http.clone();
        let job = spawn(self, ctx, async move {
            let Some(scan) = abi::completed_scan(&http, source.satellite, source.band, at).await?
            else {
                return Ok(Lookup::Gap);
            };
            let end = scan.end;
            if cached.contains(&end) {
                return Ok(Lookup::Cached(end));
            }
            let image = scan.fetch(&http).await?;
            let valid = image.valid_time;
            if !in_window(end, valid, at) {
                return Ok(Lookup::Gap);
            }
            let frame = image.into_frame_async(Utc::now()).await?;
            Ok(Lookup::New(Box::new(Frame {
                end,
                valid,
                checked_through: at,
                upload: field_upload_indexed(source.layer(), frame.field()),
                infrared: (source.band == 13).then(|| frame.field().clone()),
            })))
        });
        self.weather_layers.satellite.pending = Some(Pending { at, job });
    }

    pub(in crate::app) fn prepare_layers_sat(
        &mut self,
        pane: usize,
        uploads: &mut Vec<(FL, MrmsUpload)>,
        draws: &mut Vec<(FL, f32)>,
        drops: &mut Vec<FL>,
    ) {
        if pane != self.active {
            return;
        }
        let target = self.satellite_target();
        if self.satellite_only(pane) {
            draws.retain(|(layer, _)| {
                !layer.is_l3_grid()
                    && !matches!(layer, FL::CompareMrms | FL::Mosaic)
                    && layer
                        .descriptor()
                        .is_none_or(|d| d.family != wxdata::field::FieldFamily::Mrms)
            });
        } else {
            self.weather_layers.satellite.isolation = None;
        }
        let opacity = self.layer_prefs().opacity as f32 / 100.;
        let state = &mut self.weather_layers.satellite;
        let Some((source, at)) = target.filter(|(src, _)| state.source == Some(*src)) else {
            if state.uploaded.take().is_some() {
                drops.push(FL::SatelliteBlend);
            }
            return;
        };
        let Some(frame) = state.frame(at) else { return };
        let key = (source, frame.end);
        if state.uploaded != Some(key) {
            uploads.push((FL::SatelliteBlend, frame.upload.clone()));
            state.uploaded = Some(key);
        }
        draws.push((FL::SatelliteBlend, opacity));
    }

    fn satellite_frame(&self) -> Option<&Frame> {
        let (source, at) = self.satellite_target()?;
        let state = &self.weather_layers.satellite;
        if state.source != Some(source) {
            return None;
        }
        state.frame(at)
    }

    pub(in crate::app) fn layer_sat_stamp(&self) -> Option<String> {
        let (source, at) = self.satellite_target()?;
        let text = if let Some(frame) = self.satellite_frame() {
            fmt_clock(frame.valid, self.active_tz(), false)
        } else if self.weather_layers.satellite.gap(at) {
            "Scan unavailable".to_string()
        } else {
            "Loading…".to_string()
        };
        let suffix = if self.satellite_only(self.active) {
            " · Radar hidden"
        } else {
            ""
        };
        Some(format!("GOES {} · {text}{suffix}", LABELS[source.index()]))
    }

    pub(super) fn layers_sat_subtitle(&self) -> String {
        self.layer_sat_stamp().unwrap_or_else(|| {
            if self.layer_sat_on() && self.layer_prefs().opacity > 0 {
                "Waiting for observed radar".into()
            } else {
                format!(
                    "{} · {}% opacity",
                    LABELS[self.satellite_source().index()],
                    self.layer_prefs().opacity
                )
            }
        })
    }

    pub(super) fn layers_sat_detail(&mut self, ui: &mut Ui) {
        if let Some(i) = fs::tabs(ui, &LABELS, self.satellite_source().index()) {
            self.layer_prefs_mut().band = BANDS[i];
        }
        let source = self.satellite_source();
        let name = if source.satellite == Satellite::West {
            "GOES West"
        } else {
            "GOES East"
        };
        let at = self.weather_reference_time();
        let frame = self.satellite_frame();
        let tz = self.active_tz();
        let camera = self.views[self.active].camera;
        let (lon, lat) = world_to_lonlat(camera.center.0, camera.center.1);
        let dark = source.band == 2
            && frame
                .map(|f| f.valid)
                .or(at)
                .is_some_and(|time| crate::astro::is_dark(lat, lon, time));
        fs::card(ui, |ui| {
            ui.label(
                RichText::new(format!("{name}  ·  ABI C{:02}", source.band))
                    .strong()
                    .color(fs::ACCENT),
            );
            let (left, right, hint) = match source.band {
                2 => (
                    "Darker",
                    "Brighter",
                    "Reflected sunlight shows cloud texture in daylight.",
                ),
                9 => (
                    "Colder",
                    "Warmer",
                    "Track mid-level moisture. Use surface dew point for conditions at the ground.",
                ),
                _ => (
                    "Colder",
                    "Warmer",
                    "Bright areas usually mark colder cloud tops. Check radar for precipitation.",
                ),
            };
            fs::caption(ui, hint);
            ramp(ui, source.layer());
            ui.horizontal(|ui| {
                fs::caption(ui, left);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    fs::caption(ui, right)
                });
            });
        });
        if dark {
            ui.colored_label(
                fs::GOLD,
                "Night at map center. Visible imagery may be dark.",
            );
            if ui.button("Switch to infrared").clicked() {
                self.layer_prefs_mut().band = 13;
                return;
            }
        }
        let frame = self.satellite_frame();
        if let Some(at) = at {
            let radar = fmt_clock(at, tz, false);
            let clock = frame
                .map(|f| fmt_clock(f.valid, tz, false))
                .unwrap_or_else(|| {
                    if self.weather_layers.satellite.gap(at) {
                        "No match"
                    } else {
                        "—"
                    }
                    .into()
                });
            fs::metrics(
                ui,
                &[
                    ("Satellite", &clock, fs::ACCENT),
                    ("Radar", &radar, fs::INK),
                ],
            );
            if source.band == 13 && frame.is_none() {
                // Reserve the temperature row so controls stay put during playback.
                ui.label("Brightness temp —");
                fs::caption(ui, "High clouds can appear shifted by the viewing angle.");
            }
            if let Some(grid) = frame.and_then(|f| f.infrared.as_ref()) {
                let pin = self.analysis_pin.filter(|_| self.analysis_grid());
                let [x, y] = pin.unwrap_or([lon, lat]);
                let location = if pin.is_some() { "Pin" } else { "Map center" };
                if let Some(k) = grid.sample_nearest(x, y).filter(|k| k.is_finite()) {
                    let units = self.settings.temp_unit;
                    ui.label(format!(
                        "{location} · Brightness temp {:.1} {}",
                        units.from_c(k - 273.15),
                        units.label()
                    ));
                    fs::caption(ui, "High clouds can appear shifted by the viewing angle.");
                } else {
                    fs::caption(
                        ui,
                        format!("No infrared reading at {}", location.to_lowercase()),
                    );
                }
            }
        } else {
            fs::caption(
                ui,
                "Satellite follows observed radar or MRMS. It pauses on forecast maps.",
            );
        }
        fs::caption(
            ui,
            "Only completed scans within 10 minutes of radar are shown.",
        );
        ui.separator();
        ui.label("Satellite opacity");
        ui.spacing_mut().slider_width = (ui.available_width() - 76.).max(90.);
        ui.add(egui::Slider::new(&mut self.layer_prefs_mut().opacity, 0..=100).suffix("%"))
            .named("Satellite opacity");
        let target = self.isolation_target();
        let mut isolated = self.satellite_only(self.active);
        ui.add_enabled_ui(target.is_some(), |ui| {
            if crate::ui::style::toggle(ui, &mut isolated, "Satellite only").changed() {
                self.weather_layers.satellite.isolation = target.filter(|_| isolated);
            }
        });
    }
}

fn ramp(ui: &mut Ui, layer: FL) {
    let Some(field_ramps::FieldScale::Ramp { stops, .. }) =
        field_ramps::ramp_for(layer).map(|r| r.scale)
    else {
        return;
    };
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.), egui::Sense::hover());
    let mut mesh = egui::Mesh::default();
    for (i, &(t, [r, g, b])) in stops.iter().enumerate() {
        let x = rect.left() + t * rect.width();
        for y in [rect.top(), rect.bottom()] {
            mesh.colored_vertex(egui::pos2(x, y), Color32::from_rgb(r, g, b));
        }
        if i > 0 {
            let n = 2 * i as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n, n - 1, n + 1);
        }
    }
    ui.painter().add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn satellite_underlay_is_outside_primary_products_and_follows_map() {
        assert!(FL::SatelliteBlend.below_radar());
        assert!(!FL::draw_order().any(|l| l == FL::SatelliteBlend));
        assert_eq!(Source::for_map(13, -119., 8.).satellite, Satellite::West);
        assert_eq!(Source::for_map(9, -96., 8.).layer(), FL::GoesMidWaterVapor);
        assert_eq!(Source::for_map(2, -119., 4.).satellite, Satellite::East);
    }

    #[test]
    fn satellite_never_leads_radar_and_expires_in_replay() {
        let at = Utc.with_ymd_and_hms(2026, 12, 15, 18, 0, 0).unwrap();
        assert!(in_window(at, at - Duration::minutes(2), at));
        assert!(!in_window(at + Duration::seconds(1), at, at));
        assert!(!in_window(at, at, at + Duration::minutes(11)));
        assert!(!crate::astro::is_dark(32., -97., at));
        assert!(crate::astro::is_dark(32., -97., at + Duration::hours(9)));
    }
}
