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

// Size the panel and its hit regions from the same rows. Large controls
// retain the original spacing for users who opted into them.
struct DockSize {
    single_inset: f32,
    grip: f32,
    product: f32,
    play: f32,
    legend: f32,
    nav: f32,
    gap: f32,
}

impl DockSize {
    fn new(large: bool) -> Self {
        if large {
            Self { single_inset: 4., grip: 8., product: 44., play: 52., legend: 28., nav: 71., gap: 7. }
        } else {
            // Reuse both outer margins and the grip space for the product
            // and time hit targets without covering another pixel of radar.
            Self { single_inset: 0., grip: 0., product: 44., play: 44., legend: 22., nav: 44., gap: 2. }
        }
    }

    fn single(&self, side: bool) -> f32 {
        2. * self.single_inset + self.grip + self.product + self.play + self.nav + if side { 0. } else { self.legend }
    }

    fn grid(&self) -> f32 {
        8. + self.play + self.gap + self.nav
    }
}

fn handset(width: f32, height: f32, touch: bool) -> bool {
    width < 600. || (touch && height < 600. && width < 1000.)
}

impl HookEchoApp {
    // The lightweight phone viewer bypasses the workbench's mobile_chrome.
    // Register only while a surface can handle Back, so Android owns root navigation.
    #[cfg(target_os = "android")]
    pub(in crate::app) fn phone_overlay_open(&self, ctx: &Context) -> bool {
        egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some())
            || ctx.data(|d| {
                d.get_temp::<Sheet>(Id::new("phone bottom sheet")).is_some()
                    || d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer")).is_some()
            })
            || self.voice_panel_open()
            || self.weather_layers.open
            || self.forecast_tools.open
            || self.drawer.is_open()
            || self.map_tools_active()
            || self.map_margin_open()
            || self.site_dialog.is_some()
    }

    #[cfg(target_os = "android")]
    pub(in crate::app) fn phone_back_input(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if !self.phone_active || self.tour.open || self.lean_warnings.location_open
            || !crate::platform::take_back_pressed()
        {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            egui::Popup::close_all(ctx);
        } else if self.phone_overlay_open(ctx) {
            // Use each panel's existing dismissal logic, including cancelling edits.
            for pressed in [true, false] {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        } else if self.analysis_focused() {
            self.analysis_focus = false;
        }
        ctx.request_repaint();
    }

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
        // Keep the radar viewport stable under Layers and Controls. Removing
        // the dock while the sheet opens shifts every map marker vertically.
        let covered = self.weather_layers.open || page.is_some();
        if self.lean_warnings.location_open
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
        let top = if grid {
            52.
        } else if external {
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
                    if covered { ui.disable(); }
                    self.phone_header(ui, r, c, &mut action);
                });
        }
        let prefs = self.touch_prefs(ctx);
        let dock = DockSize::new(prefs.large);
        let height = if external {
            dock.nav + 8.
        } else if compact {
            if prefs.large { 80. } else { 52. }
        } else if grid {
            dock.grid()
        } else {
            match layout {
                Phone::Midnight | Phone::Tandem => dock.single(false),
                Phone::Arc => if prefs.large { 84. } else { 52. },
                Phone::Beacon => dock.grid() + 82.,
                Phone::Reel => 217.,
            }
        };
        let reserve = if self.camera_tools_available() && !self.perspective_expanded(ctx) { perspective::DOCK_SPACE } else { 0. };
        let side = layout == Phone::Midnight && !grid && !external && prefs.scale != 0
            && !self.phone_model_active() && !self.perspective_expanded(ctx)
            && map.height() - height - reserve >= if (prefs.scale == 1) == prefs.left {
                if compact { 236. } else { 294. }
            } else { 170. };
        let height = if side && !compact { dock.single(true) } else { height };
        let single = !external && !compact && !grid && matches!(layout, Phone::Midnight | Phone::Tandem);
        let inset = if single { dock.single_inset } else { 4. };
        let bar = egui::Panel::bottom("phone transport")
            .exact_size(height)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(c.bg))
            .show(root, |ui| {
                let r = ui.max_rect();
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., c.line));
                if covered { ui.disable(); }
                self.phone_dock(ui, r.shrink2(vec2(12., inset)), c, compact, side, &mut action);
                r
            })
            .inner;
        let inner = root.available_rect_before_wrap();
        self.chrome_rect = inner;
        if covered {
            self.mobile_occlusion.push(bar);
            return empty;
        }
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
    fn dock_keeps_play_and_shortcuts_touchable_in_the_reduced_space() {
        let dock = DockSize::new(false);
        assert!(dock.product >= 44. && dock.play >= 44. && dock.nav >= 44.);
        assert!(dock.legend >= crate::ui::legend::HORIZONTAL_HEIGHT);
        assert_eq!(dock.single(false), 154.);
        assert!(dock.grid() <= 100.);
        assert_eq!(dock.single(true), dock.single(false) - dock.legend);
        let large = DockSize::new(true);
        assert_eq!(large.single(false), 211.);
        assert_eq!(large.grid(), 138.);
    }

    #[test]
    fn mobile_breakpoints_preserve_desktop_tablets_and_touch_rotation() {
        assert!(handset(390., 844., false));
        assert!(handset(844., 390., true));
        assert!(!handset(844., 390., false));
        assert!(!handset(768., 1024., true));
        assert!(!handset(1280., 720., true));
    }
}
