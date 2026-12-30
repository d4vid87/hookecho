//! Studio's workspace, location and station time controls.
use super::*;
use crate::workspace_style::Ink;

impl HookEchoApp {
    pub(super) fn storyboard(&mut self, ui: &mut Ui, row: Rect, c: Ink) {
        let clock = row.with_min_x(row.left() + 48.);
        let locate = row.with_max_x(row.left() + 44.);
        let locating = self.setup_locating();
        let res = arrange::control(ui, "Locate", locate, |ui, locate| {
            let res = ui
                .interact(locate, ui.id().with("Locate with GPS"), Sense::click())
                .named_hint("Locate with GPS", "Center the map on your location")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let fg = studio_bar::highlight(ui, &res, false, c);
            ui.painter().text(
                locate.center(),
                Align2::CENTER_CENTER,
                ph::CROSSHAIR,
                FontId::proportional(21.),
                fg,
            );
            if locating {
                ui.painter()
                    .circle_filled(locate.right_top() + vec2(-7., 8.), 4., c.secondary);
            }
            res
        });
        if res.clicked() && !locating {
            self.weather_layers.open = false;
            self.open_lean_location(None);
            self.request_lean_fix();
        }

        // Derive the mode from the playhead even after keyboard seeks, shared
        // scenes and site changes. National forecasts have their own clock.
        let national = self.lean_national_active() || self.comparing_forecast();
        let view = &self.views[self.active];
        let timeline = &view.timeline;
        let live = !national && timeline.following && !timeline.cut_playback;
        let replay = (!national && !live).then(|| {
            // Match the station panel across local midnight. Archive indexing stays UTC.
            let tz = self
                .settings
                .tz_for(view.displayed_station().or(view.site.as_deref()));
            view.presented_time()
                .filter(|_| !view.presented_as_live())
                .or_else(|| timeline.selected_time())
                .map(|t| tz.map_or(t.date_naive(), |zone| t.with_timezone(&zone).date_naive()))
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

fn time_switch(
    ui: &mut Ui,
    hit: Rect,
    c: Ink,
    live: bool,
    replay: Option<chrono::NaiveDate>,
) -> (egui::Response, egui::Response) {
    let left = hit.with_max_x(hit.left() + (hit.width() * 0.44).clamp(44., 96.));
    let right = hit.with_min_x(left.right() + 4.);
    let now = arrange::control(ui, "Live / archive", left, |ui, left| {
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
        let p = ui.painter_at(left);
        let hot = now.hovered() || now.has_focus();
        let (glyph, word, tone) = if replay.is_some() {
            (ph::FOLDER_OPEN, "ARCHIVE", signal_glass::amber(c))
        } else if live {
            (ph::BROADCAST, "LIVE", c.selection_green())
        } else {
            (ph::BROADCAST, "Go live", c.muted())
        };
        let pill = Rect::from_center_size(left.center(), vec2(left.width(), 30.));
        p.rect(
            pill,
            15,
            c.surface.lerp_to_gamma(tone, if hot { 0.22 } else { 0.08 }),
            Stroke::new(
                1.,
                if hot {
                    tone
                } else {
                    c.surface.lerp_to_gamma(tone, 0.45)
                },
            ),
            StrokeKind::Inside,
        );
        let symbol = left.width() >= 84.;
        if symbol {
            p.text(
                left.left_center() + vec2(16., 0.),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(16.),
                tone,
            );
        }
        p.text(
            left.center() + vec2(if symbol { 10. } else { 0. }, 0.),
            Align2::CENTER_CENTER,
            word,
            FontId::proportional(if left.width() < 64. { 10. } else { 11.5 }),
            tone,
        );
        now
    });
    let archive = arrange::control(ui, "Replay", right, |ui, right| {
        let archive = ui
            .interact(right, ui.id().with("Studio replay"), Sense::click())
            .named_toggle_hint(
                "Archive scans",
                replay.is_some(),
                "Replay a storm or choose a date and time",
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&archive));
        signal_glass::replay(ui, &archive, c, replay, open);
        archive
    });
    (now, archive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_station_replay_shows_the_archive_badge() {
        let ctx = Context::default();
        let date = chrono::NaiveDate::from_ymd_opt(2023, 3, 25);
        for (live, replay, expected) in [
            (true, None, "LIVE"),
            (false, date, "ARCHIVE"),
            (false, None, "Go live"), // National forecast
            (true, None, "LIVE"),
        ] {
            let output = ctx.run_ui(Default::default(), |ui| {
                let row = Rect::from_min_size(ui.cursor().min, vec2(220., 54.));
                let (mode, selector) = time_switch(ui, row, Colorway::Midnight.ink(), live, replay);
                assert!(mode.rect.right() < selector.rect.left());
            });
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == expected)));
        }
    }
}
