//! Studio's workspace, location and station time controls.
use super::*;
use crate::workspace_style::Ink;

impl HookEchoApp {
    pub(super) fn storyboard(&mut self, ui: &mut Ui, row: Rect, c: Ink) {
        let gap = if row.width() >= 400. { 8. } else { 4. };
        let clock = row.with_min_x(
            row.right()
                - (row.width() * 0.50)
                    .clamp(124., 222.)
                    .min(row.width() - 96.),
        );
        let cards = row.with_max_x(clock.left() - gap);
        let locate = cards.with_min_x(cards.right() - (cards.width() * 0.5 - gap * 0.5).min(76.));
        let layout = cards.with_max_x(locate.left() - gap);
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
    use super::super::artwork::Tile;
    let (name, hint, fallback, detail, tile, tone) = match action {
        Action::Layout(current) => (
            "Switch interface",
            "Change layout · I",
            "Layout",
            current,
            Tile::Layout,
            c.accent,
        ),
        Action::Locate(busy) => (
            "Locate with GPS",
            "Center the map on your location",
            "GPS",
            if busy { "Locating…" } else { "" },
            Tile::Locate,
            c.secondary,
        ),
    };
    let res = ui
        .interact(hit, ui.id().with(name), Sense::click())
        .named_hint(name, hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = res.hovered() || res.has_focus();
    let p = ui.painter_at(hit);
    let side = hit.height().min(hit.width()) - 6.;
    let label = p.layout_no_wrap(detail.into(), FontId::proportional(13.), tone);
    let show = !detail.is_empty() && hit.width() >= side + label.size().x + 14.;
    let center = if show {
        hit.left_center() + vec2(side * 0.5 + 3., 0.)
    } else {
        hit.center()
    };
    if show || hot {
        p.rect(
            hit,
            14,
            c.surface
                .lerp_to_gamma(tone, if hot { 0.14 } else { 0.015 }),
            Stroke::new(1., if hot { tone } else { c.border }),
            StrokeKind::Inside,
        );
    }
    if !tile.paint(ui, Rect::from_center_size(center, vec2(side, side))) {
        p.text(
            center,
            Align2::CENTER_CENTER,
            fallback,
            FontId::proportional(12.),
            c.text,
        );
    }
    if show {
        let x = hit.left() + side + 8.;
        p.galley(
            pos2(x, hit.center().y - label.size().y * 0.5),
            label.clone(),
            tone,
        );
        if hit.right() - x - label.size().x >= 17. {
            p.text(
                hit.right_center() - vec2(10., 0.),
                Align2::CENTER_CENTER,
                ph::CARET_DOWN,
                FontId::proportional(11.),
                tone,
            );
        }
    } else if matches!(action, Action::Locate(true)) {
        p.circle_filled(hit.right_top() + vec2(-6., 6.), 5., tone);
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
