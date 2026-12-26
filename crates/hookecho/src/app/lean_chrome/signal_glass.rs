//! Signal Glass actions share a fixed footprint as scans and feed health change.
use crate::ui::a11y::Named as _;
use crate::workspace_style::Ink;
use egui::{
    vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui,
};
use egui_phosphor::regular as ph;

fn card(
    ui: &Ui,
    res: &Response,
    ink: Ink,
    tone: Color32,
    active: bool,
    illustrated: bool,
) -> (Painter, Pos2) {
    let r = Rect::from_center_size(
        res.rect.center(),
        vec2(res.rect.width(), res.rect.height().min(46.)),
    );
    let p = ui.painter_at(r);
    let hot = res.hovered() || res.has_focus() || active;
    let base = ink
        .surface
        .lerp_to_gamma(tone, if hot { 0.115 } else { 0.045 });
    p.rect_filled(r, 10, base);
    if illustrated {
        let glyph = r.left_center() + vec2(23., 0.);
        // A soft halo, confined to the icon so the labels retain full contrast.
        for i in 0..10 {
            let t = (i + 1) as f32 / 10.;
            p.circle_filled(glyph, 22. - 10. * t, base.lerp_to_gamma(tone, 0.24 * t * t));
        }
    }
    let stroke = if hot {
        Stroke::new(1.6, tone)
    } else {
        Stroke::new(1., base.lerp_to_gamma(tone, 0.43))
    };
    p.rect_stroke(r, 10, stroke, StrokeKind::Inside);
    (
        p,
        r.left_center() + vec2(if illustrated { 46. } else { 7. }, 0.),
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
    let wide = res.rect.width() >= 118.;
    let illustrated = res.rect.width() >= 108.;
    let active = open || date.is_some();
    let (p, origin) = card(ui, res, ink, violet, active, illustrated);
    if illustrated {
        let at = res.rect.left_center() + vec2(23., 0.);
        let stroke = Stroke::new(1.7, violet);
        let arc = (0..=32)
            .map(|i| at + egui::Vec2::angled(-2.86 + 5.47 * i as f32 / 32.) * 11.)
            .collect();
        p.add(Shape::line(arc, stroke));
        p.add(Shape::line(
            vec![
                at + vec2(-10.6, -9.),
                at + vec2(-10.6, -3.),
                at + vec2(-4.6, -3.),
            ],
            stroke,
        ));
        p.add(Shape::convex_polygon(
            vec![
                at + vec2(-2., -4.8),
                at + vec2(5.5, 0.),
                at + vec2(-2., 4.8),
            ],
            violet,
            Stroke::NONE,
        ));
    }
    let title = origin - vec2(0., 8.);
    let text = if active { violet } else { ink.text };
    p.text(
        title,
        Align2::LEFT_CENTER,
        "Replay",
        FontId::proportional(if wide { 14. } else { 12. }),
        text,
    );
    p.text(
        title + vec2(if wide { 55. } else { 47. }, 0.),
        Align2::CENTER_CENTER,
        if open { ph::CARET_UP } else { ph::CARET_DOWN },
        FontId::proportional(11.),
        text,
    );
    let detail = date.map(|day| {
        day.format(if res.rect.right() - origin.x >= 77. {
            "%b %-d, %Y"
        } else {
            "%b %-d"
        })
        .to_string()
    });
    p.text(
        origin + vec2(0., 9.),
        Align2::LEFT_CENTER,
        detail.as_deref().unwrap_or("Past storms"),
        FontId::proportional(if wide { 11.5 } else { 10.5 }),
        violet,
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
    let width = if compact { 116. } else { 158. };
    let height = ui.available_height().clamp(40., 46.);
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
    let (p, origin) = card(ui, &res, ink, tone, open, !compact);
    if !compact {
        let at = res.rect.left_center() + vec2(23., 0.);
        let shield = [
            (0., -13.),
            (11., -9.),
            (11., 1.),
            (9., 6.),
            (5., 10.),
            (0., 14.),
            (-5., 10.),
            (-9., 6.),
            (-11., 1.),
            (-11., -9.),
        ];
        p.add(Shape::convex_polygon(
            shield.map(|(x, y)| at + vec2(x, y)).to_vec(),
            tone.gamma_multiply(0.12),
            Stroke::new(1.5, tone),
        ));
        p.text(
            at - vec2(0., 1.),
            Align2::CENTER_CENTER,
            ph::BELL,
            FontId::proportional(15.),
            tone,
        );
    }
    p.text(
        origin - vec2(0., 8.),
        Align2::LEFT_CENTER,
        "Warnings",
        FontId::proportional(if compact { 12. } else { 14. }),
        if open { tone } else { ink.text },
    );
    let amber = if light {
        Color32::from_rgb(125, 70, 0)
    } else {
        Color32::from_rgb(255, 207, 145)
    };
    p.text(
        origin + vec2(0., 9.),
        Align2::LEFT_CENTER,
        detail,
        FontId::proportional(11.5),
        if count == Some(0) { ink.muted() } else { amber },
    );
    let number = match count {
        None => "–".into(),
        Some(n) if n > 999 => "999+".into(),
        Some(n) => n.to_string(),
    };
    let size = vec2((10. + 7. * number.chars().count() as f32).max(23.), 23.);
    let badge = Rect::from_center_size(res.rect.right_center() - vec2(6. + size.x / 2., 0.), size);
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
