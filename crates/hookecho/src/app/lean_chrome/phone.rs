//! Touch-first layouts. Keep the real radar panes and all tools in one application.
//! Sheets replace the dock while open, so gestures still reach the exposed map.
use super::*;
use crate::workspace_style::{Colorway, PhoneLayout as Phone};
use egui::{pos2, vec2, Align2, Color32, Context, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use presets::cells;

mod compare;
mod sheets;
mod surfaces;
mod transport;
use sheets::{Action, Sheet};

const NIGHT: Color32 = Color32::from_rgb(9, 19, 31);
const PANEL: Color32 = Color32::from_rgb(14, 31, 47);
const TEXT: Color32 = Color32::from_rgb(243, 248, 255);
const MUTED: Color32 = Color32::from_rgb(179, 201, 224);
const LINE: Color32 = Color32::from_rgb(49, 75, 98);

#[derive(Clone, Copy)]
struct Paint {
    bg: Color32,
    ink: Color32,
    muted: Color32,
    accent: Color32,
    line: Color32,
}

fn paint(layout: Phone, theme: Colorway) -> Paint {
    let c = theme.ink();
    if layout == Phone::Beacon {
        let white = Color32::from_rgb(245, 248, 251);
        return Paint {
            bg: white.lerp_to_gamma(c.accent, 0.025),
            ink: NIGHT,
            muted: Color32::from_rgb(68, 87, 110),
            accent: if theme == Colorway::Signal {
                layout.accent()
            } else {
                c.accent.lerp_to_gamma(NIGHT, 0.62)
            },
            line: Color32::from_rgb(204, 216, 228),
        };
    }
    let default = theme == Colorway::Signal;
    Paint {
        bg: if default {
            match layout {
                Phone::Reel => Color32::from_rgb(21, 24, 44),
                Phone::Cove => PANEL,
                _ => NIGHT,
            }
        } else if c.surface.intensity() > 0.65 {
            // Keep a dark surround on the map even with a paper theme.
            c.text
        } else {
            c.surface
        },
        ink: TEXT,
        muted: MUTED,
        accent: if default {
            layout.accent()
        } else {
            c.accent.lerp_to_gamma(
                TEXT,
                if c.accent.intensity() < 0.5 {
                    0.55
                } else {
                    0.08
                },
            )
        },
        line: LINE,
    }
}

pub(super) fn preview_ink(layout: Phone, theme: Colorway) -> crate::workspace_style::Ink {
    let p = paint(layout, theme);
    crate::workspace_style::Ink {
        bg: p.bg,
        surface: p.bg.lerp_to_gamma(p.ink, 0.05),
        accent: p.accent,
        text: p.ink,
        border: p.line,
        secondary: p.accent,
        warning: if layout == Phone::Beacon {
            Color32::from_rgb(182, 26, 48)
        } else {
            Color32::from_rgb(255, 148, 129)
        },
    }
}

fn label(ui: &Ui, r: Rect, align: Align2, s: &str, size: f32, c: Color32) {
    if r.width() <= 0. || r.height() <= 0. {
        return;
    }
    let mut job =
        egui::text::LayoutJob::simple_singleline(s.to_owned(), FontId::proportional(size), c);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let at = align.align_size_within_rect(galley.size(), r).min;
    ui.painter_at(r).galley(at, galley, c);
}

fn hit(ui: &mut Ui, r: Rect, name: &str) -> egui::Response {
    let res = ui
        .interact(r, ui.id().with(name), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .named(name);
    if res.has_focus() || res.is_pointer_button_down_on() {
        ui.painter().rect_stroke(
            r.shrink(1.),
            12,
            Stroke::new(1.5, MUTED),
            StrokeKind::Inside,
        );
    }
    res
}

fn handset(width: f32, height: f32, touch: bool) -> bool {
    width < 600. || (touch && height < 600. && width < 1000.)
}

impl HookEchoApp {
    pub(super) fn supports_phone_layouts(&self) -> bool {
        LIGHTWEIGHT_VIEWER && !self.embed && !crate::family_hub() && program_output().is_none()
    }

    pub(in crate::app) fn phone_mode(&self, ctx: &Context) -> bool {
        self.supports_phone_layouts()
            && (self.settings.phone_on_desktop || Self::handset_screen(ctx))
    }

    pub(super) fn handset_screen(ctx: &Context) -> bool {
        let r = ctx.content_rect();
        #[cfg(target_arch = "wasm32")]
        let touch = {
            static TOUCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *TOUCH.get_or_init(|| {
                web_sys::window().is_some_and(|w| {
                    // Some mobile browsers report zero touch points even in touch mode.
                    w.navigator().max_touch_points() > 0
                        || w.match_media("(pointer: coarse)")
                            .ok()
                            .flatten()
                            .is_some_and(|query| query.matches())
                })
            })
        };
        #[cfg(not(target_arch = "wasm32"))]
        let touch = cfg!(target_os = "android");
        handset(r.width(), r.height(), touch)
    }

    pub(in crate::app) fn apply_phone_layout(&mut self, ctx: &Context, chosen: Phone) {
        let previous = self.settings.phone_layout;
        self.settings.phone_layout = chosen;
        if !self.phone_active {
            // A desktop comparison can have four panes even when the saved phone
            // layout is Cove. Enter the selected layout with its own pane count.
            self.phone_compare(ctx, if chosen == Phone::Tandem { 2 } else { 1 });
        } else if !self.lean_national_active() && !self.comparing_forecast() {
            if chosen == Phone::Tandem && !self.analysis_grid() {
                self.phone_compare(ctx, 2);
            } else if chosen != previous && chosen != Phone::Tandem && self.analysis_grid() {
                self.phone_compare(ctx, 1);
            }
        }
        self.request_settings_save();
        ctx.request_repaint();
    }

    pub(super) fn phone_chrome(
        &mut self,
        ctx: &Context,
        root: &mut Ui,
        map: Rect,
        page: &mut Option<ControlsPage>,
    ) -> Rect {
        let empty = Rect::from_min_size(map.left_bottom(), vec2(map.width(), 0.));
        if page.is_some()
            || self.weather_layers.open
            || self.lean_warnings.location_open
            || self.forecast_tools.open
            || self.drawer.is_open()
            || self.map_tools_active()
            || self.site_dialog.is_some()
            || self.map_margin_open()
        {
            return empty;
        }

        let layout = self.settings.phone_layout;
        let grid = self.analysis_grid();
        let national = self.lean_national_active();
        let external = national || self.comparing_forecast();
        let short = map.height() < 530.;
        let compact = short || self.perspective_expanded(ctx);
        let c = paint(
            if grid || external {
                Phone::Tandem
            } else {
                layout
            },
            self.settings.colorway,
        );
        let mut action = None;
        // Reserve space for the entire scan in each pane. Single-map layouts
        // keep the switcher and map tools floating above the real radar.
        let top = if grid || external {
            56.
        } else if layout == Phone::Beacon && !compact {
            96.
        } else if layout == Phone::Reel && !compact {
            66.
        } else {
            0.
        };
        if top > 0. {
            egui::Panel::top("phone header")
                .exact_size(top)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(c.bg))
                .show(root, |ui| {
                    let r = ui.max_rect().shrink2(vec2(10., 4.));
                    self.phone_header(ui, r, c, &mut action);
                });
        }
        let height = if external {
            62.
        } else if compact {
            64.
        } else if grid {
            122.
        } else {
            match layout {
                Phone::Cove | Phone::Tandem => 195.,
                Phone::Arc => 68.,
                Phone::Beacon => 204.,
                Phone::Reel => 217.,
            }
        };
        let bar = egui::Panel::bottom("phone transport")
            .exact_size(height)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., c.line));
                self.phone_dock(ui, r.shrink2(vec2(12., 4.)), c, compact, &mut action);
                r
            })
            .inner;
        let inner = root.available_rect_before_wrap();
        self.chrome_rect = inner;
        // Keep the map center fixed and lift the floating buttons, pin and
        // Beacon scale clear of the 3D dock, including on narrow screens.
        let floating = if self.camera_tools_available() && !self.perspective_expanded(ctx) {
            inner.with_max_y(inner.bottom() - perspective::DOCK_SPACE)
        } else {
            inner
        };
        if grid {
            self.phone_pane_tools(ctx, inner);
        } else if national {
            let area = egui::Area::new(Id::new("phone national"))
                .fixed_pos(inner.min + vec2(8., 6.))
                .constrain_to(inner)
                .movable(false)
                .show(ctx, |ui| {
                    national::surface().show(ui, |ui| {
                        glacier::apply(ui);
                        self.lean_national_panel(ui, map, map.width() - 24., false);
                    })
                });
            self.mobile_occlusion.push(area.response.rect);
        } else if !external {
            self.phone_float(ctx, floating, c, top == 0., compact, &mut action);
        }
        if !external && !self.perspective_expanded(ctx) {
            self.phone_pin(ctx, floating);
        }
        self.phone_sheets(ctx, map, action, page);
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_breakpoints_preserve_desktop_tablets_and_touch_rotation() {
        assert!(handset(390., 844., false));
        assert!(handset(844., 390., true));
        assert!(!handset(844., 390., false));
        assert!(!handset(768., 1024., true));
        assert!(!handset(1280., 720., true));
    }
}
