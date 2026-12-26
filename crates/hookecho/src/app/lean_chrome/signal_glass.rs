//! Signal Glass actions share a fixed footprint as scans and feed health change.
use super::artwork::Tile;
use crate::ui::a11y::Named as _;
use crate::workspace_style::Ink;
use egui::{vec2, Align2, Color32, FontId, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

fn card(
    ui: &Ui,
    res: &Response,
    ink: Ink,
    tone: Color32,
    active: bool,
    tile: Tile,
    reserve: f32,
) -> (Painter, Rect) {
    let r = res.rect;
    let size = (r.height() - 8.).min(r.width() - reserve - 8.).max(24.);
    let p = ui.painter_at(r);
    let hot = res.hovered() || res.has_focus() || active;
    let base = ink
        .surface
        .lerp_to_gamma(tone, if hot { 0.115 } else { 0.045 });
    p.rect_filled(r, 15, base);
    let stroke = if hot {
        Stroke::new(1.6, tone)
    } else {
        Stroke::new(1., base.lerp_to_gamma(tone, 0.43))
    };
    p.rect_stroke(r, 15, stroke, StrokeKind::Inside);
    let at = if reserve > 0. {
        r.left_center() + vec2(4. + size / 2., 0.)
    } else {
        r.center()
    };
    if !tile.paint(ui, Rect::from_center_size(at, vec2(size, size))) {
        let glyph = if matches!(tile, Tile::Replay) {
            ph::CLOCK_COUNTER_CLOCKWISE
        } else {
            ph::BELL
        };
        p.text(
            at,
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(19.),
            tone,
        );
    }
    (
        p,
        r.with_min_x(r.left() + size + 4.)
            .with_max_x(r.right() - 4.),
    )
}

pub(super) fn replay(
    ui: &Ui,
    res: &Response,
    ink: Ink,
    date: Option<chrono::NaiveDate>,
    open: bool,
) {
    let violet = if ink.bg.r() > 160 {
        Color32::from_rgb(91, 55, 148)
    } else {
        Color32::from_rgb(201, 178, 255)
    };
    let wide = res.rect.width() >= 116.;
    let (p, info) = card(
        ui,
        res,
        ink,
        violet,
        open || date.is_some(),
        Tile::Replay,
        if wide { 48. } else { 0. },
    );
    if wide {
        if let Some(day) = date {
            p.text(
                info.center(),
                Align2::CENTER_CENTER,
                day.format("%b %-d\n%Y"),
                FontId::proportional(if info.width() < 60. { 12. } else { 14. }),
                violet,
            );
        } else {
            p.text(
                info.center(),
                Align2::CENTER_CENTER,
                if open { ph::CARET_UP } else { ph::CARET_DOWN },
                FontId::proportional(18.),
                violet,
            );
        }
    }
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
    let light = ink.bg.r() > 160;
    let coral = if light {
        Color32::from_rgb(166, 48, 43)
    } else {
        Color32::from_rgb(255, 149, 130)
    };
    let tone = if count == Some(0) { ink.muted() } else { coral };
    let (p, info) = card(
        ui,
        &res,
        ink,
        tone,
        open,
        Tile::Warnings,
        if compact { 63. } else { 74. },
    );
    let amber = if light {
        Color32::from_rgb(125, 70, 0)
    } else {
        Color32::from_rgb(255, 207, 145)
    };
    p.text(
        info.center() + vec2(0., 11.),
        Align2::CENTER_CENTER,
        detail,
        FontId::proportional(if compact { 10.5 } else { 12.5 }),
        if count == Some(0) { ink.muted() } else { amber },
    );
    let number = match count {
        None => "–".into(),
        Some(n) if n > 999 => "999+".into(),
        Some(n) => n.to_string(),
    };
    let size = vec2(
        (10. + 7. * number.chars().count() as f32).max(24.),
        (height - 24.).min(24.),
    );
    let badge = Rect::from_center_size(info.center() - vec2(0., 9.), size);
    p.rect_filled(badge, 12, tone);
    p.text(
        badge.center(),
        Align2::CENTER_CENTER,
        number,
        FontId::proportional(12.5),
        ink.bg,
    );
    res
}
