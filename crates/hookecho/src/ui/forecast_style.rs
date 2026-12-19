//! Shared controls for the point forecast drawers.
use super::a11y::Named as _;
use crate::theme::glacier;
use egui::{vec2, Color32, Frame, RichText, Stroke, Ui};

pub(crate) use glacier::ACCENT;
pub(crate) const INK: Color32 = Color32::from_rgb(241, 246, 255);
pub(crate) const MUTED: Color32 = Color32::from_rgb(175, 195, 217);
pub(crate) const PANEL: Color32 = Color32::from_rgb(22, 38, 56);
pub(crate) const EDGE: Color32 = Color32::from_rgb(44, 67, 90);
pub(crate) const BASE: Color32 = Color32::from_rgb(14, 25, 39);
pub(crate) const GOLD: Color32 = Color32::from_rgb(255, 196, 117);
pub(crate) const MINT: Color32 = Color32::from_rgb(103, 225, 188);

pub(crate) fn apply(ui: &mut Ui) {
    glacier::apply(ui);
    ui.spacing_mut().item_spacing = egui::Vec2::splat(glacier::GAP);
    ui.spacing_mut().interact_size.y = 32.;
    let v = ui.visuals_mut();
    v.dark_mode = true;
    v.override_text_color = Some(INK);
    v.extreme_bg_color = Color32::from_rgb(9, 18, 30);
    v.faint_bg_color = PANEL;
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.noninteractive.bg_stroke.color = EDGE;
    v.widgets.inactive.bg_fill = PANEL;
    v.widgets.inactive.weak_bg_fill = PANEL;
    v.widgets.inactive.bg_stroke = Stroke::new(1., glacier::EDGE);
    v.widgets.hovered.weak_bg_fill = glacier::SELECTED;
    v.widgets.hovered.bg_fill = glacier::SELECTED;
    v.hyperlink_color = ACCENT;
}

pub(crate) fn section(ui: &mut Ui, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(19.).color(ACCENT));
        ui.label(RichText::new(title).size(16.).strong().color(INK));
    });
}

pub(crate) fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(13.).color(MUTED));
}

pub(crate) fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(11)
        .inner_margin(if ui.available_width() < 365. {
            super::m3::SP_2 as i8
        } else {
            glacier::PANEL_PADDING
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

pub(crate) fn tabs(ui: &mut Ui, labels: &[&str], index: usize) -> Option<usize> {
    let mut change = None;
    Frame::new()
        .fill(Color32::from_rgb(7, 16, 28))
        .corner_radius(10)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.horizontal(|ui| {
                let width = (ui.available_width() + 2.) / labels.len() as f32 - 2.;
                for (i, &label) in labels.iter().enumerate() {
                    let selected = index == i;
                    let text = RichText::new(label)
                        .size(if width < 80. { 12.5 } else { 14. })
                        .color(if selected { glacier::ON_ACCENT } else { MUTED });
                    let mut button = egui::Button::new(text)
                        .corner_radius(7)
                        .stroke(Stroke::NONE);
                    if selected {
                        button = button.fill(ACCENT);
                    } else {
                        button = button.frame_when_inactive(false);
                    }
                    if ui
                        .add_sized([width, 36.], button)
                        .named_toggle(label, selected)
                        .clicked()
                    {
                        change = Some(i);
                    }
                }
            });
        });
    change
}

pub(crate) fn action(ui: &mut Ui, icon: &str, label: &str, enabled: bool) -> bool {
    let text = RichText::new(format!("{icon}   {label}"))
        .size(14.)
        .strong()
        .color(glacier::ON_ACCENT);
    ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(8)
            .min_size(vec2(ui.available_width(), 40.)),
    )
    .named(label)
    .clicked()
}

/// Short readings in equal columns. Keep the units attached to their values.
pub(crate) fn metrics(ui: &mut Ui, items: &[(&str, &str, Color32)]) {
    if items.is_empty() {
        return;
    }
    card(ui, |ui| {
        let compact = ui.available_width() / (items.len() as f32) < 110.;
        ui.columns(items.len(), |cols| {
            for (col, &(label, value, color)) in cols.iter_mut().zip(items) {
                col.spacing_mut().item_spacing.y = 3.;
                col.label(
                    RichText::new(label)
                        .size(if compact { 12. } else { 13. })
                        .color(MUTED),
                );
                col.label(
                    RichText::new(value)
                        .size(if compact { 16. } else { 19. })
                        .strong()
                        .color(color),
                );
            }
        });
    });
}
