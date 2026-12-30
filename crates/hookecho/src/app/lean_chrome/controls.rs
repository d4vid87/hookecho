//! Quick actions for the active map. Only playback controls change values in place.
use super::{glacier, ControlsPage, HookEchoApp};
use crate::ui::{a11y::Named as _, forecast_style as style};
use egui::{vec2, Align2, Button, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

impl HookEchoApp {
    pub(super) fn controls_home(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        page: &mut Option<ControlsPage>,
    ) {
        let national = self.lean_national_active();
        let analysis = self.analyst_open;
        let original = !self.settings.layout.experience() || self.embed;
        if original {
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let half = (width - ui.spacing().item_spacing.x) * 0.5;
                if !national {
                    let code = self.views[self.active]
                        .site
                        .as_deref()
                        .filter(|_| half >= 175.);
                    let label = code.map(|id| format!("Radar sites  ·  {id}"));
                    if shortcut(
                        ui,
                        half,
                        ph::BROADCAST,
                        "Radar sites",
                        label.as_deref(),
                        style::ACCENT,
                    ) {
                        self.site_dialog = Some(Default::default());
                        *page = None;
                    }
                }
                if shortcut(
                    ui,
                    if national { width } else { half },
                    ph::MAGNIFYING_GLASS,
                    "Find a location",
                    None,
                    style::ACCENT,
                ) {
                    self.open_lean_location(None);
                    *page = None;
                }
            });
        }
        if original && self.lean_warning_shortcut(ui) {
            *page = None;
        }
        if !national {
            if original {
                self.quick_playback(ui);
            } else {
                self.lean_loop_controls(ui);
            }
        }
        if analysis {
            self.radar_recovery(ui);
            self.lean_analysis_controls(ui, ctx);
        }

        // The Studio ribbon leaves less vertical room. Keep preferences reachable
        // below the loop and warning even at the full 440-point drawer width.
        if original && !analysis && (ui.available_width() < 440. || self.chrome_rect.height() < 850.) {
            ui.horizontal(|ui| {
                let half = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                let monitor = ui
                    .add_enabled_ui(self.can_monitor(), |ui| {
                        shortcut(
                            ui,
                            half,
                            ph::MONITOR_PLAY,
                            "Monitor mode",
                            None,
                            crate::workspace_style::MIDNIGHT_ACCENT,
                        )
                    })
                    .inner;
                if monitor {
                    self.start_monitor();
                    *page = None;
                }
                if shortcut(
                    ui,
                    half,
                    ph::PALETTE,
                    "Choose map and radar colors",
                    Some("Map & colors"),
                    style::ACCENT,
                ) {
                    *page = Some(ControlsPage::MapColors {
                        from_display: false,
                    });
                }
            });
        } else if !analysis || original {
            group(ui, |ui| {
                if !analysis {
                    let ready = self.can_monitor();
                    let hint = if ready {
                        "Full-screen radar with rotating alerts"
                    } else {
                        "Switch to live radar to use this view"
                    };
                    let monitor = ui
                        .add_enabled_ui(ready, |ui| {
                            destination(
                                ui,
                                ph::MONITOR_PLAY,
                                crate::workspace_style::MIDNIGHT_ACCENT,
                                "Monitor mode",
                                hint,
                                "Monitor mode",
                                None,
                            )
                        })
                        .inner;
                    if monitor {
                        self.start_monitor();
                        *page = None;
                    }
                    if original {
                        divider(ui);
                    }
                }
                if original && self.map_colors_shortcut(ui) {
                    *page = Some(ControlsPage::MapColors {
                        from_display: false,
                    });
                }
            });
        }
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let tour = (width * 0.55).max(147.).min(width * 0.58);
            let settings = width - tour - ui.spacing().item_spacing.x;
            if shortcut(ui, settings, ph::GEAR, "Settings", None, style::MUTED) {
                *page = Some(ControlsPage::Settings);
            }
            if shortcut(ui, tour, ph::LAYOUT, "Layout & theme", None, style::GOLD) {
                *page = None;
                self.tour.start();
            }
        });
        ui.horizontal(|ui| {
            let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            if shortcut(ui, w, ph::CROSSHAIR, "Field mode", None, crate::workspace_style::MIDNIGHT_ACCENT) {
                *page = Some(ControlsPage::Field);
            }
            if shortcut(ui, w, ph::VIDEO_CAMERA, "Studio", None, style::ACCENT) {
                *page = Some(ControlsPage::Studio);
            }
        });
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        if shortcut(ui, ui.available_width(), ph::BROADCAST, "Broadcast Mode ↗", None, style::ACCENT) {
            self.open_broadcast_mode(false);
        }
    }
}

pub(super) fn settings_index(ui: &mut Ui, page: &mut Option<ControlsPage>) {
    group(ui, |ui| {
        for (target, icon, tint, description) in [
            (
                ControlsPage::Playback,
                ph::REPEAT,
                style::ACCENT,
                "Loop duration, speed and end pause",
            ),
            (
                ControlsPage::Display,
                ph::STACK,
                crate::workspace_style::MIDNIGHT_ACCENT,
                "Map, radar appearance and motion",
            ),
            (
                ControlsPage::WarningPreferences,
                ph::BELL,
                style::GOLD,
                "Storm tracks and warning sounds",
            ),
        ] {
            if target != ControlsPage::Playback {
                divider(ui);
            }
            if destination(
                ui,
                icon,
                tint,
                target.title(),
                description,
                target.title(),
                None,
            ) {
                *page = Some(target);
            }
        }
    });
}

fn shortcut(
    ui: &mut Ui,
    width: f32,
    icon: &str,
    name: &str,
    text: Option<&str>,
    tint: Color32,
) -> bool {
    let compact = width < 158.;
    let button = Button::new((
        RichText::new(icon).size(19.).color(tint),
        RichText::new(text.unwrap_or(name)).size(if compact { 13. } else { 14. }),
    ))
    .gap(if compact { 4. } else { 8. })
    .wrap()
    .corner_radius(10);
    ui.add_sized([width, 46.], button).named(name).clicked()
}

fn group(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(style::PANEL)
        .corner_radius(12)
        .stroke(Stroke::new(1., style::EDGE))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            body(ui);
        });
}

fn divider(ui: &mut Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().hline(
        line.left() + 55. ..=line.right() - 12.,
        line.center().y,
        Stroke::new(1., style::EDGE),
    );
}

/// One focusable target for each row, including the optional palette preview.
pub(super) fn destination(
    ui: &mut Ui,
    icon: &str,
    tint: Color32,
    title: &str,
    detail: &str,
    name: &str,
    preview: Option<(wxdata::level2::Moment, &'static str)>,
) -> bool {
    let width = ui.available_width();
    let preview = preview.filter(|_| width >= 334.);
    let content = (width - 88. - if preview.is_some() { 85. } else { 0. }).max(1.);
    let hint = ui.painter().layout(
        detail.to_owned(),
        FontId::proportional(13.),
        style::MUTED,
        content,
    );
    let height = (hint.size().y + 43.).max(62.);
    let (row, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let response = response
        .named(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(row);
    let focused = response.has_focus() || response.hovered();
    let fill = if response.is_pointer_button_down_on() {
        glacier::SELECTED
    } else if focused {
        glacier::TINT
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if focused {
        Stroke::new(1., style::ACCENT)
    } else {
        Stroke::NONE
    };
    p.rect(row, 10, fill, stroke, StrokeKind::Inside);
    let badge = row.left_center() + vec2(28., 0.);
    p.rect_filled(
        Rect::from_center_size(badge, vec2(34., 34.)),
        10,
        tint.gamma_multiply(0.13),
    );
    p.text(
        badge,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(21.),
        tint,
    );
    p.text(
        row.min + vec2(55., 11.),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(16.),
        style::INK,
    );
    p.galley(row.min + vec2(55., 33.), hint, style::MUTED);
    if let Some((moment, palette)) = preview {
        let strip = Rect::from_center_size(row.right_center() - vec2(70., 0.), vec2(74., 10.));
        super::colors::color_strip(ui, strip, moment, palette);
    }
    p.text(
        row.right_center() - vec2(19., 0.),
        Align2::CENTER_CENTER,
        ph::CARET_RIGHT,
        FontId::proportional(17.),
        style::MUTED,
    );
    response.clicked()
}
