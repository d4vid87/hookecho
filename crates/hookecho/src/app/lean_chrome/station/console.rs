//! Full-size station controls. Only the lightning is static artwork.
use super::super::{artwork::Tile, interfaces, presets::cells};
use super::*;
use crate::settings::ToolbarKey;

const DARK: Color32 = Color32::BLACK;
const VIOLET: Color32 = Color32::from_rgb(181, 131, 238);
const PINK: Color32 = Color32::from_rgb(255, 128, 241);

pub(in crate::app::lean_chrome) fn console_surface() -> egui::Frame {
    national::surface()
        .corner_radius(18)
        .inner_margin(3)
        .fill(DARK)
        .stroke(Stroke::new(1.5, VIOLET))
        .shadow(egui::Shadow {
            offset: [0, 2],
            blur: 14,
            spread: 1,
            color: Color32::from_rgba_unmultiplied(94, 14, 170, 150),
        })
}

pub(in crate::app::lean_chrome) struct Readout {
    pub displayed: String,
    pub level: &'static str,
    pub clock: String,
    pub age: String,
    pub state: String,
    pub hint: String,
    pub archive: bool,
    pub caution: bool,
}

fn action(ui: &Ui, rect: Rect, name: &str, hint: &str) -> Response {
    let res = ui
        .interact(rect, ui.id().with(name), Sense::click())
        .named_hint(name, hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if res.hovered() || res.has_focus() {
        ui.painter().rect(
            rect.shrink(1.),
            10,
            Color32::from_white_alpha(22),
            Stroke::new(1., VIOLET),
            StrokeKind::Inside,
        );
    }
    res
}

fn italic(ui: &Ui, rect: Rect, word: &str, size: f32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(word.into(), FontId::proportional(size), INK);
    job.sections[0].format.italics = true;
    let painter = ui.painter_at(rect);
    let run = painter.layout_job(job);
    let at = rect.center() - run.size() * 0.5;
    painter.galley(at, run.clone(), INK);
    painter.galley(at + vec2(0.8, 0.), run, INK);
}

fn glow(ui: &Ui, r: Rect, rad: u8, tone: Color32) {
    for (width, amount) in [(10., 0.06), (6., 0.14), (3., 0.32), (1.5, 1.)] {
        ui.painter().rect_stroke(
            r,
            rad,
            Stroke::new(width, tone.gamma_multiply(amount)),
            StrokeKind::Middle,
        );
    }
}

impl HookEchoApp {
    pub(super) fn console_controls(&mut self, ui: &mut Ui, info: Readout) {
        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 140.));
        let p = ui.painter_at(r);
        let art = r.with_max_x(r.left() + 84.);
        Tile::Lightning.paint(ui, art);
        for n in 0..12 {
            let x = art.right() - 12. + n as f32;
            p.vline(
                x,
                art.y_range(),
                Stroke::new(1., DARK.gamma_multiply(n as f32 / 12.)),
            );
        }
        let body = r.with_min_x(art.right() + 2.).with_max_x(r.right() - 6.);
        for i in 0..19 {
            p.vline(
                body.left() + i as f32 * 19.,
                body.y_range(),
                Stroke::new(0.6, VIOLET.gamma_multiply(0.07)),
            );
        }
        for i in 1..8 {
            p.hline(
                body.x_range(),
                r.top() + i as f32 * 18.,
                Stroke::new(0.6, VIOLET.gamma_multiply(0.07)),
            );
        }
        glow(ui, r.expand(2.), 17, VIOLET);
        let head = body.with_max_y(r.top() + 43.);
        let site = head.with_max_x(head.left() + 170.);
        let date = head.with_min_x(site.right());
        let id = site.with_max_x(site.left() + 63.);
        italic(ui, id, &info.displayed, 21.);
        text(
            ui,
            site.with_min_x(id.right() + 1.),
            Align2::LEFT_CENTER,
            ph::CARET_DOWN,
            16.,
            INK,
        );
        p.vline(
            id.right() + 26.,
            site.y_range().shrink(10.),
            Stroke::new(1., VIOLET),
        );
        text(
            ui,
            site.with_min_x(id.right() + 36.),
            Align2::LEFT_CENTER,
            info.level,
            16.,
            MIDNIGHT_ACCENT,
        );
        if action(ui, site, "Choose radar station", &info.hint).clicked() {
            self.site_dialog = Some(Default::default());
        }
        let clock = if info.age.is_empty() {
            date
        } else {
            date.with_max_y(date.top() + 23.)
        };
        text(ui, clock, Align2::RIGHT_CENTER, &info.clock, 16., INK);
        let stamp = if info.archive && !info.age.is_empty() {
            format!("{}  {}", info.age, ph::CALENDAR)
        } else {
            info.age
        };
        text(
            ui,
            date.with_min_y(date.top() + 22.),
            Align2::RIGHT_CENTER,
            &stamp,
            12.,
            Color32::from_rgb(255, 224, 72),
        );
        let picker = action(
            ui,
            date,
            "Station replay date",
            "Choose a date or past storm",
        );
        self.archive_menu(&picker);

        let view = &self.views[self.active];
        if self.rain_map() {
            let cutoff = view.active_threshold();
            let slot = art.shrink2(vec2(5., 4.)).with_min_y(r.bottom() - 48.);
            p.rect_filled(slot, 10, Color32::from_black_alpha(185));
            let value = cutoff.map_or_else(|| "Off".into(), |v| format!("{v} dBZ"));
            text(
                ui,
                slot.with_max_y(slot.top() + 23.),
                Align2::CENTER_CENTER,
                &format!("{value} {}", ph::CARET_DOWN),
                12.,
                MIDNIGHT_ACCENT,
            );
            scale_bar(
                ui,
                Rect::from_center_size(slot.center() + vec2(0., 8.), vec2(60., 6.)),
                cutoff,
            );
            if action(
                ui,
                slot,
                "Adjust station gate filter",
                "Minimum station reflectivity · Map and Colors",
            )
            .clicked()
            {
                super::open_colors(ui.ctx(), Moment::Reflectivity);
            }
        }
        let (source, angle) = self.radar_values();
        let bottom = body.with_min_y(r.bottom() - 46.);
        let pill = bottom.shrink2(vec2(1., 5.));
        p.rect(pill, 17, DARK, Stroke::new(1.4, VIOLET), StrokeKind::Inside);
        p.vline(
            pill.center().x,
            pill.y_range().shrink(6.),
            Stroke::new(1., VIOLET),
        );
        for (i, (glyph, label, value, name)) in [
            (ph::CROSSHAIR, "Source", source, "Radar detail"),
            (ph::ANGLE, "Tilt", angle.as_str(), "Radar tilt"),
        ]
        .into_iter()
        .enumerate()
        {
            let cell = cells(bottom, i, 2);
            text(ui, cell.shrink(13.), Align2::LEFT_CENTER, glyph, 19., INK);
            text(
                ui,
                cell.with_min_x(cell.left() + 38.),
                Align2::LEFT_CENTER,
                label,
                14.,
                INK,
            );
            text(
                ui,
                cell.with_max_x(cell.right() - 36.),
                Align2::RIGHT_CENTER,
                value,
                14.,
                MIDNIGHT_ACCENT,
            );
            text(
                ui,
                cell.shrink(13.),
                Align2::RIGHT_CENTER,
                ph::CARET_DOWN,
                14.,
                INK,
            );
            if action(
                ui,
                cell,
                name,
                &format!("{label} · {value} · Radar source and tilt"),
            )
            .clicked()
            {
                interfaces::queue_shortcut(ui.ctx(), ToolbarKey::Detail);
            }
        }

        let middle = body.with_min_y(head.bottom()).with_max_y(bottom.top());
        let buttons = middle.with_min_x(middle.right() - 176.);
        let state = middle.with_max_x(buttons.left() - 9.).shrink2(vec2(2., 7.));
        let tone = if info.archive {
            PINK
        } else if info.state == "Delayed" {
            AMBER
        } else {
            MIDNIGHT_ACCENT
        };
        p.rect_filled(state, 14, DARK.lerp_to_gamma(tone, 0.12));
        glow(ui, state, 14, tone);
        let playing = view.timeline.playing;
        let status = match info.state.as_str() {
            "Replay paused" => "Replay Paused",
            "" => "Radar off",
            s => s,
        };
        let glyph = if playing { ph::PLAY } else { ph::PAUSE };
        text(ui, state.shrink(10.), Align2::LEFT_CENTER, glyph, 18., tone);
        italic(
            ui,
            state.with_min_x(state.left() + 24.),
            status,
            if status.len() > 14 { 13. } else { 16. },
        );
        p.rect(
            buttons.shrink2(vec2(0., 8.)),
            18,
            DARK,
            Stroke::new(1.3, VIOLET),
            StrokeKind::Inside,
        );
        for (i, (icon, name)) in [
            (ph::SKIP_BACK, "Station previous scan"),
            (
                if playing { ph::PAUSE } else { ph::PLAY },
                if playing {
                    "Station pause"
                } else {
                    "Station play"
                },
            ),
            (ph::SKIP_FORWARD, "Station next scan"),
            (ph::ARROW_CLOCKWISE, "Restart radar loop"),
        ]
        .into_iter()
        .enumerate()
        {
            let cell = cells(buttons, i, 4);
            if i == 1 {
                let circle = Rect::from_center_size(cell.center(), vec2(40., 40.));
                let tint = crate::workspace_style::playback_action_color(playing);
                p.circle_filled(cell.center(), 20., tint);
                glow(ui, circle, 20, tint);
            }
            text(
                ui,
                cell,
                Align2::CENTER_CENTER,
                icon,
                if i == 1 { 24. } else { 19. },
                if i == 1 { Color32::BLACK } else { INK },
            );
            if action(ui, cell, name, name).clicked() {
                self.autoplay_pending = false;
                let timeline = &mut self.views[self.active].timeline;
                match i {
                    0 => timeline.step_cut(-1),
                    1 => self.toggle_radar_loop(),
                    2 => timeline.step_cut(1),
                    _ => timeline.restart_loop(),
                }
                ui.ctx().request_repaint();
            }
        }
    }
}
