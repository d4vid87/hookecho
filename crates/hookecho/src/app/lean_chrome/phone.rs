//! Touch-first layouts. Keep the real radar panes and all tools in one application.
//! Sheets replace the dock while open, so gestures still reach the exposed map.
use super::*;
use crate::workspace_style::PhoneLayout as Phone;
use egui::{pos2, vec2, Align2, Color32, Context, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use presets::cells;

mod compare;
mod sheets;
mod surfaces;
mod transport;
use sheets::{Action, Sheet};
pub(super) use sheets::TOOLS;

const NIGHT: Color32 = Color32::BLACK;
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

fn paint() -> Paint {
    let c = crate::workspace_style::active();
    Paint { bg: c.bg, ink: c.text, muted: c.muted(), accent: c.accent, line: c.border }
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
            && (self.settings.phone_on_desktop || Self::handset_screen(ctx) || self.touch_prefs(ctx).dock)
    }

    pub(super) fn touch_device(_ctx: &Context) -> bool {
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
        touch
    }

    pub(super) fn handset_screen(ctx: &Context) -> bool {
        let r = ctx.content_rect();
        handset(r.width(), r.height(), Self::touch_device(ctx))
    }

    pub(in crate::app) fn apply_phone_layout(&mut self, ctx: &Context, chosen: Phone) {
        let previous = self.settings.phone_layout;
        self.settings.phone_layout = chosen;
        if !self.phone_active {
            // A desktop comparison can have four panes even when the saved phone
            // layout is Midnight. Enter the selected layout with its own pane count.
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
        let c = paint();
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
        let prefs = self.touch_prefs(ctx);
        let height = if external {
            62.
        } else if compact {
            64.
        } else if grid {
            122.
        } else {
            match layout {
                Phone::Midnight | Phone::Tandem => 195.,
                Phone::Arc => 68.,
                Phone::Beacon => 204.,
                Phone::Reel => 217.,
            }
        };
        let large = prefs.large && (compact || external || grid || layout != Phone::Reel);
        let height = if large { height + 16. } else { height };
        let reserve = if self.camera_tools_available() && !self.perspective_expanded(ctx) { perspective::DOCK_SPACE } else { 0. };
        let side = layout == Phone::Midnight && !grid && !external && prefs.scale != 0
            && !self.phone_model_active() && !self.perspective_expanded(ctx)
            && map.height() - height - reserve >= if (prefs.scale == 1) == prefs.left {
                if compact { 236. } else { 294. }
            } else { 170. };
        let height = if side && !compact { height - 28. } else { height };
        let bar = egui::Panel::bottom("phone transport")
            .exact_size(height)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., c.line));
                self.phone_dock(ui, r.shrink2(vec2(12., 4.)), c, compact, side, &mut action);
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
        if side {
            let mut space = floating;
            // Leave the station card and the floating GPS and 3D actions clear.
            space.min.y += 78.;
            if (prefs.scale == 1) == prefs.left {
                space.max.y -= if compact { 68. } else { 124. };
            }
            if self.phone_edge_scale(ctx, space, prefs.scale == 1) {
                action = Some(Action::Colors);
            }
        }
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
