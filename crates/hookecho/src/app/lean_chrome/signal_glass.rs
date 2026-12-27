//! Signal Glass actions share a fixed footprint as scans and feed health change.
use crate::ui::a11y::Named as _;
use crate::workspace_style::Ink;
use egui::{vec2, Align2, Color32, FontId, Painter, Response, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

pub(super) fn amber(ink: Ink) -> Color32 {
    if ink.bg.r() > 160 {
        Color32::from_rgb(125, 70, 0)
    } else {
        Color32::from_rgb(255, 195, 132)
    }
}

fn card(ui: &Ui, res: &Response, ink: Ink, open: bool) -> Painter {
    let p = ui.painter_at(res.rect);
    let card = res.rect.shrink(2.);
    if open || res.hovered() || res.has_focus() {
        p.rect_filled(card, 7, ink.selected());
    }
    if open || res.has_focus() {
        p.rect_stroke(card, 7, Stroke::new(1., ink.accent), StrokeKind::Inside);
    }
    p
}

pub(super) fn replay(
    ui: &Ui,
    res: &Response,
    ink: Ink,
    date: Option<chrono::NaiveDate>,
    open: bool,
) {
    let p = card(ui, res, ink, open);
    let r = res.rect;
    let wide = r.width() >= 108.;
    let x = if wide {
        r.left_center() + vec2(30., 0.)
    } else {
        r.center()
    };
    let align = if wide {
        Align2::LEFT_CENTER
    } else {
        Align2::CENTER_CENTER
    };
    if wide {
        p.text(
            r.left_center() + vec2(14., 0.),
            Align2::CENTER_CENTER,
            ph::CLOCK_COUNTER_CLOCKWISE,
            FontId::proportional(20.),
            ink.text,
        );
        p.text(
            x + vec2(53., -8.),
            Align2::CENTER_CENTER,
            if open { ph::CARET_UP } else { ph::CARET_DOWN },
            FontId::proportional(12.),
            ink.muted(),
        );
    }
    p.text(
        x - vec2(0., 8.),
        align,
        "Replay",
        FontId::proportional(13.),
        ink.text,
    );
    let day = match date {
        Some(d) => d
            .format(if r.width() < 78. {
                "%b %-d"
            } else {
                "%b %-d, %Y"
            })
            .to_string(),
        None => "Past scans".to_owned(),
    };
    p.text(
        x + vec2(0., 9.),
        align,
        day,
        FontId::proportional(11.),
        ink.muted(),
    );
}

pub(in crate::app) fn warnings(
    ui: &mut Ui,
    ink: Ink,
    compact: bool,
    open: bool,
    count: Option<usize>,
    detail: &str,
    hint: &str,
) -> Response {
    let width = if compact { 120. } else { 148. };
    let height = ui.available_height().clamp(40., 68.);
    let (_, res) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let res = res
        .named_hint("Open weather alerts", hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    res.widget_info(|| {
        let label = match count {
            Some(n) => format!("Warnings, {n}, {detail}"),
            None => format!("Warnings, {detail}"),
        };
        egui::WidgetInfo::selected(egui::WidgetType::Button, res.enabled(), open, label)
    });
    let p = card(ui, &res, ink, open);
    let r = res.rect;
    let tone = match count {
        Some(0) => ink.muted(),
        Some(_) => ink.warning,
        None => amber(ink),
    };
    p.vline(
        r.left(),
        r.y_range().shrink(11.),
        Stroke::new(1., ink.border),
    );
    p.text(
        r.left_center() + vec2(18., 0.),
        Align2::CENTER_CENTER,
        ph::WARNING,
        FontId::proportional(20.),
        tone,
    );
    let at = r.left_center() + vec2(34., 0.);
    p.text(
        at - vec2(0., 8.),
        Align2::LEFT_CENTER,
        "Warnings",
        FontId::proportional(13.),
        ink.text,
    );
    let status = match count {
        None => detail.to_owned(),
        Some(n) if n > 999 => format!("999+ · {detail}"),
        Some(n) => format!("{n} · {detail}"),
    };
    let font = if compact && status.len() > 14 {
        10.
    } else {
        11.
    };
    p.text(
        at + vec2(0., 9.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(font),
        tone,
    );
    res
}
