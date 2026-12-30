use super::{HookEchoApp, MapTool, MapView, ShownKey, ToastKind};
use crate::render::mercator::{lonlat_to_world, Camera};
use chrono::{DateTime, Utc};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Weak};
use wxdata::level2::{self, BinnedSweep, GateSample, Moment, Scan};

#[derive(Default)]
pub(super) struct VelocityPins {
    points: [Option<VelocityPin>; 2],
    pick: Option<(usize, PinScope)>,
    history: PinHistory,
}

struct VelocityPin {
    scope: PinScope,
    location: [f64; 2],
}

struct PinScope {
    pane: usize,
    station: String,
    tilt: usize,
    elevation: f32,
}

impl PinScope {
    fn matches(&self, pane: usize, view: &MapView) -> bool {
        self.pane == pane
            && view.site.as_deref() == Some(&self.station)
            && self.tilt == view.tilt
            && velocity_selected(view)
            && !view.product_unavailable()
            && view
                .volume
                .as_ref()
                .and_then(|volume| volume.elevations.get(view.tilt))
                .is_some_and(|elevation| (self.elevation - elevation).abs() < 0.15)
    }
}

#[derive(Default)]
struct PinHistory {
    scope: Option<HistoryScope>,
    job: Option<HistoryJob>,
    cached: VecDeque<(Weak<Scan>, HistorySample)>,
    visible: Vec<HistorySample>,
}

#[derive(Clone, PartialEq)]
struct HistoryScope {
    pane: usize,
    station: String,
    elevation: f32,
    positions: [[f64; 2]; 2],
    motion: Option<(f32, f32)>,
    dealias: bool,
    precision: bool,
}

struct HistoryJob {
    scan: Weak<Scan>,
    result: mpsc::Receiver<HistorySample>,
    abort: futures_util::future::AbortHandle,
}

#[derive(Clone, Copy)]
struct HistorySample {
    time: DateTime<Utc>,
    values: [Option<f32>; 2],
}

impl PinHistory {
    fn reset(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort.abort();
        }
        *self = Self::default();
    }
}

const HISTORY_SCANS: usize = 6;

const PIN_NAMES: [&str; 2] = ["A", "B"];

fn velocity_selected(view: &MapView) -> bool {
    view.show_radar
        && view.site.is_some()
        && view.moment == Moment::Velocity
        && view.custom_product.is_none()
        && view.timeline.forecast_hour().is_none()
}

impl HookEchoApp {
    pub(super) fn velocity_pin_pick_pending(&self) -> bool {
        self.velocity_pins.pick.is_some()
    }

    pub(super) fn cancel_velocity_pin_pick(&mut self) {
        self.velocity_pins.pick = None;
    }

    pub(super) fn sync_velocity_pin_pick(&mut self) {
        if self.velocity_pins.pick.as_ref().is_some_and(|(_, scope)| {
            self.tool != MapTool::Interrogate
                || scope.pane != self.active
                || !self
                    .views
                    .get(scope.pane)
                    .is_some_and(|view| scope.matches(scope.pane, view))
        }) {
            self.cancel_velocity_pin_pick();
        }
    }

    pub(super) fn handle_velocity_pin_click(&mut self, pane: usize, location: [f64; 2]) -> bool {
        let Some((slot, scope)) = self.velocity_pins.pick.take() else {
            return false;
        };
        if !scope.matches(pane, &self.views[pane]) {
            return false;
        }
        self.velocity_pins.points[slot] = Some(VelocityPin { scope, location });
        self.velocity_pins.history.reset();
        true
    }

    // Work from the acknowledged key, including the cut and velocity processing used by the GPU.
    fn velocity_pin_sweep(&self, pane: usize) -> Option<(&BinnedSweep, &ShownKey)> {
        let view = &self.views[pane];
        let station = view.site.as_deref()?;
        if !velocity_selected(view)
            || view.displayed_station() != Some(station)
            || !self.station_measurement_is_painted(pane)
        {
            return None;
        }
        let shown = self.pane_shown.get(&pane)?;
        let volume = view.volume.as_ref()?;
        let sweep = volume.cached_display_sweep((shown.1, shown.2, shown.6, shown.8, shown.10))?;
        Some((sweep, shown))
    }

    fn velocity_pin_pair(&self, pane: usize) -> Option<[[f64; 2]; 2]> {
        let view = &self.views[pane];
        let [Some(a), Some(b)] = &self.velocity_pins.points else {
            return None;
        };
        (a.scope.matches(pane, view) && b.scope.matches(pane, view))
            .then_some([a.location, b.location])
    }

    pub(super) fn sync_velocity_pin_history(&mut self, ctx: &egui::Context) {
        let pane = self.active;
        let Some(positions) = self.velocity_pin_pair(pane) else {
            self.velocity_pins.history.reset();
            return;
        };
        let Some((sweep, key)) = self.velocity_pin_sweep(pane) else {
            self.velocity_pins.history.visible.clear();
            return;
        };
        let view = &self.views[pane];
        let Some(station) = view.site.clone() else {
            return;
        };
        let Some(time) = view.presented_time() else {
            return;
        };
        let motion = velocity_motion(key);
        let scope = HistoryScope {
            pane,
            station,
            elevation: sweep.elevation_deg,
            positions,
            motion,
            dealias: key.6,
            precision: key.10,
        };
        let current = HistorySample {
            time,
            values: sweep_pair(sweep, positions).map(|gate| velocity_value(gate, motion)),
        };
        let preceding = view
            .timeline
            .frames
            .iter()
            .position(|id| view.displays_frame(id))
            .map_or(&[][..], |index| &view.timeline.frames[..index]);
        let history = &mut self.velocity_pins.history;
        if history.scope.as_ref() != Some(&scope) {
            history.reset();
            history.scope = Some(scope.clone());
        }
        if let Some(job) = history.job.take() {
            match job.result.try_recv() {
                Ok(sample) => {
                    if history.cached.len() >= 2 * HISTORY_SCANS {
                        history.cached.pop_front();
                    }
                    history.cached.push_back((job.scan, sample));
                }
                Err(mpsc::TryRecvError::Empty) => history.job = Some(job),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        history.cached.retain(|(scan, _)| scan.strong_count() != 0);
        history.visible.clear();
        let mut wanted = None;
        for (id, time, scan) in preceding
            .iter()
            .rev()
            .filter_map(|id| {
                if id.site() != Some(scope.station.as_str()) || id.name().ends_with("_LIVE") {
                    return None;
                }
                let stamp = id.date_time().filter(|stamp| *stamp <= time)?;
                let scan = view
                    .recent_scan(id.name())
                    .or_else(|| self.scan_cache.peek(id.name()).cloned())?;
                Some((id, stamp, scan))
            })
            .take(HISTORY_SCANS - 1)
        {
            let reference = Arc::downgrade(&scan);
            let sample = view
                .recent_velocity_sweep(
                    id.name(),
                    &scan,
                    scope.elevation,
                    scope.dealias,
                    scope.precision,
                )
                .map(|(sweep, time)| HistorySample {
                    time,
                    values: sweep_pair(sweep, positions).map(|gate| velocity_value(gate, motion)),
                })
                .or_else(|| {
                    history
                        .cached
                        .iter()
                        .find(|(cached, _)| cached.ptr_eq(&reference))
                        .map(|(_, sample)| *sample)
                });
            // Corrected cuts share the decoder's continuity reference. Use only a correction
            // prepared for an actual display, so looking at history cannot change later corrections.
            if !self.gesture_live
                && !scope.dealias
                && sample.is_none()
                && wanted.is_none()
                && history.job.is_none()
            {
                wanted = Some((id.name().to_owned(), time, scan));
            }
            history.visible.push(sample.unwrap_or(HistorySample {
                time,
                values: [None; 2],
            }));
        }
        history.visible.reverse();
        history.visible.push(current);
        if let Some((name, time, scan)) = wanted {
            let (tx, result) = mpsc::channel();
            let reference = Arc::downgrade(&scan);
            let ctx = ctx.clone();
            let abort = self.spawner.spawn_abortable(async move {
                let sample = sample_history_sweep(&scope, scan, name, time).await;
                let _ = tx.send(sample);
                ctx.request_repaint();
            });
            history.job = Some(HistoryJob {
                scan: reference,
                result,
                abort,
            });
        }
    }

    pub(super) fn velocity_pin_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let pane = self.active;
        let view = &self.views[pane];
        let valid = velocity_selected(view);
        if !valid && self.velocity_pins.points.iter().all(Option::is_none) {
            return false;
        }
        let scope = self.velocity_pin_sweep(pane).and_then(|_| {
            Some(PinScope {
                pane,
                station: view.site.clone()?,
                tilt: view.tilt,
                elevation: *view.volume.as_ref()?.elevations.get(view.tilt)?,
            })
        });
        let mut picked = None;
        let height = if super::chrome::compact(ui.ctx()) {
            44.0
        } else {
            0.0
        };
        let button = |label: String| egui::Button::new(label).min_size(egui::vec2(0.0, height));
        ui.horizontal_wrapped(|ui| {
            ui.label("Velocity pins");
            for (slot, name) in PIN_NAMES.into_iter().enumerate() {
                let exists = self.velocity_pins.points[slot].is_some();
                let label = if exists {
                    format!("Replace {name}")
                } else {
                    format!("Pin {name}")
                };
                if ui.add_enabled(scope.is_some(), button(label)).clicked() {
                    picked = Some(slot);
                }
                if exists && ui.add(button(format!("Clear {name}"))).clicked() {
                    self.velocity_pins.points[slot] = None;
                    self.velocity_pins.history.reset();
                    if self
                        .velocity_pins
                        .pick
                        .as_ref()
                        .is_some_and(|(pending, _)| *pending == slot)
                    {
                        self.cancel_velocity_pin_pick();
                    }
                }
            }
            if self.velocity_pin_pick_pending()
                && ui.add(button("Cancel pin placement".into())).clicked()
            {
                self.cancel_velocity_pin_pick();
            }
        });
        if scope.is_none() && valid {
            ui.weak("Waiting for a displayed velocity scan");
        }
        if self.velocity_pin_pair(pane).is_some() {
            let (factor, units) = super::display_units(Moment::Velocity, &self.settings);
            let samples = &self.velocity_pins.history.visible;
            // Use the acknowledged displayed sweep, even while history is loading.
            if let Some((points,(sweep,key))) = self.velocity_pin_pair(pane).zip(self.velocity_pin_sweep(pane)) {
                let gates = sweep_pair(sweep, points);
                let values = gates.map(|g| velocity_value(g, velocity_motion(key)));
                let metric = self.metric_in(pane);
                let separation = crate::geo::great_circle(points[0],points[1]).0;
                ui.weak(format!("Pins {} apart · {}",
                    crate::geo::fmt_distance(separation, metric, 2),
                    if key.5.is_some() { "Storm relative" } else { "Base velocity" }));
                for i in 0..2 {
                    let speed = values[i].map_or_else(|| "Unavailable".into(), |v|
                        format!("{:.1} {units} {}",v.abs()*factor,if v<0. {"inbound"} else if v>0. {"outbound"} else {""}));
                    let height = self.beam_coverage(pane,points[i]).map_or_else(String::new, |beam|
                        if metric {format!(" · {:.2} km",beam.center_km_agl)}
                        else {format!(" · {:.0} ft",beam.center_km_agl*3280.84)});
                    ui.label(format!("{}  {speed}{height}", PIN_NAMES[i]));
                }
                ui.weak("Estimated beam centers above radar");
                if let Some(delta) = pair_delta(values) {
                    ui.strong(format!("Velocity difference {:.1} {units}", delta*factor));
                    if let Some(rot) = pair_rotation(values) {
                        ui.label(format!("Vrot estimate {:.1} {units}",rot*factor));
                        ui.weak("Half the difference for opposing velocities. Verify the pair spans one circulation.");
                    }
                } else { ui.weak("Velocity difference unavailable"); }
            } else { ui.weak("Waiting for the displayed velocity scan"); }
            if samples.len() > 1 {
                let tz = self.settings.tz_for(self.views[pane].site.as_deref());
                draw_velocity_history(ui, samples, factor, units, tz);
                if self
                    .velocity_pins
                    .history
                    .scope
                    .as_ref()
                    .is_some_and(|scope| scope.dealias)
                    && samples
                        .iter()
                        .filter(|sample| sample.values.iter().any(Option::is_some))
                        .count()
                        < 2
                {
                    ui.weak("Corrected trend fills as matching cuts are displayed");
                }
            } else {
                ui.weak("Trend needs more cached scans at this tilt");
            }
        }
        let Some(pick) = picked.zip(scope) else {
            return false;
        };
        self.storm_inspector.cancel_pick();
        self.tool = MapTool::Interrogate;
        let name = PIN_NAMES[pick.0];
        self.velocity_pins.pick = Some(pick);
        self.toast(
            ToastKind::Info,
            format!("Choose a map point for velocity pin {name}"),
        );
        true
    }

    pub(super) fn paint_velocity_pins(
        &self,
        pane: usize,
        camera: Camera,
        rect: egui::Rect,
        painter: &egui::Painter,
    ) {
        let view = &self.views[pane];
        let pins = self
            .velocity_pins
            .points
            .iter()
            .enumerate()
            .filter_map(|(slot, pin)| {
                pin.as_ref()
                    .filter(|pin| pin.scope.matches(pane, view))
                    .map(|pin| (slot, pin))
            });
        let mut pins = pins.peekable();
        if pins.peek().is_none() {
            return;
        }
        let Some((sweep, shown)) = self.velocity_pin_sweep(pane) else {
            return;
        };
        let motion = velocity_motion(shown);
        let units = super::display_units(Moment::Velocity, &self.settings);
        let difference = self
            .velocity_pin_pair(pane)
            .and_then(|positions| velocity_difference(sweep_pair(sweep, positions), motion));
        let text_color = egui::Color32::WHITE;
        let accent = crate::theme::accent(self.settings.theme);
        for (slot, pin) in pins {
            let [lon, lat] = pin.location;
            let (x, y) =
                camera.world_to_screen(lonlat_to_world(lon, lat), (rect.width(), rect.height()));
            let point = rect.min + egui::vec2(x, y);
            if !rect.contains(point) {
                continue;
            }
            let reading = velocity_reading(sweep.sample_at(lon, lat), motion, units);
            let mut text = format!("{} · {reading}", PIN_NAMES[slot]);
            if let Some(value) = difference.filter(|_| slot == 1) {
                text.push_str(&format!(" · Δ velocity {:.1} {}", value * units.0, units.1));
            }
            let galley = painter.layout(
                text,
                egui::FontId::proportional(12.0),
                text_color,
                (rect.width() - 16.0).max(25.0),
            );
            let size = galley.size() + egui::vec2(12.0, 6.0);
            let top = if slot == 0 {
                point.y - size.y - 7.0
            } else {
                point.y + 7.0
            };
            let label = egui::pos2(
                (point.x + 7.0).max(rect.left()).min(rect.right() - size.x),
                top.max(rect.top()).min(rect.bottom() - size.y),
            );
            painter.circle_filled(point, 5.0, egui::Color32::BLACK);
            painter.circle_stroke(point, 3.7, egui::Stroke::new(1.8, accent));
            painter.rect_filled(
                egui::Rect::from_min_size(label, size),
                4.0,
                egui::Color32::from_black_alpha(230),
            );
            painter.galley(label + egui::vec2(6.0, 3.0), galley, text_color);
        }
    }
}

pub(super) fn velocity_motion(shown: &ShownKey) -> Option<(f32, f32)> {
    shown
        .5
        .map(|(east, north)| (f32::from_bits(east), f32::from_bits(north)))
}

fn sweep_pair(sweep: &BinnedSweep, points: [[f64; 2]; 2]) -> [Option<GateSample>; 2] {
    points.map(|[lon, lat]| sweep.sample_at(lon, lat))
}

pub(super) fn velocity_value(gate: Option<GateSample>, storm_motion: Option<(f32, f32)>) -> Option<f32> {
    let gate = gate.filter(|gate| !gate.folded)?;
    let value = gate.value?;
    let relative = if let Some((east, north)) = storm_motion {
        let (sin, cos) = gate.azimuth_deg.to_radians().sin_cos();
        value - (east * sin + north * cos)
    } else {
        value
    };
    relative.is_finite().then_some(relative)
}

fn pair_delta([a, b]: [Option<f32>; 2]) -> Option<f32> {
    Some((a? - b?).abs())
}

fn pair_rotation(values: [Option<f32>;2]) -> Option<f32> {
    (values[0]? * values[1]? < 0.).then_some(pair_delta(values)? / 2.)
}

fn velocity_difference(gates: [Option<GateSample>; 2], motion: Option<(f32, f32)>) -> Option<f32> {
    pair_delta(gates.map(|gate| velocity_value(gate, motion)))
}

async fn sample_history_sweep(
    scope: &HistoryScope,
    scan: Arc<Scan>,
    name: String,
    time: DateTime<Utc>,
) -> HistorySample {
    let mut sample = HistorySample {
        time,
        values: [None; 2],
    };
    let Some(tilt) = level2::elevation_angles(&scan)
        .iter()
        .position(|angle| (angle - scope.elevation).abs() < 0.15)
    else {
        return sample;
    };
    if let Some(time) = level2::observation_time_at(&scan, Moment::Velocity, tilt, None)
        .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))
    {
        sample.time = time;
    }
    if let Ok(sweep) = level2::prepare_display(
        scan,
        Moment::Velocity,
        tilt,
        scope.dealias,
        None,
        scope.precision,
        name,
    )
    .await
    {
        sample.values =
            sweep_pair(&sweep, scope.positions).map(|gate| velocity_value(gate, scope.motion));
    }
    sample
}

fn draw_velocity_history(
    ui: &mut egui::Ui,
    samples: &[HistorySample],
    factor: f32,
    units: &str,
    tz: Option<wxdata::tz::Tz>,
) {
    use egui::{Color32, Pos2, Stroke, Vec2};
    let colors = [
        Color32::from_rgb(111, 209, 255),
        Color32::from_rgb(255, 193, 87),
    ];
    let width = ui.available_width().clamp(120.0, 260.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 52.0), egui::Sense::hover());
    let rect = rect.shrink(4.0);
    let painter = ui.painter_at(rect.expand(3.0));
    let max = samples
        .iter()
        .flat_map(|sample| sample.values.into_iter().flatten())
        .fold(1.0f32, |max, value| max.max(value.abs()));
    painter.hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, Color32::GRAY),
    );
    for (pin, color) in colors.into_iter().enumerate() {
        let mut previous = None;
        for (index, sample) in samples.iter().enumerate() {
            let next = sample.values[pin].map(|value| {
                Pos2::new(
                    egui::lerp(rect.x_range(), index as f32 / (samples.len() - 1) as f32),
                    rect.center().y - value / max * rect.height() * 0.5,
                )
            });
            if let Some(point) = next {
                painter.circle_filled(point, 2.5, color);
                if let Some(start) = previous {
                    painter.line_segment([start, point], Stroke::new(1.5, color));
                }
            }
            previous = next;
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(colors[0], "A");
        ui.colored_label(colors[1], "B");
        ui.weak(format!("±{:.0} {units}", max * factor));
        let first = crate::timefmt::fmt_clock(samples[0].time, tz, false);
        let last = crate::timefmt::fmt_clock(samples[samples.len() - 1].time, tz, false);
        ui.weak(format!("{first}–{last}"));
    });
}

fn velocity_reading(
    gate: Option<GateSample>,
    storm_motion: Option<(f32, f32)>,
    (factor, units): (f32, &str),
) -> String {
    let prefix = if storm_motion.is_some() {
        "Storm-relative · "
    } else {
        ""
    };
    let Some(value) = velocity_value(gate, storm_motion) else {
        let status = if gate.is_some_and(|gate| gate.folded) {
            "Range folded"
        } else {
            "Missing"
        };
        return format!("{prefix}{status}");
    };
    let value = value * factor;
    if value.abs() < 0.05 {
        format!("{prefix}0.0 {units}")
    } else {
        let direction = if value < 0.0 {
            "toward radar"
        } else {
            "away from radar"
        };
        format!("{prefix}{:.1} {units} {direction}", value.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_requires_two_opposing_samples() {
        assert_eq!(super::pair_rotation([Some(-12.), Some(8.)]), Some(10.));
        assert_eq!(super::pair_rotation([Some(7.), Some(3.)]), None);
        assert_eq!(super::pair_rotation([None, Some(3.)]), None);
    }

    #[test]
    fn velocity_pins_remain_bound_to_their_pane_station_and_tilt() {
        let fixture = include_bytes!("../../../wxdata/tests/data/kfws-velocity-sweep.bin");
        let scan = std::sync::Arc::new(wxdata::level2::decode_volume(fixture.to_vec()).unwrap());
        let time = chrono::DateTime::from_timestamp(1_300_000_000, 0).unwrap();
        let mut view = MapView::new(Some("KFWS".into()), Camera::at_lonlat(-97.3, 32.6, 8.0));
        view.moment = Moment::Velocity;
        view.show_volume(scan, "KFWS-fixture".into(), time);
        let scope = PinScope {
            pane: 0,
            station: "KFWS".into(),
            tilt: 0,
            elevation: 0.5,
        };
        assert!(scope.matches(0, &view));
        assert!(!scope.matches(1, &view));
        view.tilt = 1;
        assert!(!scope.matches(0, &view));
        view.tilt = 0;
        view.moment = Moment::Reflectivity;
        assert!(!scope.matches(0, &view));
        view.moment = Moment::Velocity;
        view.site = Some("TDFW".into());
        assert!(!scope.matches(0, &view));
    }

    #[tokio::test]
    async fn history_rejects_a_cached_volume_without_the_requested_tilt() {
        let fixture = include_bytes!("../../../wxdata/tests/data/kfws-velocity-sweep.bin");
        let scan = Arc::new(level2::decode_volume(fixture.to_vec()).unwrap());
        let scope = HistoryScope {
            pane: 0,
            station: "KFWS".into(),
            elevation: 2.5,
            positions: [[-97.3, 32.6], [-97.4, 32.6]],
            motion: None,
            dealias: false,
            precision: false,
        };
        let at = DateTime::from_timestamp(1_300_000_000, 0).unwrap();
        let sample = sample_history_sweep(&scope, scan, "KFWS-fixture".into(), at).await;
        assert_eq!(sample.time, at);
        assert_eq!(sample.values, [None; 2]);
    }

    #[test]
    fn pair_difference_uses_signed_readings_and_rejects_folded_or_missing_gates() {
        let gate = |value, folded| GateSample {
            value,
            folded,
            azimuth_deg: 90.0,
            range_km: 8.0,
            gate: 7,
        };
        let towards = Some(gate(Some(-12.0), false));
        let away = Some(gate(Some(16.0), false));
        assert_eq!(velocity_difference([towards, away], None), Some(28.0));
        assert_eq!(
            velocity_difference([away, towards], Some((5.0, 0.0))),
            Some(28.0)
        );
        assert_eq!(
            velocity_difference([towards, Some(gate(None, true))], None),
            None
        );
        assert_eq!(velocity_difference([towards, None], None), None);
    }

    #[test]
    fn velocity_pin_labels_direction_and_storm_motion() {
        let describe = |sample, motion| velocity_reading(sample, motion, (1.0, "m/s"));
        let gate = |value, folded| GateSample {
            value,
            folded,
            azimuth_deg: 90.0,
            range_km: 8.0,
            gate: 7,
        };
        assert_eq!(
            describe(Some(gate(Some(-12.0), false)), None),
            "12.0 m/s toward radar"
        );
        assert_eq!(
            describe(Some(gate(Some(12.0), false)), None),
            "12.0 m/s away from radar"
        );
        assert_eq!(
            describe(Some(gate(Some(12.0), false)), Some((15.0, 0.0))),
            "Storm-relative · 3.0 m/s toward radar"
        );
        assert_eq!(
            describe(Some(gate(Some(15.0), false)), Some((15.0, 0.0))),
            "Storm-relative · 0.0 m/s"
        );
        assert_eq!(
            describe(Some(gate(None, true)), Some((15.0, 0.0))),
            "Storm-relative · Range folded"
        );
        assert_eq!(describe(Some(gate(None, false)), None), "Missing");
        assert_eq!(describe(None, None), "Missing");
        assert_eq!(
            velocity_reading(Some(gate(Some(-10.0), false)), None, (2.236_936, "mph")),
            "22.4 mph toward radar"
        );
    }
}
