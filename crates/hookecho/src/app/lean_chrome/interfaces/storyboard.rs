//! Studio's workspace, location and station time controls.
use super::*;
use crate::workspace_style::Ink;

impl HookEchoApp {
    pub(super) fn storyboard(&mut self, ui: &mut Ui, row: Rect, c: Ink) {
        let gap = if row.width() >= 400. { 8. } else { 4. };
        let clock = row.with_min_x(
            row.right()
                - (row.width() * 0.427)
                    .clamp(124., 196.)
                    .min(row.width() - 96.),
        );
        let cards = row.with_max_x(clock.left() - gap);
        let layout = cards.with_max_x(cards.center().x - gap * 0.5);
        let locate = cards.with_min_x(cards.center().x + gap * 0.5);
        let name = if self.settings.layout == Harbor {
            "Original"
        } else {
            self.settings.layout.name()
        };
        if action_card(ui, layout, c, Action::Layout(name)).clicked() {
            set(ui.ctx(), PICKER, true);
        }
        let locating = self.setup_locating();
        if action_card(ui, locate, c, Action::Locate(locating)).clicked() && !locating {
            self.weather_layers.open = false;
            self.open_lean_location(None);
            self.request_lean_fix();
        }

        // Derive the mode from the playhead even after keyboard seeks, shared
        // scenes and site changes. National forecasts have their own clock.
        let national = self.lean_national_active() || self.comparing_forecast();
        let timeline = &self.views[self.active].timeline;
        let live = !national && timeline.following && !timeline.cut_playback;
        let replay = (!national && !live).then(|| {
            timeline
                .selected_time()
                .map(|t| t.date_naive())
                .unwrap_or(timeline.date)
        });
        let (now, archive) = time_switch(ui, clock, c, live, replay);
        if now.clicked() && !live {
            if national {
                self.open_lean_radar(ui.ctx());
            }
            self.apply_palette(PaletteAction::GoLive, ui.ctx());
        }
        self.archive_menu(&archive);
    }
}

enum Action<'a> {
    Layout(&'a str),
    Locate(bool),
}

fn action_card(ui: &Ui, hit: Rect, c: Ink, action: Action<'_>) -> egui::Response {
    let layout = matches!(action, Action::Layout(_));
    let (name, hint, title, detail, glyph, tone) = match action {
        Action::Layout(current) => (
            "Switch interface",
            "Change layout · I",
            "Layout",
            current,
            ph::LAYOUT,
            c.accent,
        ),
        Action::Locate(busy) => (
            "Locate with GPS",
            "Center the map on your location",
            "Locate me",
            if busy { "Locating…" } else { "Center map" },
            ph::CROSSHAIR,
            c.secondary,
        ),
    };
    let res = ui
        .interact(hit, ui.id().with(name), Sense::click())
        .named_hint(name, hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = res.hovered() || res.has_focus();
    let r = Rect::from_center_size(hit.center(), vec2(hit.width(), hit.height().min(46.)));
    let base = c
        .surface
        .lerp_to_gamma(tone, if hot { 0.14 } else { 0.015 });
    let p = ui.painter_at(r);
    p.rect_filled(r, 9, base);
    let illustrated = r.width() >= 117.;
    if illustrated {
        let center = r.right_center() - vec2(24., 0.);
        // Concentric contour lines are clipped to the card, with no extra textures.
        for i in 0..5 {
            p.circle_filled(
                center,
                48. - 7. * i as f32,
                base.lerp_to_gamma(tone, 0.035 * (i + 1) as f32),
            );
        }
        let stroke = Stroke::new(1.7, tone);
        if layout {
            let turn = egui::emath::Rot2::from_angle(-0.16);
            let at = |x, y| center + turn * vec2(x, y);
            p.add(
                egui::epaint::RectShape::stroke(
                    Rect::from_center_size(center, vec2(25., 21.)),
                    4,
                    stroke,
                    StrokeKind::Middle,
                )
                .with_angle(-0.16),
            );
            p.line_segment([at(-12., -4.), at(12., -4.)], stroke);
            p.line_segment([at(-4., -4.), at(-4., 10.)], stroke);
        } else {
            p.circle_stroke(center, 13., Stroke::new(1., base.lerp_to_gamma(tone, 0.68)));
            for v in [vec2(1., 0.), vec2(-1., 0.), vec2(0., 1.), vec2(0., -1.)] {
                p.line_segment([center + v * 11., center + v * 16.], stroke);
            }
            let tip = center + vec2(7., -8.);
            let notch = center + vec2(0., 0.);
            for v in [vec2(-9., 1.), vec2(0., 9.)] {
                p.add(egui::Shape::convex_polygon(
                    vec![tip, center + v, notch],
                    tone,
                    Stroke::new(1., tone),
                ));
            }
        }
    }
    p.rect_stroke(
        r,
        9,
        Stroke::new(
            1.,
            if hot {
                tone
            } else {
                base.lerp_to_gamma(tone, 0.36)
            },
        ),
        StrokeKind::Inside,
    );
    let text = |pt, align, word: &str, size, color| {
        p.text(pt, align, word, FontId::proportional(size), color)
    };
    if r.width() >= 79. {
        let origin = r.left_center() + vec2(if illustrated { 11. } else { 6. }, 0.);
        text(
            origin - vec2(0., 8.),
            Align2::LEFT_CENTER,
            title,
            14.,
            c.text,
        );
        let sub = text(
            origin + vec2(0., 9.),
            Align2::LEFT_CENTER,
            detail,
            11.5,
            tone,
        );
        if layout && sub.right() + 14. < r.right() - if illustrated { 40. } else { 0. } {
            text(
                sub.right_center() + vec2(8., 0.),
                Align2::CENTER_CENTER,
                ph::CARET_DOWN,
                10.,
                tone,
            );
        }
    } else if r.width() >= 56. {
        text(
            r.center(),
            Align2::CENTER_CENTER,
            if layout { "Layout" } else { "GPS" },
            13.,
            c.text,
        );
    } else {
        text(r.center(), Align2::CENTER_CENTER, glyph, 19., tone);
    }
    res
}

fn time_switch(
    ui: &Ui,
    hit: Rect,
    c: Ink,
    live: bool,
    replay: Option<chrono::NaiveDate>,
) -> (egui::Response, egui::Response) {
    let wide = hit.width() >= 164.;
    let left = hit.with_max_x(hit.left() + (hit.width() * 0.34).clamp(47., 65.));
    let right = hit.with_min_x(left.right() + if wide { 7. } else { 4. });
    let now = ui
        .interact(left, ui.id().with("Studio live"), Sense::click())
        .named_toggle_hint(
            if live { "Live mode" } else { "Go live" },
            live,
            if live {
                "Following the latest station scans"
            } else {
                "Return to the latest station scan"
            },
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let archive = ui
        .interact(right, ui.id().with("Studio replay"), Sense::click())
        .named_toggle_hint(
            "Archive scans",
            replay.is_some(),
            "Replay a storm or choose a date and time",
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let mint = if c.bg.r() > 160 {
        Color32::from_rgb(0, 103, 77)
    } else {
        Color32::from_rgb(133, 245, 201)
    };
    let p = ui.painter_at(left);
    let live_rect =
        Rect::from_center_size(left.center(), vec2(left.width(), left.height().min(44.)));
    let hot = now.hovered() || now.has_focus();
    let fill = if live {
        0.15
    } else if hot {
        0.09
    } else {
        0.
    };
    let edge = if hot {
        mint
    } else if live {
        c.bg.lerp_to_gamma(mint, 0.56)
    } else {
        c.border
    };
    p.rect(
        live_rect,
        22,
        c.bg.lerp_to_gamma(mint, fill),
        Stroke::new(if now.has_focus() { 1.6 } else { 1. }, edge),
        StrokeKind::Inside,
    );
    let dot = left.center() - vec2(if wide { 17. } else { 14. }, 0.);
    if live {
        p.circle_filled(dot, 6.5, c.bg.lerp_to_gamma(mint, 0.28));
        p.circle_filled(dot, 3.5, mint);
    } else {
        p.circle_stroke(dot, 3., Stroke::new(1., c.muted()));
    }
    p.text(
        left.center() + vec2(if wide { 7. } else { 6. }, 0.),
        Align2::CENTER_CENTER,
        "Live",
        FontId::proportional(if wide { 14. } else { 12. }),
        if live { mint } else { c.text },
    );
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&archive));
    signal_glass::replay(ui, &archive, c, replay, open);
    (now, archive)
}
