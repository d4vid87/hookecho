//! Compact playback uses the same clocks as desktop. The large clock is the
//! displayed scan (or decoded forecast), not an estimate from the scrubber.
use super::*;
use crate::{
    settings::AnimationSource,
    timefmt::{fmt_clock, fmt_date_clock},
};
use chrono::{DateTime, Utc};
use std::ops::Range;

struct Steps {
    range: Range<usize>,
    current: usize,
    // Model leads are not always consecutive or hourly.
    hours: Option<Vec<u16>>,
}

impl Steps {
    fn tiles(&self) -> Range<usize> {
        let count = self.range.len().min(5);
        let from = self
            .current
            .saturating_sub(count / 2)
            .clamp(self.range.start, self.range.end - count);
        from..from + count
    }

    fn index(&self, fraction: f32) -> usize {
        self.range.start
            + (fraction.clamp(0., 1.) * self.range.len().saturating_sub(1) as f32).round() as usize
    }

    fn seek(&self, app: &mut HookEchoApp, index: usize, dragging: bool) {
        if !self.range.contains(&index) {
            return;
        }
        if let Some(hours) = &self.hours {
            app.phone_seek_model(hours[index], dragging);
        } else {
            app.autoplay_pending = false;
            app.views[app.active].timeline.scrub_to(index, 0.);
        }
    }
}

impl HookEchoApp {
    pub(super) fn phone_model_active(&self) -> bool {
        self.layer_model_on() && !self.radar_only_active()
    }

    pub(super) fn phone_model_toggle(&mut self, ctx: &Context) {
        if self.phone_model_active() {
            // Pausing commits the displayed hour so returning restores it.
            if self.model_playing() {
                self.toggle_model_loop();
            }
            self.layer_prefs_mut().models = false;
        } else {
            if self.lean_national_active() {
                self.set_national_source(false);
            }
            let saved = self.layer_prefs().models;
            self.layer_prefs_mut().models = true;
            if !self.phone_model_active() {
                self.layer_prefs_mut().models = saved;
                self.toast(
                    ToastKind::Info,
                    "Return to live radar to view model forecasts.",
                );
            }
        }
        ctx.request_repaint();
    }

    fn phone_timestamp(&self) -> Option<DateTime<Utc>> {
        let view = &self.views[self.active];
        if self.phone_model_active() {
            return self.phone_model_times().map(|(valid, _)| valid);
        }
        if self.national_forecast() {
            return self.national_forecast_stamp().map(|s| s.valid_time);
        }
        if self.lean_national_active() {
            if let Some((time, _, error)) = self.national_timeline.preview_status() {
                return (error.is_none() && !self.national_timeline.loading()).then_some(time);
            }
        }
        if let Some((layer, _, _)) = crate::app::lean_modes::analysis_field(view) {
            let (time, _, _, aligned) = self.field_time_status(self.active, layer)?;
            return (aligned && self.field_aligned(self.active, layer)).then_some(time);
        }
        view.presented_time()
    }

    pub(super) fn phone_time(&self) -> String {
        match self.phone_timestamp() {
            Some(time) => fmt_clock(time, self.active_tz(), false),
            None if self.phone_model_active() => "Waiting…".into(),
            None => "Loading…".into(),
        }
    }

    fn phone_steps(&self) -> Steps {
        if self.phone_model_active() {
            let (hours, current) = self.phone_model_hours();
            return Steps {
                range: 0..hours.len(),
                current,
                hours: Some(hours),
            };
        }
        let t = &self.views[self.active].timeline;
        let range = t.loop_bounds().map_or(0..0, |(start, end)| start..end + 1);
        Steps {
            range,
            current: t.playhead,
            hours: None,
        }
    }

    fn phone_play(&mut self, ui: &mut Ui, rect: Rect) {
        let forecast = self.phone_model_active();
        let playing = if forecast {
            self.model_playing()
        } else {
            self.views[self.active].timeline.playing
        };
        let ready = !forecast || playing || self.phone_model_times().is_some();
        let name = match (forecast, playing) {
            (true, true) => "Pause model loop",
            (true, false) => "Play model loop",
            (false, true) => "Pause radar loop",
            (false, false) => "Play radar loop",
        };
        let center = rect.center();
        let radius = rect.height().min(rect.width()) * 0.46;
        let accent = crate::workspace_style::playback_action_color(playing);
        let mut color = accent;
        if ready {
            let response = hit(ui, rect, name);
            if response.hovered() || response.has_focus() {
                ui.painter()
                    .circle_filled(center, radius + 2., accent.gamma_multiply(0.28));
            }
            if response.clicked() {
                if forecast {
                    self.toggle_model_loop();
                } else {
                    self.toggle_radar_loop();
                }
                ui.ctx().request_repaint();
            }
        } else {
            color = accent.gamma_multiply(0.42);
        }
        ui.painter().circle_filled(center, radius, color);
        let ink = Color32::BLACK;
        if playing {
            for dx in [-4., 4.] {
                ui.painter().rect_filled(
                    Rect::from_center_size(center + vec2(dx, 0.), vec2(4.5, 16.)),
                    2,
                    ink,
                );
            }
        } else {
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    center + vec2(-5., -9.),
                    center + vec2(10., 0.),
                    center + vec2(-5., 9.),
                ],
                ink,
                Stroke::NONE,
            ));
        }
    }

    pub(super) fn phone_transport(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        accent: Color32,
        show_time: bool,
    ) {
        let play = rect.with_max_x(rect.left() + rect.height());
        self.phone_play(ui, play);
        let light = accent.intensity() < 0.5;
        let mut track = rect.with_min_x(play.right() + 2.);
        // Reserve the same width while paused, buffering and playing. A changing
        // label must never move the rail under a finger during a scrub.
        let radar = !self.phone_model_active();
        let show_state = radar && track.width() >= 174.;
        if show_time || show_state {
            // Reserve enough width for “LIVE · Loop off” as well as the scan count.
            let width = if rect.width() < 260. { 88. } else { 102. };
            let clock = track.with_max_x(track.left() + width);
            if show_time {
                let time = if show_state { clock.with_max_y(clock.center().y + 2.) } else { clock };
                label(ui, time, Align2::CENTER_CENTER, &self.phone_time(),
                    if width < 90. { 12. } else { 14. }, if light { NIGHT } else { TEXT });
            }
            if show_state {
                let view = &self.views[self.active];
                let go_live = !view.timeline.following && !view.timeline.playing;
                let status = if go_live {
                    format!("{} Go live", ph::BROADCAST)
                } else if view.timeline.following && view.timeline.playing && !view.timeline.cut_playback
                    && view.timeline.live_start_frames().len() == 1 {
                    "One scan".into()
                } else if self.autoplay_pending || view.timeline.starting_live_loop {
                    "Buffering".into()
                } else {
                    self.scan_state()
                };
                let line = if show_time { clock.with_min_y(clock.center().y - 2.) } else { clock };
                let size = if width < 90. { 11.5 } else if show_time { 12. } else { 13. };
                label(ui, line, Align2::CENTER_CENTER, &status, size, accent);
                if go_live && hit(ui, clock, "Return to live radar").clicked() {
                    self.apply_palette(PaletteAction::GoLive, ui.ctx());
                }
            }
            track.min.x = clock.right() + 2.;
        }
        let rail = track.shrink2(vec2(9., (track.height() - 5.) * 0.5));
        let dim = if light {
            Color32::from_black_alpha(40)
        } else {
            Color32::from_white_alpha(55)
        };
        ui.painter().rect_filled(rail, 3, dim);
        let mut steps = self.phone_steps();
        if steps.range.is_empty() || rail.width() <= 0. {
            return;
        }
        let forecast = steps.hours.is_some();
        let name = if forecast {
            "Scrub forecast hours"
        } else {
            "Scrub radar scans"
        };
        let id = ui.id().with((name, self.active));
        let response = ui.interact(track, id, Sense::click_and_drag()).named(name);
        // A manual seek exits a rolling radar loop, exposing the full archive.
        // Freeze the original scale until the user's finger leaves the rail.
        if response.drag_started() {
            ui.data_mut(|d| d.insert_temp(id, steps.range.clone()));
        }
        if response.dragged() || response.drag_stopped() {
            if let Some(range) = ui.data(|d| d.get_temp::<Range<usize>>(id)) {
                if !forecast && range.end <= self.views[self.active].timeline.frames.len() {
                    steps.range = range;
                }
            }
        }
        let pointer = response
            .interact_pointer_pos()
            .filter(|_| response.clicked() || response.dragged() || response.drag_stopped())
            .map(|p| steps.index((p.x - rail.left()) / rail.width()));
        let target = pointer.or_else(|| {
            if !response.has_focus() {
                return None;
            }
            ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                    steps.current.checked_sub(1)
                } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                    steps.current.checked_add(1)
                } else {
                    None
                }
            })
        });
        if let Some(index) = target.filter(|index| steps.range.contains(index)) {
            steps.seek(self, index, response.dragged());
            steps.current = index;
            ui.ctx().request_repaint();
        }
        let fraction = if steps.range.len() <= 1 {
            1.
        } else {
            steps.current.saturating_sub(steps.range.start) as f32 / (steps.range.len() - 1) as f32
        };
        let x = egui::lerp(rail.x_range(), fraction.clamp(0., 1.));
        ui.painter().rect_filled(rail.with_max_x(x), 3, accent);
        if !forecast && (2..=12).contains(&steps.range.len()) {
            for i in 0..steps.range.len() {
                let tick = egui::lerp(rail.x_range(), i as f32 / (steps.range.len() - 1) as f32);
                ui.painter().circle_filled(pos2(tick, rail.center().y), 3.5,
                    if tick <= x { accent } else { MUTED });
            }
        }
        let knob = pos2(x, rail.center().y);
        ui.painter()
            .circle_filled(knob, if response.dragged() { 11. } else { 7. }, accent);
        ui.painter()
            .circle_filled(knob, 3., if light { TEXT } else { NIGHT });
    }

    pub(super) fn reel_deck(&mut self, ui: &mut Ui, rect: Rect, accent: Color32) {
        let steps = self.phone_steps();
        let forecast = steps.hours.is_some();
        let zone = self.active_tz();
        let time = self.phone_timestamp();
        let run = forecast
            .then(|| self.phone_model_times())
            .flatten()
            .map(|(_, run)| run);
        let title = if forecast {
            self.phone_model_title()
        } else if !self.views[self.active].timeline.following {
            "ARCHIVED SCAN".into()
        } else {
            "RADAR SCAN".into()
        };
        let detail = if let Some(run) = run {
            format!("Run {}", fmt_date_clock(run, zone))
        } else if forecast {
            String::new()
        } else {
            self.scan_state()
        };
        let date = time.map(|stamp| {
            zone.map_or(stamp.date_naive(), |z| stamp.with_timezone(&z).date_naive())
                .format("%b %-d, %Y")
                .to_string()
        });
        let header = rect.with_max_y(rect.top() + 56.);
        let tint = accent.gamma_multiply(0.11);
        if let Some(date) = date {
            let badge = Rect::from_min_size(header.right_top() + vec2(-92., 2.), vec2(92., 23.));
            ui.painter().rect_filled(badge, 7, tint);
            label(ui, badge, Align2::CENTER_CENTER, &date, 12., TEXT);
        }
        label(
            ui,
            header
                .with_max_x(header.right() - 96.)
                .with_max_y(header.top() + 21.),
            Align2::LEFT_CENTER,
            &title,
            11.5,
            accent,
        );
        let line = header.with_min_y(header.top() + 21.);
        let left = line.with_max_x(line.left() + line.width().min(320.) * 0.48);
        label(
            ui,
            left,
            Align2::LEFT_CENTER,
            &self.phone_time(),
            if line.width() < 320. { 19. } else { 22. },
            TEXT,
        );
        label(
            ui,
            line.with_min_x(left.right() + 1.),
            Align2::RIGHT_CENTER,
            &detail,
            if line.width() < 320. { 11. } else { 12. },
            MUTED,
        );

        let tiles = rect
            .with_min_y(header.bottom() + 3.)
            .with_max_y(rect.bottom() - 64.);
        let window = steps.tiles();
        if window.is_empty() {
            ui.painter().rect_filled(tiles, 12, tint);
            label(
                ui,
                tiles,
                Align2::CENTER_CENTER,
                "Waiting for radar scans",
                13.,
                MUTED,
            );
        }
        let width = (tiles.width() + 5.) / window.len().max(1) as f32;
        for (i, slot) in window.enumerate() {
            let cell = Rect::from_min_size(
                tiles.min + vec2(i as f32 * width, 0.),
                vec2(width - 5., tiles.height()),
            );
            let selected = slot == steps.current;
            let ink = if selected { NIGHT } else { TEXT };
            ui.painter()
                .rect_filled(cell, 12, if selected { accent } else { tint });
            let (clock, caption, name) = if let Some(hours) = &steps.hours {
                let h = hours[slot];
                let clock = run
                    .and_then(|start| self.phone_model_valid_time(start, h))
                    .map(|valid| {
                        zone.map_or_else(
                            || valid.format("%HZ").to_string(),
                            |tz| valid.with_timezone(&tz).format("%-I %p").to_string(),
                        )
                    });
                let lead = format!("+{h} h");
                let (primary, secondary) = match clock {
                    Some(at) => (at, lead),
                    None => (lead, "Lead".into()),
                };
                (primary, secondary, format!("Forecast hour {h}"))
            } else {
                let stamp = self.views[self.active].timeline.frames[slot].date_time();
                let clock = stamp.map_or("—".into(), |at| {
                    zone.map_or_else(
                        || at.format("%H:%M").to_string(),
                        |tz| at.with_timezone(&tz).format("%-I:%M").to_string(),
                    )
                });
                let tag = stamp.map_or("Scan".into(), |at| {
                    zone.map_or("UTC".into(), |tz| {
                        at.with_timezone(&tz).format("%p").to_string()
                    })
                });
                (
                    clock,
                    tag,
                    format!(
                        "Scan {} of {}",
                        slot + 1,
                        self.views[self.active].timeline.frames.len()
                    ),
                )
            };
            let split = cell.center().y + 2.;
            label(
                ui,
                cell.with_min_y(cell.top() + 4.).with_max_y(split),
                Align2::CENTER_CENTER,
                &clock,
                if width < 64. { 13. } else { 15. },
                ink,
            );
            label(
                ui,
                cell.with_min_y(split).with_max_y(cell.bottom() - 4.),
                Align2::CENTER_CENTER,
                &caption,
                11.5,
                if selected { ink } else { MUTED },
            );
            if hit(ui, cell, &name).clicked() {
                steps.seek(self, slot, false);
                ui.ctx().request_repaint();
            }
        }

        let controls = rect.with_min_y(rect.bottom() - 59.);
        let key = |index: usize| {
            let w = controls.width() / 5.;
            Rect::from_min_size(
                controls.min + vec2(index as f32 * w, 0.),
                vec2(w, controls.height()),
            )
        };
        let archive = !forecast && !self.views[self.active].timeline.following;
        let (text, name) = if archive {
            ("Go live", "Go live")
        } else if forecast {
            ("First", "First forecast hour")
        } else {
            ("First", "First scan in loop")
        };
        label(ui, key(0), Align2::CENTER_CENTER, text, 13., accent);
        if hit(ui, key(0), name).clicked() {
            if archive {
                self.apply_palette(PaletteAction::GoLive, ui.ctx());
            } else {
                steps.seek(self, steps.range.start, false);
            }
        }
        for (column, delta, icon, name) in [
            (
                1,
                -1,
                ph::SKIP_BACK,
                if forecast {
                    "Previous forecast hour"
                } else {
                    "Previous scan"
                },
            ),
            (
                3,
                1,
                ph::SKIP_FORWARD,
                if forecast {
                    "Next forecast hour"
                } else {
                    "Next scan"
                },
            ),
        ] {
            let target = steps.current.checked_add_signed(delta);
            // A positive Timeline::step past the last observed scan enters
            // the legacy HRRR tail. Forecasts have a dedicated switch on Reel.
            let timeline = &self.views[self.active].timeline;
            let cut = timeline.cut_playback
                && if delta < 0 {
                    timeline.cut_index > 0
                } else {
                    timeline.cut_index + 1 < timeline.cut_count
                };
            let ready = target.is_some_and(|index| {
                if forecast {
                    steps.range.contains(&index)
                } else {
                    index < timeline.frames.len()
                }
            }) || (!forecast && cut);
            label(
                ui,
                key(column),
                Align2::CENTER_CENTER,
                icon,
                24.,
                if ready { TEXT } else { LINE },
            );
            if ready && hit(ui, key(column), name).clicked() {
                if forecast {
                    if let Some(index) = target {
                        steps.seek(self, index, false);
                    }
                } else {
                    self.views[self.active].timeline.step_cut(delta as i32);
                    self.autoplay_pending = false;
                }
                ui.ctx().request_repaint();
            }
        }
        self.phone_play(ui, key(2));
        let source = AnimationSource::Radar;
        let fps = self.settings.source_animation_speeds.get(source);
        let speed = if forecast {
            self.phone_model_rate().to_owned()
        } else {
            format!("{fps} fps")
        };
        label(
            ui,
            key(4),
            Align2::CENTER_CENTER,
            &speed,
            if forecast { 16. } else { 13. },
            accent,
        );
        if hit(
            ui,
            key(4),
            if forecast {
                "Change model speed"
            } else {
                "Change radar speed"
            },
        )
        .clicked()
        {
            if forecast {
                self.cycle_model_rate();
            } else {
                let next = [1., 2., 5., 10., 15., 20.]
                    .into_iter()
                    .find(|&speed| speed > fps)
                    .unwrap_or(1.);
                self.settings.source_animation_speeds.set(source, next);
                self.settings_checked = None;
                self.request_settings_save();
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reel_shows_active_slot_near_either_end_of_a_live_window() {
        let mut steps = Steps {
            range: 101..109,
            current: 101,
            hours: None,
        };
        assert_eq!(steps.tiles(), 101..106);
        steps.current = 105;
        assert_eq!(steps.tiles(), 103..108);
        steps.current = 108;
        assert_eq!(steps.tiles(), 104..109);
        assert_eq!(steps.index(-0.3), 101);
        assert_eq!(steps.index(1.2), 108);
        steps.range = 0..0;
        assert!(steps.tiles().is_empty());
    }

    #[test]
    fn forecast_scrubbing_uses_native_intervals() {
        let hours = vec![3, 6, 9, 15];
        let steps = Steps {
            range: 0..hours.len(),
            current: 3,
            hours: Some(hours),
        };
        assert_eq!(steps.tiles(), 0..4);
        assert_eq!(steps.hours.as_ref().unwrap()[steps.index(0.63)], 9);
        assert_eq!(steps.hours.as_ref().unwrap()[steps.index(1.)], 15);
    }
}
