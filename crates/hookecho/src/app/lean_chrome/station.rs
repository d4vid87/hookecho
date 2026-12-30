//! The station readout follows the painted frame. The scale is a key to the
//! minimum reflectivity control, separate from the product's color legend.
use super::{glacier, national, open_colors, HookEchoApp, Moment};
use crate::{render::FieldLayer, ui::a11y::Named as _};
use crate::workspace_style::MIDNIGHT_ACCENT;
use chrono::Utc;

mod console;
mod inset;
use console::Readout;
pub(super) use console::console_surface;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

pub(super) const INSET_WIDTH: f32 = 366.;
const INK: Color32 = Color32::from_rgb(245, 249, 255);
const SOFT: Color32 = Color32::from_rgb(177, 202, 223);
const AMBER: Color32 = Color32::from_rgb(255, 211, 129);
const EDGE: Color32 = Color32::from_rgb(40, 69, 90);

pub(super) fn surface(map_width: f32) -> egui::Frame {
    national::surface()
        .fill(Color32::BLACK)
        .stroke(Stroke::new(1., Color32::from_rgb(44, 76, 96)))
        .inner_margin(egui::Margin::symmetric(
            if map_width < 430. { 9 } else { 14 },
            8,
        ))
}

// Show the most useful low-end range at the default 16 dBZ. Expand either
// end independently when the chosen cutoff would otherwise leave the scale.
fn bounds(cutoff: Option<f32>) -> (f32, f32) {
    let (min, max) = Moment::Reflectivity.value_range();
    let low = if cutoff.is_none_or(|v| v <= 0.) {
        min
    } else {
        0.
    };
    let high = if cutoff.is_some_and(|v| v >= 40.) {
        max
    } else {
        40.
    };
    (low, high)
}

fn marker(cutoff: Option<f32>) -> Option<f32> {
    let (low, high) = bounds(cutoff);
    cutoff.map(|v| ((v - low) / (high - low)).clamp(0., 1.))
}

fn scale_bar(ui: &Ui, rail: Rect, cutoff: Option<f32>) {
    let p = ui.painter();
    // These colors indicate increasing strength, not the user's REF palette.
    let mut mesh = egui::Mesh::default();
    for (t, color) in [
        (0., Color32::from_rgb(22, 109, 14)),
        (0.53, crate::workspace_style::NEON_GREEN),
        (0.87, Color32::from_rgb(229, 216, 84)),
        (1., Color32::from_rgb(255, 141, 80)),
    ] {
        let x = rail.left() + t * rail.width();
        let n = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, rail.top()), color);
        mesh.colored_vertex(pos2(x, rail.bottom()), color);
        if n >= 2 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n, n - 1, n + 1);
        }
    }
    p.add(mesh);
    if let Some(t) = marker(cutoff) {
        let x = rail.left() + t * rail.width();
        let hidden = rail.with_max_x(x);
        if hidden.is_positive() {
            let stripes = ui.painter_at(hidden);
            stripes.rect_filled(hidden, 0, Color32::from_rgb(38, 57, 73));
            let mut start = rail.left() - 6.;
            while start < x {
                stripes.line_segment(
                    [pos2(start, rail.bottom()), pos2(start + 6., rail.top())],
                    Stroke::new(2., Color32::from_rgb(62, 86, 105)),
                );
                start += 6.;
            }
        }
        p.vline(x, rail.y_range().expand(4.), Stroke::new(2., INK));
    }
}

fn text(ui: &Ui, rect: Rect, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    ui.painter_at(rect).text(
        align.pos_in_rect(&rect),
        align,
        s,
        FontId::proportional(size),
        color,
    )
}

fn row(ui: &mut Ui, height: f32, name: &str, hint: &str) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let response = response
        .named_hint(name, hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.has_focus() {
        let focused = if response.has_focus() { MIDNIGHT_ACCENT } else { EDGE };
        ui.painter().rect(
            r.expand2(vec2(5., 1.)),
            7,
            Color32::from_rgb(21, 44, 61),
            Stroke::new(1., focused),
            StrokeKind::Inside,
        );
    }
    response
}

fn filter(ui: &mut Ui, cutoff: Option<f32>, layered: bool, compact: bool) {
    let value = cutoff.map_or_else(|| "Off".to_owned(), |v| format!("{v} dBZ"));
    let res = row(
        ui,
        if compact { 44. } else { 62. },
        "Adjust station gate filter",
        &format!("Station minimum reflectivity · {value}\nChange in Map & colors → Rain"),
    );
    let r = res.rect;
    let small = r.width() < 205.;
    let title = if small && layered {
        "STATION"
    } else if small {
        "FILTER"
    } else if layered {
        "STATION FILTER"
    } else {
        "DISPLAY FILTER"
    };
    let line = r.with_max_y(r.top() + if compact { 23. } else { 27. });
    if r.width() >= 150. {
        text(ui, line, Align2::LEFT_CENTER, title, 11., SOFT);
    }
    text(ui, line, Align2::RIGHT_CENTER, ph::CARET_DOWN, 13., MIDNIGHT_ACCENT);
    text(
        ui,
        line.with_max_x(r.right() - 18.),
        Align2::RIGHT_CENTER,
        &value,
        if small { 13. } else { 15. },
        MIDNIGHT_ACCENT,
    );
    let y = r.top() + if compact { 32. } else { 35. };
    scale_bar(
        ui,
        Rect::from_center_size(pos2(r.center().x, y), vec2(r.width(), 8.)),
        cutoff,
    );
    if !compact {
        let (low, high) = bounds(cutoff);
        let left = if cutoff.is_none() {
            "No minimum"
        } else if cutoff == Some(low) {
            "−32 dBZ"
        } else if low < 0. {
            "−32 · Hidden"
        } else {
            "0 · Hidden"
        };
        let right = match (cutoff.is_some(), high == 40.) {
            (true, true) => "Shown · 40+ dBZ",
            (true, false) => "Shown · 95 dBZ",
            _ => "40+ dBZ",
        };
        let line = r.with_min_y(y + 8.);
        let size = if r.width() < 175. { 10.5 } else { 11.5 };
        text(ui, line, Align2::LEFT_CENTER, left, size, SOFT);
        text(ui, line, Align2::RIGHT_CENTER, right, size, SOFT);
    }
    if res.clicked() {
        open_colors(ui.ctx(), Moment::Reflectivity);
    }
}

impl HookEchoApp {
    pub(super) fn lean_radar_status(
        &mut self,
        ui: &mut Ui,
        available: f32,
        compact: bool,
        room: f32,
    ) {
        let view = &self.views[self.active];
        let rain = self.rain_map();
        // A landscape phone can have less than 100 points above the player.
        // Keep two separate touch targets, using the space beside the clock.
        let inline = rain && room < 112. && available >= 320.;
        ui.set_width(available.clamp(
            88.,
            if inline {
                386.
            } else if rain {
                310.
            } else {
                252.
            },
        ));
        ui.spacing_mut().item_spacing.y = 7.;
        let cutoff = view.active_threshold();
        let layered = view.fields_on.contains(&FieldLayer::Mrms);
        if inline {
            ui.horizontal(|ui| {
                let width = ui.available_width() - 112. - ui.spacing().item_spacing.x;
                ui.allocate_ui(vec2(width, glacier::TARGET), |ui| self.station_clock(ui));
                ui.separator();
                filter(ui, cutoff, layered, true);
            });
        } else {
            self.station_clock(ui);
            // Allow for the taller clock on narrow phones, the frame and a gap
            // above Controls. Opening the sheet must never obscure its header.
            let scale_room = room - (ui.cursor().top() - ui.min_rect().top());
            if rain && scale_room >= glacier::TARGET + 9. + glacier::GAP {
                let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.;
                ui.painter()
                    .hline(ui.max_rect().x_range().expand(6.), y, Stroke::new(1., EDGE));
                filter(ui, cutoff, layered, compact);
            }
        }
    }

    pub(super) fn station_clock(&mut self, ui: &mut Ui) {
        self.station_readout(ui);
    }

    pub(super) fn station_console(&mut self, ui: &mut Ui) {
        self.console_controls(ui, self.scan_readout(false));
    }

    pub(super) fn scan_readout(&self, small: bool) -> Readout {
        let view = &self.views[self.active];
        let selected = view.site.as_deref().unwrap_or("Radar");
        let displayed = view
            .painted_frame_details()
            .and_then(|frame| frame["site"].as_str())
            .or_else(|| view.displayed_station())
            .unwrap_or(selected);
        let tz = self.settings.tz_for(Some(displayed));
        let archive = !view.timeline.following;
        let scan = view.presented_time();
        let delayed = self.lightweight_waiting_for_fresh_radar(self.active)
            && (scan.is_some() || self.boot_at.elapsed() >= std::time::Duration::from_secs(5));
        let switching = displayed != selected;
        let level = view.painted_nexrad_level().map_or("", |l| l.label());

        let (clock, state, age) = if !view.show_radar {
            ("Radar off".into(), String::new(), String::new())
        } else if let Some(time) = scan {
            let clock = crate::timefmt::fmt_clock(time, tz, false);
            let state = if self.model_only(self.active) {
                "Radar hidden".into()
            } else if switching {
                format!("Loading {selected}")
            } else {
                let s = self.scan_state();
                match s.as_str() {
                    "LIVE · Loop off" if small => "Live".into(),
                    "Replay paused" if small => "Replay".into(),
                    _ if !small => s.replace('/', " of "),
                    _ => s,
                }
            };
            let age = if archive {
                let day = tz.map_or(time.date_naive(), |zone| {
                    time.with_timezone(&zone).date_naive()
                });
                day.format("%b %-d, %Y").to_string()
            } else {
                let mins = (Utc::now() - time).num_minutes().max(0);
                format!("{mins} min ago")
            };
            (clock, state, age)
        } else {
            let title = if archive {
                "Archive"
            } else if delayed {
                "Waiting"
            } else {
                "Loading"
            };
            let state = if archive {
                "Loading replay"
            } else {
                "Latest scan"
            };
            (title.into(), state.into(), String::new())
        };
        let hint = format!("{displayed} {level} · {clock} · {state} {age}\nChoose radar station");
        Readout { displayed: displayed.to_owned(), level, clock, age, state, hint, archive,
            caution: archive || delayed || switching || view.fetch_failures > 0 }
    }

    fn station_readout(&mut self, ui: &mut Ui) {
        let small = ui.available_width() < 212.;
        let Readout { displayed, level, clock, age, state, hint, caution, .. } = self.scan_readout(small);
        let accent = if caution { AMBER } else { SOFT };
        let stack = !level.is_empty() && ui.available_width() < 202.;
        let res = row(
            ui,
            if stack { 60. } else { glacier::TARGET },
            "Choose radar station",
            &hint,
        );
        let r = res.rect;
        let first = r.with_max_y(r.top() + 23.);
        let code = text(
            ui,
            first,
            Align2::LEFT_CENTER,
            &displayed,
            if small { 13. } else { 15. },
            INK,
        );
        text(
            ui,
            first.with_min_x(code.right() + 5.),
            Align2::LEFT_CENTER,
            ph::CARET_DOWN,
            13.,
            SOFT,
        );
        text(
            ui,
            first,
            Align2::RIGHT_CENTER,
            &clock,
            if small { 12. } else { 14. },
            INK,
        );
        if !level.is_empty() {
            let level_rect = if stack {
                r.with_min_y(r.top() + 23.).with_max_y(r.top() + 40.)
            } else {
                first.with_min_x(code.right() + 25.)
            };
            text(ui, level_rect, Align2::LEFT_CENTER, level, 11.5, SOFT);
        }
        let second = r.with_min_y(r.bottom() - 20.);
        text(
            ui,
            second,
            Align2::LEFT_CENTER,
            &state,
            if small { 11. } else { 12. },
            accent,
        );
        text(
            ui,
            second,
            Align2::RIGHT_CENTER,
            &age,
            if small { 11. } else { 12. },
            accent,
        );
        let view = &self.views[self.active];
        if view.presented_time().is_none() && view.show_radar && view.loading {
            egui::Spinner::new().size(13.).color(MIDNIGHT_ACCENT).paint_at(
                ui,
                Rect::from_center_size(second.right_center() - vec2(7., 0.), vec2(13., 13.)),
            );
        }
        if res.clicked() {
            self.site_dialog = Some(Default::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scale_tracks_the_real_cutoff() {
        assert_eq!(marker(Some(crate::settings::DEFAULT_GATE_DBZ)), Some(0.4));
        assert_eq!(marker(None), None);
        assert_eq!(bounds(Some(16.5)), (0., 40.));
        assert_eq!(marker(Some(16.5)), Some(16.5 / 40.));
    }

    #[test]
    fn scale_expands_for_weak_and_strong_thresholds() {
        for dbz in [-32., -12., 0., 16., 40., 55., 95.] {
            let (low, high) = bounds(Some(dbz));
            let fraction = marker(Some(dbz)).unwrap();
            assert!((0.0..=1.0).contains(&fraction));
            assert!((low + fraction * (high - low) - dbz).abs() < 0.0001);
        }
    }
}
