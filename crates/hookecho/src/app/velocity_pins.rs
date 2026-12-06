use super::{HookEchoApp, MapTool, MapView, ShownKey, ToastKind};
use crate::render::mercator::{lonlat_to_world, Camera};
use wxdata::level2::{BinnedSweep, GateSample, Moment};

#[derive(Default)]
pub(super) struct VelocityPins {
    points: [Option<VelocityPin>; 2],
    pick: Option<(usize, PinScope)>,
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
        let motion = shown
            .5
            .map(|(east, north)| (f32::from_bits(east), f32::from_bits(north)));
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
            let reading = velocity_reading(
                sweep.sample_at(lon, lat),
                motion,
                super::display_units(Moment::Velocity, &self.settings),
            );
            let text = format!("{} · {reading}", PIN_NAMES[slot]);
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
    let Some(GateSample {
        value: Some(value),
        azimuth_deg,
        ..
    }) = gate
    else {
        let status = if gate.is_some_and(|gate| gate.folded) {
            "Range folded"
        } else {
            "Missing"
        };
        return format!("{prefix}{status}");
    };
    let value = if let Some((east, north)) = storm_motion {
        let (sin, cos) = azimuth_deg.to_radians().sin_cos();
        value - (east * sin + north * cos)
    } else {
        value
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
