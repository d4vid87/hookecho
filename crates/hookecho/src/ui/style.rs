//! The one place the floating chrome gets its look and its position from.
//!
//! Desktop and mobile share the same glass-card language, so the frame builders live here rather
//! than in `app::mobile` (where desktop used to import them from). The `LANE_*` constants are the
//! other half: every floating surface anchors to a named lane instead of a hand-picked offset, so
//! two panels can't quietly land on top of each other.
//!
//! Two window idioms exist and both are fine:
//! - **Floating chrome** — `egui::Area` + [`glass`], anchored to a `LANE_*` offset. Map-first, no
//!   title bar, no drag. Everything in the always-on-screen layer uses this.
//! - **Tool window** — `crate::ui::phone_surface(egui::Window::new(..))`, titled, draggable, closable.
//!   Everything summoned on demand (soundings, settings, palette editor) uses this.

use egui::{vec2, Color32, Frame, Margin, RichText, Stroke};

/// Radar Zeta accents: orange for the active/live radar chrome, blue for actions.
pub const ZETA_ORANGE: Color32 = Color32::from_rgb(0xF2, 0xA0, 0x33);
pub const ZETA_BLUE: Color32 = Color32::from_rgb(0x2D, 0x9C, 0xDB);
/// Reserved for live/recording semantics only — the theme accent is the accent.
pub const ZETA_GREEN: Color32 = Color32::from_rgb(0x3D, 0xD5, 0x6B);

pub const ZETA_CONTROL_HEIGHT: f32 = 36.0;

pub fn zeta_control_height(ui: &egui::Ui) -> f32 {
    if cfg!(target_os = "android") || ui.ctx().content_rect().width() < 600.0 { 44.0 }
    else { ZETA_CONTROL_HEIGHT }
}

/// A common surface and rhythm for the radar workspace's floating controls.
pub fn zeta_glass(ui: &egui::Ui) -> Frame {
    glass(ui, 242)
        .corner_radius(14.0)
        .inner_margin(Margin::symmetric(8, 8))
        .shadow(egui::epaint::Shadow {
            offset: [0, 3], blur: 12, spread: 0,
            color: Color32::from_black_alpha(40),
        })
}

pub fn zeta_controls(ui: &mut egui::Ui) {
    let height = zeta_control_height(ui);
    ui.style_mut().text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(FONT_BASE));
    ui.spacing_mut().interact_size = vec2(height, height);
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    ui.spacing_mut().button_padding = vec2(10.0, 6.0);
    let visuals = ui.visuals_mut();
    for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered,
        &mut visuals.widgets.active, &mut visuals.widgets.open] {
        widget.corner_radius = 9.into();
    }
}

pub fn zeta_chip(ui: &mut egui::Ui, text: &str, width: f32, active: bool) -> egui::Response {
    let height = zeta_control_height(ui);
    ui.add(egui::Button::new(RichText::new(text).size(FONT_BASE))
        .min_size(vec2(width, height))
        .selected(active)
        .corner_radius(9.0))
}

/// Type scale for chrome text.
pub const FONT_SM: f32 = 11.0;
pub const FONT_BASE: f32 = 13.0;
pub const FONT_LG: f32 = 16.0;
pub const FONT_TITLE: f32 = 20.0;

/// Corner radii: `SM` for chips and buttons, `LG` for cards and panels.
pub const RADIUS_SM: f32 = 9.0;
pub const RADIUS_LG: f32 = 18.0;

/// Fill shared by every glass card, before the per-call alpha.
pub const CARD_FILL: (u8, u8, u8) = (0, 0, 0);

// ---------- Anchor lanes ----------
// Top edge, CENTER_TOP: banners sit above the search pill.
pub const LANE_TOP_BANNER: f32 = 8.0;
// Right edge, RIGHT_TOP: the control column is outermost, panels open inboard of it, and
// status badges stack below both.
pub const LANE_RIGHT_CONTROLS: egui::Vec2 = vec2(-14.0, 44.0);
pub const LANE_RIGHT_PANEL: egui::Vec2 = vec2(-74.0, 44.0);
pub const LANE_RIGHT_BADGE_X: f32 = -14.0;
/// First free y below a control column of `buttons` 44 px buttons.
pub fn lane_right_badge_y(buttons: usize) -> f32 {
    LANE_RIGHT_CONTROLS.y + buttons as f32 * 50.0 + 8.0
}
// Bottom edge.
pub const LANE_BOTTOM_CHIP: f32 = -8.0;
/// The chase HUD sits above the bottom edge.
pub const LANE_BOTTOM_CHASE: f32 = -92.0;

/// Translucent card used by the floating bars, in the current theme's colors.
///
/// The fill used to be a hardcoded near-black, which meant the light themes (Light)
/// painted dark cards full of dark text over a light map. Reading `ui.visuals()` keeps it honest
/// without plumbing a `Theme` through every call site — `theme::apply` has already put the
/// palette there.
pub fn glass(ui: &egui::Ui, alpha: u8) -> Frame {
    let base = ui.visuals().panel_fill;
    let fill = if base == Color32::BLACK { base } else { Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha) };
    let edge = ui.visuals().window_stroke.color;
    Frame::new()
        .fill(fill)
        .corner_radius(RADIUS_LG)
        .inner_margin(Margin::symmetric(12, 9))
        .stroke(Stroke::new(1.0, edge))
}

/// Theme-aware glass for dialogs and drawers. One frame keeps every app-owned window readable
/// across dark, light, OLED, coloured and high-contrast themes.
pub fn window(ctx: &egui::Context) -> Frame {
    let style = ctx.style_of(ctx.theme());
    let dark = style.visuals.dark_mode;
    let base = style.visuals.window_fill;
    let alpha = if base == Color32::BLACK || style.visuals.window_stroke.width > 1.0 {
        255
    } else {
        228
    };
    Frame::window(&style)
        .fill(Color32::from_rgba_unmultiplied(
            base.r(),
            base.g(),
            base.b(),
            alpha,
        ))
        .stroke(style.visuals.window_stroke)
        .corner_radius(RADIUS_LG)
        .shadow(if dark {
            style.visuals.window_shadow
        } else {
            style.visuals.popup_shadow
        })
}

/// A ~44px rounded-square chrome button holding one Phosphor glyph.
pub fn square_btn(ui: &mut egui::Ui, glyph: &str, active: bool, accent: Color32) -> egui::Response {
    // The inactive fill has to be a dark chip, not a near-transparent white wash: these buttons
    // float over the map, and a pale glyph on a 20/255 white fill disappears completely over the
    // light and satellite basemaps.
    let (fg, bg) = if active {
        (Color32::BLACK, accent)
    } else {
        let (r, g, b) = CARD_FILL;
        (
            Color32::from_gray(238),
            Color32::from_rgba_unmultiplied(r, g, b, 200),
        )
    };
    ui.add(
        egui::Button::new(RichText::new(glyph).size(FONT_TITLE).color(fg))
            .min_size(vec2(44.0, 44.0))
            .fill(bg)
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            ))
            .corner_radius(13.0),
    )
}

/// Full-width, keyboard-accessible settings switch.
pub(crate) fn toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    use crate::ui::a11y::Named;
    let mut response = ui
        .add_sized(
            egui::vec2(ui.available_width(), 38.0),
            egui::Button::new("").frame(false),
        )
        .named_toggle(label, *value);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let rect = response.rect;
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        ui.visuals().text_color(),
    );
    ui.painter().text(
        rect.right_center(),
        egui::Align2::RIGHT_CENTER,
        if *value {
            egui_phosphor::regular::TOGGLE_RIGHT
        } else {
            egui_phosphor::regular::TOGGLE_LEFT
        },
        egui::FontId::proportional(28.0),
        if *value {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().weak_text_color()
        },
    );
    response
}

#[cfg(test)]
mod switch_tests {
    #[test]
    fn settings_switch_toggles_and_reports_changes() {
        let ctx = egui::Context::default();
        let mut value = false;
        let mut pos = egui::Pos2::ZERO;
        let mut frame = |events| {
            let mut changed = false;
            let _ = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = super::toggle(ui, &mut value, "Radar");
                    pos = response.rect.center();
                    changed = response.changed();
                },
            );
            (value, changed, pos)
        };
        let (_, changed, pos) = frame(vec![]);
        assert!(!changed);
        for expected in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]);
            let (value, changed, _) = frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]);
            assert_eq!(value, expected);
            assert!(changed);
        }
    }
}
