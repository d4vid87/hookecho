//! Shared controls for radar detail and settings.
use super::colors;
use crate::theme::glacier;
use egui::{vec2, Align2, Color32, FontId, RichText, Ui};

const SECONDARY: Color32 = Color32::from_rgb(178, 201, 215);
const INK: Color32 = Color32::from_rgb(236, 245, 252);

pub(in crate::app) fn heading(ui: &mut Ui, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(19.0).color(glacier::ACCENT));
        ui.label(RichText::new(title).strong().size(16.0).color(INK));
    });
}

pub(in crate::app) fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(SECONDARY));
}

pub(in crate::app) fn status(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(glacier::ACCENT));
}

pub(in crate::app) fn option(
    ui: &mut Ui,
    width: f32,
    selected: bool,
    name: &str,
    text: &str,
) -> bool {
    let (rect, response) = colors::choice(ui, vec2(width, 44.0), selected, name);
    if width >= 92.0 {
        colors::choice_label(ui, rect, rect.center().y, text, selected);
    } else {
        let ink = if selected { glacier::ACCENT } else { INK };
        ui.painter_at(rect).text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(14.0),
            ink,
        );
    }
    response.clicked()
}

pub(in crate::app) fn timed_tilt(
    ui: &mut Ui, width: f32, selected: bool, label: &str, time: &str, newest: bool,
) -> bool {
    let name = format!("Select elevation {label}");
    let (rect, response) = colors::choice(ui, vec2(width, 46.), selected, &name);
    let painter = ui.painter_at(rect);
    painter.text(rect.center() - vec2(0., 8.), Align2::CENTER_CENTER, label,
        FontId::proportional(14.), if selected { glacier::ACCENT } else { INK });
    painter.text(rect.center() + vec2(0., 9.), Align2::CENTER_CENTER, time,
        FontId::proportional(11.), if newest { crate::workspace_style::NEON_GREEN } else { SECONDARY });
    response.on_hover_text(format!("{label} · {time} UTC")).clicked()
}
