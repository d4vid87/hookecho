//! Direct controls for the radar loop, shared with the full Playback settings.
use super::HookEchoApp;
use crate::settings::AnimationSource;
use crate::theme::glacier;
use crate::ui::a11y::{record_target, Named as _};
use crate::ui::forecast_style as style;
use egui::{vec2, Button, DragValue, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;

impl HookEchoApp {
    pub(super) fn toggle_radar_loop(&mut self) {
        self.autoplay_pending = false;
        self.views[self.active].timeline.toggle_play();
    }

    pub(super) fn quick_playback(&mut self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(style::BASE)
            .stroke(Stroke::new(1., style::EDGE))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .corner_radius(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.;
                ui.horizontal(|ui| {
                    style::section(ui, ph::REPEAT, "Radar loop");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (icon, label, name) = if self.views[self.active].timeline.playing {
                            (ph::PAUSE, "Pause", "Pause loop in Controls")
                        } else {
                            (ph::PLAY, "Play", "Play loop in Controls")
                        };
                        let button = Button::new((
                            RichText::new(icon).size(17.).color(glacier::ON_ACCENT),
                            RichText::new(label).size(14.).color(glacier::ON_ACCENT),
                        ))
                        .fill(crate::workspace_style::playback_action_color(self.views[self.active].timeline.playing))
                        .stroke(Stroke::NONE)
                        .corner_radius(10);
                        if ui.add_sized([94., 44.], button).named(name).clicked() {
                            self.toggle_radar_loop();
                        }
                    });
                });
                ui.separator();
                self.lean_loop_controls(ui);
            });
    }

    pub(super) fn lean_loop_controls(&mut self, ui: &mut Ui) {
        let limit = self.live_loop_limit(self.active);
        let minutes = self.settings.live_loop_minutes;
        let saved = self.settings.live_loop_frames;
        let timeline = &self.views[self.active].timeline;
        let live = timeline.following && !self.lean_national_active();
        // The temporary device budget can be smaller than a saved preference.
        // Browsing Controls must never replace that preference.
        let count = if live {
            timeline.requested_window(minutes, saved)
        } else {
            saved
        }
        .clamp(1, limit);
        let hint = match minutes {
            _ if !live => "Live radar only".into(),
            Some(n) => format!("Last {n} min · Auto"),
            None if saved > limit => format!("Limit {limit} · Set to {saved}"),
            None => format!("Up to {limit} frames"),
        };
        if let Some(frames) = stepper(
            ui,
            "Frames",
            &hint,
            "Frame count",
            count as f32,
            1.0..=limit as f32,
            1.0,
        ) {
            self.settings.live_loop_minutes = None;
            self.settings.live_loop_frames = frames as usize;
            self.lean_loop_window_changed();
            self.settings_checked = None;
            self.request_settings_save();
        }
        let fps = self
            .settings
            .source_animation_speeds
            .get(AnimationSource::Radar);
        if let Some(speed) = stepper(
            ui,
            "Speed",
            "Frames per second",
            "Playback speed",
            fps,
            0.5..=20.0,
            0.5,
        ) {
            self.settings
                .source_animation_speeds
                .set(AnimationSource::Radar, speed);
            self.settings_checked = None;
            self.request_settings_save();
        }
    }

    pub(super) fn lean_loop_presets(&mut self, ui: &mut Ui) {
        ui.strong("Live loop length");
        let before = self.settings.live_loop_minutes;
        ui.horizontal_wrapped(|ui| {
            for (minutes, label) in [
                (Some(15), "15 min"),
                (Some(30), "30 min"),
                (Some(60), "60 min"),
                (None, "Frames"),
            ] {
                let selected = before == minutes;
                ui.selectable_value(&mut self.settings.live_loop_minutes, minutes, label)
                    .named_toggle(label, selected);
            }
        });
        if before != self.settings.live_loop_minutes {
            self.lean_loop_window_changed();
            self.settings_checked = None;
            self.request_settings_save();
        }
        if self.lean_national_active() || !self.views[self.active].timeline.following {
            ui.small("The frame count applies to live local radar.");
        }
    }
}

// Keep the numeric field editable for large loops. Commit a frame-count drag
// on release so one gesture makes one request for any missing scans.
fn stepper(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    name: &str,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
) -> Option<f32> {
    let (min, max) = range.into_inner();
    let draft = ui.make_persistent_id(("playback_drag", name));
    let mut next = value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let field = (ui.available_width() - 222.).clamp(50., 76.);
        let labels = (ui.available_width() - field - 98.).max(1.);
        let caption = ui
            .allocate_ui_with_layout(
                vec2(labels, 44.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(labels);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add_space(3.0);
                    let label = ui.label(
                        RichText::new(if title == "Frames" {
                            "Loop length"
                        } else {
                            title
                        })
                        .strong()
                        .size(15.0),
                    );
                    ui.label(
                        RichText::new(hint)
                            .size(if labels >= 116. { 13. } else { 12. })
                            .color(style::MUTED),
                    );
                    label.id
                },
            )
            .inner;
        let button = |glyph: &'static str| {
            Button::new(RichText::new(glyph).size(18.0).color(glacier::ACCENT))
                .min_size(vec2(44.0, 44.0))
                .stroke(Stroke::NONE)
                .corner_radius(8)
        };
        let down = ui
            .add_enabled(value > min, button(ph::MINUS))
            .named(&format!("Decrease {title}"))
            .clicked();
        if let Some(pending) = ui.data_mut(|d| d.remove_temp::<f32>(draft)) {
            next = pending;
        }
        let edit = ui
            .scope(|ui| {
                ui.spacing_mut().interact_size = vec2(field, 44.0);
                ui.spacing_mut().button_padding.x = 3.;
                ui.style_mut().drag_value_text_style = egui::TextStyle::Heading;
                ui.visuals_mut().override_text_color = Some(style::INK);
                let resting = &mut ui.visuals_mut().widgets.inactive;
                resting.weak_bg_fill = glacier::TINT;
                resting.bg_stroke = Stroke::NONE;
                ui.add(
                    DragValue::new(&mut next)
                        .range(min..=max)
                        .speed(step * 0.2)
                        .max_decimals(if step < 1.0 { 1 } else { 0 })
                        .update_while_editing(false),
                )
                .labelled_by(caption)
            })
            .inner;
        record_target(&edit, name);
        let up = ui
            .add_enabled(value < max, button(ph::PLUS))
            .named(&format!("Increase {title}"))
            .clicked();
        if up || down {
            next = value + if up { step } else { -step };
        }
        let next = ((next / step).round() * step).clamp(min, max);
        if edit.dragged() {
            ui.data_mut(|d| d.insert_temp(draft, next));
            return None;
        }
        (next != value && (up || down || edit.drag_stopped() || edit.changed())).then_some(next)
    })
    .inner
}
