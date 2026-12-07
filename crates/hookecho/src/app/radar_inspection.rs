//! Temporary radar views and measurements anchored to a painted scan.

use super::{HookEchoApp, MapView, RadarUpload, Volume};
use crate::ui::a11y::Named as _;
use crate::view::BinnedKey;
use chrono::{DateTime, Duration as Span, Utc};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Weak};
use std::time::Duration;
use wxdata::level2::{self, CutTime, Moment, Scan};

const BLINK_INTERVAL: Duration = Duration::from_millis(500);
const DETAILS_MOMENTS: [Moment; 3] = [Moment::Reflectivity, Moment::Velocity, Moment::CorrelationCoefficient];
const PATCH_SIDE: usize = 33;
const INSPECTION_REQUEST: &str = "radar_inspection_request";

fn manual_comparison_pressed(input: &egui::InputState) -> bool {
    // A quick tap may have both key events in the same frame.
    input.events.iter().any(|event| matches!(event, egui::Event::Key {
        key: egui::Key::B, pressed: true, repeat: false, modifiers, ..
    } if !modifiers.command && !modifiers.alt && !modifiers.shift))
}

#[derive(Default)]
pub(super) struct RadarInspection {
    compare_held: bool,
    compare_clicked: bool,
    compare_closed: bool,
    compare_blocked: bool,
    peek_held: bool,
    peek: bool,
    blink: Option<Blink>,
    compare_message: Option<&'static str>,
    detail: Option<Inspection>,
    cadence: [VelocityCadence; crate::workspace::MAX_PANES],
}

struct Blink {
    pane: usize,
    station: String,
    original: Weak<Scan>,
    original_product: BinnedKey,
    storm_uv: Option<(f32, f32)>,
    position: Option<DateTime<Utc>>,
    previous: Option<Volume>,
    previous_product: BinnedKey,
    manual: bool,
    previous_visible: bool,
    ready: bool,
    switched_at: wxdata::clock::Instant,
}

impl Blink {
    fn matches(&self, pane: usize, view: &MapView, dealias: bool) -> bool {
        self.pane == pane
            && view.site.as_deref() == Some(self.station.as_str())
            && view.retained_station.is_none()
            && view.show_radar && view.custom_product.is_none()
            && view.timeline.forecast_hour().is_none()
            && (view.timeline.following || view.timeline.selected_time() == self.position)
            && self.original_product == display_key(view, dealias)
            && self.storm_uv == view.storm_motion_uv()
            && view.volume.as_ref().is_some_and(|volume| self.original.ptr_eq(&Arc::downgrade(&volume.scan)))
    }
}

fn display_key(view: &MapView, dealias: bool) -> BinnedKey {
    let dealias = view.moment == Moment::Velocity && view.effective_dealias(dealias)
        && !view.displayed_station().is_some_and(wxdata::tdwr::is_tdwr);
    (view.moment, view.tilt, dealias, view.selected_cut_ms(), view.appearance.precision)
}

fn comparable_cut(
    volume: &Volume, moment: Moment, elevation: f32, time: DateTime<Utc>, nearest: bool,
) -> Option<(usize, CutTime)> {
    let target = time.timestamp_millis();
    volume.cuts.iter().copied()
        .filter(|cut| (cut.elevation_deg - elevation).abs() < 0.15
            && (nearest || cut.ended_at_ms < target)
            && level2::cut_has_moment(&volume.scan, *cut, moment))
        .min_by_key(|cut| (cut.ended_at_ms.abs_diff(target), cut.ended_at_ms > target))
        .and_then(|cut| volume.elevations.iter().position(|angle| (*angle - cut.elevation_deg).abs() < 0.15)
            .map(|tilt| (tilt, cut)))
}

impl RadarInspection {
    pub(in crate::app) fn playback_controls(&mut self, ui: &mut egui::Ui, reduced: bool) {
        ui.horizontal_wrapped(|ui| {
            let compare = ui.button("Compare previous scan").named("Compare previous scan")
                .on_hover_text(if reduced { "Switch between the two scans. Press B or click." }
                    else { "Hold to alternate between scans. Keyboard shortcut: B." });
            if !reduced {
                self.compare_held |= compare.is_pointer_button_down_on();
            }
            self.compare_clicked |= compare.clicked()
                && (reduced || !ui.input(|input| input.pointer.any_released()));
            let peek = ui.button("Radar only").named("Radar only")
                .on_hover_text("Hold to hide other imagery, cameras and analysis. Keyboard shortcut: Shift+B.");
            self.peek_held |= peek.is_pointer_button_down_on();
            if self.blink.as_ref().is_some_and(|blink| blink.manual) {
                self.compare_closed |= ui.button("End scan comparison").clicked();
            }
        });
        if let Some(message) = self.compare_message { ui.weak(message); }
    }

    fn stop_blink(&mut self) -> Option<usize> {
        self.blink.take().map(|blink| blink.pane)
    }

    pub(super) fn observe_velocity(
        &mut self, pane: usize, view: &MapView, scan: &Scan, live: bool, received: DateTime<Utc>,
    ) {
        let Some(cadence) = self.cadence.get_mut(pane) else { return; };
        if !view.timeline.following || view.moment != Moment::Velocity || !view.show_radar
            || view.custom_product.is_some() || view.timeline.forecast_hour().is_some() {
            *cadence = VelocityCadence::default();
            return;
        }
        let Some(station) = view.site.as_deref().filter(|site| wxdata::sites::is_nexrad(site)) else { return; };
        let elevations = level2::elevation_angles(scan);
        let Some(angle) = elevations.get(view.tilt).copied() else { return; };
        let pattern = scan.coverage_pattern();
        let key = CadenceKey {
            station: station.to_owned(), tilt: view.tilt, angle: (angle * 10.0).round() as i32,
            strategy: scan.coverage_pattern_number().number(),
            sails: pattern.sails_cuts(), mrle: pattern.mrle_cuts(), live,
        };
        let cut = level2::moment_cut_end(scan, Moment::Velocity, angle, true);
        cadence.observe(key, cut, received);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CadenceKey {
    station: String,
    tilt: usize,
    angle: i32,
    strategy: u16,
    sails: u8,
    mrle: u8,
    live: bool,
}

#[derive(Default)]
struct VelocityCadence {
    key: Option<CadenceKey>,
    last: Option<(i64, DateTime<Utc>)>,
    intervals: VecDeque<Span>,
}

impl VelocityCadence {
    fn observe(&mut self, key: CadenceKey, cut: Option<i64>, received: DateTime<Utc>) {
        if self.key.as_ref() != Some(&key) {
            *self = Self { key: Some(key), ..Self::default() };
        }
        let Some(cut) = cut else { return; };
        // Retained radials or old cached archive objects are not fresh arrivals.
        if !DateTime::from_timestamp_millis(cut)
            .is_some_and(|at| at <= received + Span::seconds(5) && at > received - Span::minutes(15)) {
            return;
        }
        if let Some((previous, at)) = self.last {
            if cut <= previous { return; }
            let interval = received - at;
            if (Span::seconds(5)..=Span::minutes(15)).contains(&interval) {
                if self.intervals.len() == 5 { self.intervals.pop_front(); }
                self.intervals.push_back(interval);
            } else {
                self.intervals.clear();
            }
        }
        self.last = Some((cut, received));
    }

    fn window(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        if self.intervals.len() < 3 { return None; }
        let (_, last) = self.last?;
        let early = *self.intervals.iter().min()?;
        let late = *self.intervals.iter().max()?;
        Some((last + early - Span::seconds(5), last + late + Span::seconds(5)))
    }
}

impl HookEchoApp {
    pub(super) fn radar_only_active(&self) -> bool { self.radar_inspection.peek }

    pub(super) fn radar_blink_holds(&self, pane: usize) -> bool {
        self.radar_inspection.blink.as_ref().is_some_and(|blink| blink.pane == pane)
    }

    pub(super) fn radar_blink_ready(&self, pane: usize) -> bool {
        self.radar_inspection.blink.as_ref().is_some_and(|blink| blink.ready && blink.pane == pane)
    }

    pub(in crate::app) fn next_velocity_cut_hint(&self, pane: usize, ctx: &egui::Context) -> Option<String> {
        let view = self.views.get(pane)?;
        if !view.timeline.following || view.moment != Moment::Velocity || !view.show_radar
            || view.timeline.forecast_hour().is_some() || self.radar_blink_holds(pane) { return None; }
        let cadence = self.radar_inspection.cadence.get(pane)?;
        let key = cadence.key.as_ref()?;
        if view.site.as_deref() != Some(key.station.as_str()) || view.tilt != key.tilt { return None; }
        let (first, last) = cadence.window()?;
        let now = Utc::now();
        if now > last { return Some("Next velocity cut overdue".into()); }
        ctx.request_repaint_after((last - now).to_std().unwrap_or_default() + Duration::from_millis(50));
        let tz = self.active_tz();
        Some(format!("Next velocity cut expected {}–{}", crate::timefmt::fmt_clock(first, tz, true),
            crate::timefmt::fmt_clock(last, tz, true)))
    }

    fn start_radar_blink(&mut self, manual: bool) -> Result<(), &'static str> {
        let pane = self.active;
        let view = &self.views[pane];
        let station = view.site.as_deref().ok_or("Select a radar station to compare scans")?;
        if !self.station_measurement_is_painted(pane) {
            return Err("Wait for the current radar scan to draw");
        }
        if view.custom_product.is_some() || view.timeline.forecast_hour().is_some()
            || view.retained_station.is_some() {
            return Err("Scan comparison is available for observed radar products");
        }
        let volume = view.volume.as_ref().ok_or("The current radar scan is unavailable")?;
        let current = view.presented_time().ok_or("Wait for the current radar scan to draw")?;
        let original_product = display_key(view, self.settings.dealias_velocity);
        let elevation = *volume.elevations.get(original_product.1).ok_or("This elevation is unavailable")?;
        let mut older_volume = None;
        let previous = if let Some((tilt, cut)) = comparable_cut(volume, view.moment, elevation, current, false) {
            (volume, tilt, cut)
        } else {
            let current_index = view.timeline.frames.iter().position(|frame| view.displays_frame(frame))
                .ok_or("Previous comparable scan unavailable")?;
            let frame = current_index.checked_sub(1).and_then(|index| view.timeline.frames.get(index))
                .ok_or("Previous comparable scan unavailable")?;
            let previous_volume = if let Some(cached) = view.comparable_volume(frame.name()) {
                cached
            } else {
                let scan = self.scan_cache.peek(frame.name()).cloned().ok_or("Previous scan has not loaded")?;
                older_volume.insert(Volume::new(scan, frame.name().to_owned(),
                    frame.date_time().ok_or("Previous scan has no acquisition date")?))
            };
            let (tilt, cut) = comparable_cut(previous_volume, view.moment, elevation, current, false)
                .ok_or("Previous scan has no comparable product and elevation")?;
            (previous_volume, tilt, cut)
        };
        let (previous, tilt, cut) = previous;
        let cut_end = if level2::observation_time_at(&previous.scan, view.moment, tilt, None)
            .is_some_and(|time| time.elevation_number == cut.elevation_number
                && time.newest_radial_ms <= cut.ended_at_ms) { None } else { Some(cut.ended_at_ms) };
        let previous_product = (view.moment, tilt, original_product.2, cut_end, original_product.4);
        self.radar_inspection.blink = Some(Blink {
            pane, station: station.to_owned(), original: Arc::downgrade(&volume.scan),
            original_product, storm_uv: view.storm_motion_uv(), position: view.timeline.selected_time(),
            previous: Some(view.comparison_volume(previous, previous_product)), previous_product,
            manual, previous_visible: false, ready: false, switched_at: wxdata::clock::Instant::now(),
        });
        Ok(())
    }

    pub(super) fn close_radar_comparison_on_escape(&mut self, ctx: &egui::Context) {
        if self.radar_inspection.blink.is_some()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.radar_inspection.compare_closed = true;
        }
    }

    pub(super) fn sync_radar_inspection(&mut self, ctx: &egui::Context) {
        let reduced = self.settings.reduce_motion;
        let keyboard_available = !ctx.egui_wants_keyboard_input();
        let (focused, escape, down, manual, shift) = ctx.input(|input| (
            input.focused && input.viewport().focused.unwrap_or(true),
            input.key_pressed(egui::Key::Escape),
            input.key_down(egui::Key::B) && !input.modifiers.command && !input.modifiers.alt,
            reduced && keyboard_available && manual_comparison_pressed(input),
            input.modifiers.shift,
        ));
        let hotkey = down && keyboard_available;
        let compare_held = std::mem::take(&mut self.radar_inspection.compare_held) || hotkey && !shift;
        let clicked = std::mem::take(&mut self.radar_inspection.compare_clicked) || manual;
        let closed = std::mem::take(&mut self.radar_inspection.compare_closed);
        let radar_available = self.views.get(self.active).is_some_and(|view|
            view.show_radar && view.timeline.forecast_hour().is_none());
        self.radar_inspection.peek = focused && !escape && radar_available
            && (std::mem::take(&mut self.radar_inspection.peek_held) || hotkey && shift);
        if !self.radar_inspection.peek { self.radar_inspection.peek_held = false; }

        for (view, cadence) in self.views.iter().zip(&mut self.radar_inspection.cadence) {
            if !view.timeline.following || view.moment != Moment::Velocity
                || view.timeline.forecast_hour().is_some()
                || cadence.key.as_ref().is_some_and(|key| key.tilt != view.tilt
                    || view.site.as_deref() != Some(key.station.as_str())) {
                *cadence = VelocityCadence::default();
            }
        }

        if focused && !escape && !closed {
            let valid = self.radar_inspection.blink.as_ref().is_none_or(|blink|
                blink.matches(self.active, &self.views[self.active], self.settings.dealias_velocity)
                    && (blink.manual || compare_held && !reduced));
            if valid && (clicked || compare_held && !reduced && !self.radar_inspection.compare_blocked) {
                if let Some(blink) = self.radar_inspection.blink.as_mut() {
                    if clicked && blink.manual && blink.ready { blink.previous_visible = !blink.previous_visible; }
                } else if let Err(message) = self.start_radar_blink(clicked) {
                    self.radar_inspection.compare_message = Some(message);
                    self.radar_inspection.compare_blocked = compare_held;
                }
            }
            if !valid {
                self.stop_radar_blink();
                self.radar_inspection.compare_blocked = compare_held;
            }
        } else {
            self.stop_radar_blink();
            self.radar_inspection.compare_blocked = compare_held;
        }

        let mut prepare_failed = false;
        if let Some(blink) = self.radar_inspection.blink.as_mut() {
            if !blink.ready {
                match blink.previous.as_mut().expect("preview volume is held here outside drawing")
                    .prepare_display(blink.previous_product, &self.spawner, ctx) {
                    Ok(Some(_)) => {
                        blink.ready = true;
                        blink.previous_visible = blink.manual;
                        blink.switched_at = wxdata::clock::Instant::now();
                        self.radar_inspection.compare_message = None;
                    }
                    Ok(None) => self.radar_inspection.compare_message = Some("Preparing the previous scan"),
                    Err(_) => prepare_failed = true,
                }
            }
            if blink.ready && !blink.manual {
                let elapsed = blink.switched_at.elapsed();
                if elapsed >= BLINK_INTERVAL {
                    blink.previous_visible = !blink.previous_visible;
                    blink.switched_at = wxdata::clock::Instant::now();
                }
                ctx.request_repaint_after(BLINK_INTERVAL - blink.switched_at.elapsed().min(BLINK_INTERVAL));
            }
        }
        if prepare_failed {
            self.stop_radar_blink();
            self.radar_inspection.compare_message = Some("Previous scan could not be prepared");
            self.radar_inspection.compare_blocked = compare_held;
        }
        if !compare_held && !clicked && self.radar_inspection.blink.is_none() {
            self.radar_inspection.compare_blocked = false;
        }
        if let Some((pane, location, kind, token)) = ctx.data_mut(|data|
            data.remove_temp::<(usize, [f64; 2], InspectionKind, u64)>(egui::Id::new(INSPECTION_REQUEST))) {
            if self.views.get(pane).is_some() && self.station_measurement_is_painted(pane)
                && self.pane_upload_tokens.get(&pane).copied() == Some(token) {
                self.open_radar_inspection(ctx, pane, location, kind);
            } else {
                self.toast(super::ToastKind::Info, "The selected sweep changed while opening inspection");
            }
        }
        self.show_radar_inspection(ctx);
    }

    fn stop_radar_blink(&mut self) {
        if let Some(view) = self.radar_inspection.stop_blink().and_then(|pane| self.views.get_mut(pane)) {
            view.timeline.clear_station_pacing();
        }
        self.radar_inspection.compare_message = None;
    }

    pub(super) fn pane_radar_with_comparison(
        &mut self, pane: usize, ctx: &egui::Context,
    ) -> (Option<RadarUpload>, bool, Option<DateTime<Utc>>) {
        let Some(blink) = self.radar_inspection.blink.as_mut()
            .filter(|blink| blink.pane == pane && blink.ready && blink.previous_visible)
        else {
            let (mut upload, draw) = self.pane_radar(pane, pane, ctx);
            if self.radar_blink_ready(pane) {
                if let Some(upload) = &mut upload { upload.cache_loop = true; }
            }
            return (upload, draw, None);
        };
        let previous = blink.previous.take().expect("comparison volume");
        let key = blink.previous_product;
        let view = &mut self.views[pane];
        let original = view.volume.replace(previous);
        let original_tilt = std::mem::replace(&mut view.tilt, key.1);
        let original_cut = std::mem::replace(&mut view.cut_selection, key.3.map(|end| (end, key.0, key.1)));
        let following = std::mem::replace(&mut view.timeline.following, false);
        let previous_at = view.displayed_time();
        let (mut upload, draw) = self.pane_radar(pane, pane, ctx);
        if let Some(upload) = &mut upload { upload.cache_loop = true; }
        let view = &mut self.views[pane];
        self.radar_inspection.blink.as_mut().expect("comparison is still active").previous =
            std::mem::replace(&mut view.volume, original);
        view.tilt = original_tilt;
        view.cut_selection = original_cut;
        view.timeline.following = following;
        (upload, draw, previous_at)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InspectionKind {
    #[default]
    Debris,
    Rotation,
}

impl InspectionKind {
    fn title(self) -> &'static str {
        match self {
            Self::Debris => "Debris inspection",
            Self::Rotation => "Rotation by altitude",
        }
    }
}

struct Inspection {
    pane: usize,
    station: String,
    at: DateTime<Utc>,
    kind: InspectionKind,
    product: usize,
    result: mpsc::Receiver<anyhow::Result<InspectionBody>>,
    abort: futures_util::future::AbortHandle,
    body: Option<anyhow::Result<InspectionBody>>,
    textures: Vec<Option<egui::TextureHandle>>,
}

impl Drop for Inspection {
    fn drop(&mut self) { self.abort.abort(); }
}

enum InspectionBody {
    Debris(Vec<Patch>),
    Rotation(Vec<RotationRow>),
}

struct Patch {
    moment: Moment,
    content: PatchContent,
}

enum PatchContent {
    Unmatched,
    TimeMismatch(DateTime<Utc>),
    Unavailable,
    Picture(egui::ColorImage, DateTime<Utc>, f32, Option<level2::GateSample>),
}

#[derive(Clone, Copy)]
struct RotationRow {
    cut_at: DateTime<Utc>,
    observed_at: Option<DateTime<Utc>>,
    elevation: f32,
    height_ft: f64,
    inbound: Option<f32>,
    outbound: Option<f32>,
    measured: usize,
    folded: usize,
}

impl HookEchoApp {
    pub(super) fn radar_inspection_controls(&self, ui: &mut egui::Ui, pane: usize, location: [f64; 2]) {
        let available = self.views.get(pane).is_some_and(|view| view.show_radar
            && view.custom_product.is_none() && view.timeline.forecast_hour().is_none()
            && view.retained_station.is_none() && self.station_measurement_is_painted(pane));
        ui.horizontal_wrapped(|ui| {
            for kind in [InspectionKind::Debris, InspectionKind::Rotation] {
                if ui.add_enabled(available, egui::Button::new(kind.title())).named(kind.title())
                    .on_disabled_hover_text("Available once an observed radar sweep has drawn")
                    .clicked() {
                    let token = self.pane_upload_tokens.get(&pane).copied().unwrap_or_default();
                    ui.data_mut(|data| data.insert_temp(egui::Id::new(INSPECTION_REQUEST), (pane, location, kind, token)));
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    fn open_radar_inspection(&mut self, ctx: &egui::Context, pane: usize, location: [f64; 2], kind: InspectionKind) {
        let view = &self.views[pane];
        let Some(station) = view.site.clone() else { return; };
        let Some(at) = view.presented_time() else { return; };
        let Some(volume) = &view.volume else { return; };
        let Some(elevation) = volume.elevations.get(view.tilt).copied() else { return; };
        let scan = Arc::clone(&volume.scan);
        let (tx, result) = mpsc::channel();
        let repaint = ctx.clone();
        let abort = match kind {
            InspectionKind::Debris => {
                let object = volume.name.clone();
                let precision = view.appearance.precision;
                let choices = DETAILS_MOMENTS.map(|moment| {
                    let selection = comparable_cut(volume, moment, elevation, at, true).and_then(|(tilt, cut)| {
                        let time = level2::observation_time_at(&scan, moment, tilt, Some(cut.ended_at_ms))
                            .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))?;
                        Some((tilt, cut, time))
                    });
                    let cached = selection.and_then(|(tilt, cut, _)| {
                        volume.shared_cached_sweep((moment, tilt, false, Some(cut.ended_at_ms), precision))
                            .or_else(|| (view.moment == moment && view.tilt == tilt
                                && view.selected_cut_ms().is_none() && time_matches_cut(&scan, moment, tilt, cut))
                                .then(|| volume.shared_cached_sweep((moment, tilt, false, None, precision)))
                                .flatten())
                    });
                    let palette = view.appearance.table(&self.palettes, moment, self.settings.theme).clone();
                    (moment, selection, cached, palette)
                });
                self.spawner.spawn_abortable(async move {
                    let mut patches = Vec::with_capacity(3);
                    for (moment, selection, cached, palette) in choices {
                        let content = match selection {
                            None => PatchContent::Unmatched,
                            Some((_, _, time)) if (time - at).abs() > Span::minutes(2) => PatchContent::TimeMismatch(time),
                            Some((tilt, cut, time)) => {
                                let sweep = match cached {
                                    Some(sweep) => Ok(sweep),
                                    None => level2::prepare_display(Arc::clone(&scan), moment, tilt, false,
                                        Some(cut.ended_at_ms), precision, object.clone()).await.map(Arc::new),
                                };
                                if let Ok(sweep) = sweep {
                                    let center = sweep.sample_at(location[0], location[1]);
                                    let picture = wxdata::task::blocking(move || patch_image(&sweep, &palette, location)).await;
                                    picture.map_or(PatchContent::Unavailable, |image|
                                        PatchContent::Picture(image, time, cut.elevation_deg, center))
                                } else {
                                    PatchContent::Unavailable
                                }
                            }
                        };
                        patches.push(Patch { moment, content });
                        wxdata::task::yield_now().await;
                    }
                    let _ = tx.send(Ok(InspectionBody::Debris(patches)));
                    repaint.request_repaint();
                })
            }
            InspectionKind::Rotation => self.spawner.spawn_abortable(async move {
                let rows = wxdata::task::blocking(move || rotation_rows(&scan, location)).await
                    .map(InspectionBody::Rotation);
                let _ = tx.send(rows);
                repaint.request_repaint();
            }),
        };
        self.radar_inspection.detail = Some(Inspection { pane, station, at, kind, product: 0,
            result, abort, body: None, textures: Vec::new() });
        ctx.request_repaint();
    }

    fn show_radar_inspection(&mut self, ctx: &egui::Context) {
        let Some(detail) = self.radar_inspection.detail.as_mut() else { return; };
        if self.views.get(detail.pane).is_none_or(|view| view.site.as_deref() != Some(detail.station.as_str())) {
            self.radar_inspection.detail = None;
            return;
        }
        if self.radar_inspection.peek { return; }
        if detail.body.is_none() {
            match detail.result.try_recv() {
                Ok(result) => {
                    if let Ok(InspectionBody::Debris(patches)) = &result {
                        detail.textures = patches.iter().map(|patch| {
                            if let PatchContent::Picture(image, ..) = &patch.content {
                                Some(ctx.load_texture(patch.moment.short_name(), image.clone(), egui::TextureOptions::NEAREST))
                            } else { None }
                        }).collect();
                    }
                    detail.body = Some(result);
                }
                Err(mpsc::TryRecvError::Disconnected) =>
                    detail.body = Some(Err(anyhow::anyhow!("The selected sweep could not be prepared"))),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let narrow = self.chrome_rect.width() < 560.0;
        let mut open = true;
        let site = wxdata::sites::site_by_id(&detail.station);
        let antenna_m = site.map(|site| f64::from(site.elevation_meters) + wxdata::towers::tower_m(site.id));
        let response = egui::Window::new(detail.kind.title()).open(&mut open)
            .id(egui::Id::new("radar_inspection_window"))
            .constrain_to(self.chrome_rect).resizable(false).show(ctx, |ui| {
                ui.weak(format!("{} · selected scan {}", detail.station, detail.at.format("%b %d %H:%M:%S UTC")));
                match detail.body.as_ref() {
                    None => { ui.spinner(); ui.weak("Preparing selected radar scan"); }
                    Some(Err(error)) => { ui.label(error.to_string()); }
                    Some(Ok(InspectionBody::Debris(patches))) => {
                        if narrow {
                            ui.horizontal_wrapped(|ui| {
                                for (index, patch) in patches.iter().enumerate() {
                                    ui.selectable_value(&mut detail.product, index, patch.moment.short_name());
                                }
                            });
                        }
                        ui.horizontal_top(|ui| {
                            for (index, patch) in patches.iter().enumerate().filter(|(i, _)| !narrow || *i == detail.product) {
                                ui.vertical(|ui| {
                                    ui.set_width(144.0);
                                    show_patch(ui, patch, detail.textures[index].as_ref(), narrow);
                                });
                            }
                        });
                        ui.weak("The cross marks the same storm location in each view.");
                    }
                    Some(Ok(InspectionBody::Rotation(rows))) => {
                        ui.weak("Base radial velocity in a 4 km square around the selected location");
                        ui.weak("Each row is a separate radar cut. Gaps have no measured velocity.");
                        if rows.is_empty() { ui.label("Velocity cuts unavailable for this volume"); }
                        egui::ScrollArea::vertical().max_height((self.chrome_rect.height() - 110.0).max(100.0))
                            .show(ui, |ui| {
                                for row in rows {
                                    ui.label(format!("{:.2}° · {}", row.elevation,
                                        self.settings.beam_height_label(row.height_ft, antenna_m)));
                                    ui.weak(row.observed_at.map_or_else(|| format!("Cut {} · velocity acquisition unavailable",
                                        row.cut_at.format("%H:%M:%S UTC")), |at| format!("Velocity acquired {}",
                                        at.format("%H:%M:%S UTC"))));
                                    if row.measured == 0 && row.folded == 0 {
                                        ui.weak("Gap · no sampled velocity");
                                    } else {
                                        ui.weak(format!("Inbound {} · Outbound {} · {} folded",
                                            direction_value(row.inbound), direction_value(row.outbound), row.folded));
                                        if let Some((inbound, outbound)) = row.inbound.zip(row.outbound) {
                                            ui.weak(format!("Sampled velocity difference {:.1} m/s", outbound - inbound));
                                        }
                                    }
                                    ui.separator();
                                }
                            });
                    }
                }
            });
        if let Some(response) = response { self.mobile_occlusion.push(response.response.rect); }
        if !open { self.radar_inspection.detail = None; }
    }
}

fn time_matches_cut(scan: &Scan, moment: Moment, tilt: usize, cut: CutTime) -> bool {
    level2::observation_time_at(scan, moment, tilt, None).is_some_and(|time|
        time.elevation_number == cut.elevation_number && time.newest_radial_ms <= cut.ended_at_ms)
}

fn patch_point(center: [f64; 2], east_km: f64, north_km: f64) -> [f64; 2] {
    crate::geo::destination_point(center, east_km.atan2(north_km).to_degrees(), east_km.hypot(north_km))
}

fn patch_image(sweep: &level2::BinnedSweep, palette: &crate::colormap::ColorTable, location: [f64; 2]) -> egui::ColorImage {
    let mut pixels = Vec::with_capacity(PATCH_SIDE * PATCH_SIDE);
    let middle = (PATCH_SIDE / 2) as f64;
    for y in 0..PATCH_SIDE {
        for x in 0..PATCH_SIDE {
            let [lon, lat] = patch_point(location, (x as f64 - middle) / 2.0, (middle - y as f64) / 2.0);
            let color = match sweep.sample_at(lon, lat) {
                Some(sample) if sample.folded => egui::Color32::from_rgb(palette.rf[0], palette.rf[1], palette.rf[2]),
                Some(sample) => sample.value.and_then(|value| palette.sample(value)).map_or(
                    egui::Color32::from_gray(24), |[r, g, b, a]| egui::Color32::from_rgba_unmultiplied(r, g, b, a)),
                None => egui::Color32::from_gray(41),
            };
            pixels.push(color);
        }
    }
    egui::ColorImage::new([PATCH_SIDE; 2], pixels)
}

fn show_patch(ui: &mut egui::Ui, patch: &Patch, texture: Option<&egui::TextureHandle>, narrow: bool) {
    ui.strong(crate::products::info(patch.moment).name);
    match &patch.content {
        PatchContent::Unmatched => { ui.weak("No matching sweep"); }
        PatchContent::TimeMismatch(at) => {
            ui.weak(format!("{} · over 2 min from selected scan", at.format("%H:%M:%S UTC")));
        }
        PatchContent::Unavailable => { ui.weak("Could not prepare sweep"); }
        PatchContent::Picture(_, time, elevation, center) => {
            ui.weak(format!("{} · {:.2}°", time.format("%H:%M:%S UTC"), elevation));
            if let Some(texture) = texture {
                let side = if narrow { 168.0 } else { 136.0 };
                let picture = ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(side, side)));
                let at = picture.rect.center();
                for delta in [egui::vec2(3.0, 0.0), egui::vec2(0.0, 3.0)] {
                    ui.painter().line_segment([at - delta, at + delta], egui::Stroke::new(1.0, egui::Color32::WHITE));
                }
            }
            let center = center.map_or_else(|| "No gate coverage".into(), |sample| {
                if sample.folded { "Range folded".into() }
                else { sample.value.map_or_else(|| "Below detection threshold".into(),
                    |value| format!("{value:.2} {}", patch.moment.units())) }
            });
            ui.weak(center);
        }
    }
}

fn direction_value(value: Option<f32>) -> String {
    value.map_or_else(|| "—".into(), |value| format!("{:.1} m/s", value.abs()))
}

fn rotation_rows(scan: &Scan, location: [f64; 2]) -> Vec<RotationRow> {
    let Some(site) = scan.site() else { return Vec::new(); };
    let station = [f64::from(site.longitude()), f64::from(site.latitude())];
    let (distance_km, _) = crate::geo::great_circle(station, location);
    let elevations = level2::elevation_angles(scan);
    let mut rows: Vec<_> = level2::cut_chronology(scan).into_iter().filter_map(|cut| {
        let tilt = elevations.iter().position(|angle| (*angle - cut.elevation_deg).abs() < 0.15)?;
        let available = level2::cut_has_moment(scan, cut, Moment::Velocity);
        let cut_at = DateTime::from_timestamp_millis(cut.ended_at_ms)?;
        let observed_at = level2::observation_time_at(scan, Moment::Velocity, tilt, Some(cut.ended_at_ms))
            .filter(|time| available && time.elevation_number == cut.elevation_number)
            .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms));
        let angle = f64::from(cut.elevation_deg);
        let slant_km = wxdata::xsection::slant_from_ground_km(distance_km, angle);
        let mut row = RotationRow { cut_at, observed_at, elevation: cut.elevation_deg,
            height_ft: wxdata::xsection::beam_height_km(slant_km, angle) * 3280.84,
            inbound: None, outbound: None, measured: 0, folded: 0 };
        let sampler = observed_at.and_then(|_| level2::native_gate_sampler(scan, Moment::Velocity, tilt, Some(cut.ended_at_ms)));
        if let Some(sample) = sampler {
            for east in [-2.0, 0.0, 2.0] {
                for north in [-2.0, 0.0, 2.0] {
                    let [lon, lat] = patch_point(location, east, north);
                    let Some(gate) = sample(lon, lat) else { continue; };
                    if gate.folded { row.folded += 1; }
                    if let Some(value) = gate.value {
                        row.measured += 1;
                        if value < 0.0 { row.inbound = Some(row.inbound.map_or(value, |old| old.min(value))); }
                        if value > 0.0 { row.outbound = Some(row.outbound.map_or(value, |old| old.max(value))); }
                    }
                }
            }
        }
        Some(row)
    }).collect();
    rows.sort_by(|a, b| a.height_ft.total_cmp(&b.height_ft).then_with(|| a.cut_at.cmp(&b.cut_at)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_tap_registers_when_pressed_and_released_in_one_frame() {
        let ctx = egui::Context::default();
        let events = [true, false].map(|pressed| egui::Event::Key {
            key: egui::Key::B,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run_ui(egui::RawInput { events: events.to_vec(), ..Default::default() }, |ui| {
            ui.input(|input| {
                assert!(!input.key_down(egui::Key::B));
                assert!(manual_comparison_pressed(input));
            });
        });
    }

    #[test]
    fn previous_comparable_cut_skips_other_elevations_and_never_selects_the_current_cut() {
        use nexrad_model::data::{MomentData, Radial, RadialStatus, Sweep};

        let fixture = level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec())
            .unwrap();
        let sweep = |number, angle, at| {
            let reflectivity = MomentData::from_fixed_point(1, 0, 250, 8, 2.0, 66.0, vec![106]);
            Sweep::new(number, vec![Radial::new(
                at, 0, 0.0, 1.0, RadialStatus::ElevationEnd, number, angle,
                Some(reflectivity), None, None, None, None, None, None,
            )])
        };
        let at = DateTime::from_timestamp_millis(30_000).unwrap();
        let volume = Volume::new(Arc::new(Scan::new(fixture.coverage_pattern().clone(), vec![
            sweep(1, 0.5, 10_000), sweep(2, 1.5, 20_000), sweep(3, 0.5, 30_000),
        ])), "KDMX-fixture".into(), at);
        assert_eq!(comparable_cut(&volume, Moment::Reflectivity, 0.5, at, false)
            .map(|(_, cut)| cut.ended_at_ms), Some(10_000));
        assert_eq!(comparable_cut(&volume, Moment::Reflectivity, 0.5, at, true)
            .map(|(_, cut)| cut.ended_at_ms), Some(30_000));
        assert!(comparable_cut(&volume, Moment::Velocity, 0.5, at, true).is_none());
    }

    #[test]
    fn rotation_rows_report_the_actual_velocity_time_and_keep_a_missing_tilt() {
        use nexrad_model::data::{MomentData, Radial, RadialStatus, Sweep};

        let fixture = level2::decode_volume(include_bytes!("../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec())
            .unwrap();
        let refl = MomentData::from_fixed_point(64, 0, 1000, 8, 2.0, 66.0, vec![126; 64]);
        let velocity = MomentData::from_fixed_point(64, 0, 1000, 8, 2.0, 129.0, vec![149; 64]);
        let sweeps = vec![
            Sweep::new(1, vec![Radial::new(10_000, 0, 0.0, 1.0, RadialStatus::ElevationEnd, 1, 0.5,
                Some(refl.clone()), Some(velocity), None, None, None, None, None)]),
            Sweep::new(2, vec![Radial::new(20_000, 0, 0.0, 1.0, RadialStatus::ElevationEnd, 2, 1.5,
                Some(refl), None, None, None, None, None, None)]),
        ];
        let site = nexrad_model::meta::Site::new(*b"KTLX", 35.0, -97.0, 380, 0);
        let scan = Scan::with_site(site, fixture.coverage_pattern().clone(), sweeps);
        let rows = rotation_rows(&scan, crate::geo::destination_point([-97.0, 35.0], 0.0, 30.0));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].observed_at.unwrap().timestamp_millis(), 10_000);
        assert_eq!(rows[0].outbound, Some(10.0));
        assert!(rows[1].height_ft > rows[0].height_ft);
        assert_eq!(rows[1].cut_at.timestamp_millis(), 20_000);
        assert!(rows[1].observed_at.is_none() && rows[1].measured == 0);
    }

    #[test]
    fn velocity_cadence_requires_three_intervals_and_resets_on_strategy_change() {
        let mut cadence = VelocityCadence::default();
        let zero = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let key = CadenceKey { station: "KFWS".into(), tilt: 0, angle: 5, strategy: 212,
            sails: 1, mrle: 0, live: true };
        let record = |model: &mut VelocityCadence, key: CadenceKey, seconds| {
            let received = zero + Span::seconds(seconds);
            model.observe(key, Some((received - Span::seconds(4)).timestamp_millis()), received);
        };
        for seconds in [0, 84, 170] { record(&mut cadence, key.clone(), seconds); }
        assert!(cadence.window().is_none());
        record(&mut cadence, key.clone(), 250);
        assert_eq!(cadence.window(), Some((zero + Span::seconds(325), zero + Span::seconds(341))));
        let previous_cut = cadence.last.unwrap().0;
        cadence.observe(key.clone(), Some(previous_cut), zero + Span::seconds(254));
        assert_eq!(cadence.last.unwrap().1, zero + Span::seconds(250));
        record(&mut cadence, CadenceKey { sails: 2, ..key }, 340);
        assert!(cadence.window().is_none());
    }
}
