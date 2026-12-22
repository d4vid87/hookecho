//! The gallery changes the active radar desk in place. No second viewer,
//! embedded demo data or parallel copy of the radar timeline.
use super::presets::{cells, key};
use super::*;
use crate::workspace_style::{active, Colorway, Layout};
use egui::{pos2, vec2, Align2, Color32, Context, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use Layout::*;

const PICKER: &str = "interface gallery";
const PREVIOUS: &str = "previous interface";
const COLLAPSED: &str = "expand map";
const WIPE: &str = "prism wipe";

fn flag(ctx: &Context, id: &str) -> bool {
    ctx.data(|d| d.get_temp(Id::new(id)).unwrap_or(false))
}
fn set(ctx: &Context, id: &str, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(id), on));
    ctx.request_repaint();
}

fn label(ui: &Ui, r: Rect, s: &str, font: f32, color: Color32) {
    ui.painter_at(r).text(
        r.left_center(),
        Align2::LEFT_CENTER,
        s,
        FontId::proportional(font),
        color,
    );
}

// Only the gallery and setup ever draw these offline design previews.
pub(super) fn thumbnail(ui: &Ui, layout: Layout, rect: Rect, cover: bool) -> bool {
    workspace_photo(ui, layout, rect, cover, false)
}

pub(super) fn workspace_photo(ui: &Ui, layout: Layout, rect: Rect, cover: bool, crop_bar: bool) -> bool {
    let name = match layout {
        Sweep => "sweep",
        Almanac => "brief",
        Pulse => "pulse",
        Dispatch => "dispatch",
        Lookout => "places",
        Prism => "scope",
        Ascent => "column",
        Harbor => "current",
        _ => return false,
    };
    if !ui.is_rect_visible(rect) || !rect.is_positive() {
        return true;
    }
    let Some(image) = super::artwork::image(ui, name) else {
        return false;
    };
    // The bottom 7% of the archived desktop shots contains the original bar.
    let height = if crop_bar { 0.93 } else { 1. };
    let ratio = rect.aspect_ratio() * height / image.aspect_ratio();
    let (r, uv) = if cover {
        (
            rect,
            Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.), ratio.recip().min(1.))),
        )
    } else {
        let size = vec2(
            rect.width() * ratio.recip().min(1.),
            rect.height() * ratio.min(1.),
        );
        (
            Rect::from_center_size(rect.center(), size),
            Rect::from_min_max(pos2(0., 0.), pos2(1., height)),
        )
    };
    ui.painter()
        .add(egui::epaint::RectShape::filled(r, 7, Color32::WHITE).with_texture(image.id(), uv));
    true
}

pub(super) fn logo(ui: &Ui, r: Rect, color: Color32) {
    let image = crate::icon::texture(ui.ctx(), 64);
    ui.painter().image(
        image.id(),
        Rect::from_center_size(r.left_center() + vec2(16., 0.), vec2(32., 32.)),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    label(ui, r.with_min_x(r.left() + 37.), "HookEcho", 18., color);
}

fn gallery_order(previous: Option<Layout>) -> Vec<Layout> {
    previous
        .into_iter()
        .chain(Layout::PRIMARY.into_iter().filter(|&l| Some(l) != previous))
        .collect()
}

fn gallery(
    ctx: &Context,
    current: Layout,
    previous: Option<Layout>,
    prefs: &crate::settings::ToolbarPrefs,
) -> Option<Layout> {
    let c = active();
    let screen = ctx.content_rect();
    let width = (screen.width() - 52.).clamp(215., 1000.);
    let cols = if width >= 710. { 4 } else { 2 };
    let max_h = (screen.height() - 168.).max(68.);
    let mut pick = None;
    let modal = egui::Modal::new(Id::new(PICKER))
        .area(
            egui::Modal::default_area(Id::new(PICKER))
                .default_size(vec2(width + 34., screen.height())),
        )
        .backdrop_color(Color32::from_black_alpha(164))
        .frame(
            egui::Frame::NONE
                .fill(c.bg)
                .corner_radius(18)
                .stroke(Stroke::new(1., c.border))
                .inner_margin(16),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            let layouts = gallery_order(previous);
            let gap = 10.;
            let card_width = (width - 10. - gap * (cols - 1) as f32) / cols as f32;
            let brief = card_width < 150.;
            let rows = Layout::PRIMARY.len().div_ceil(cols) as f32;
            let fit = ((max_h + gap) / rows - gap).max(110.);
            let h = ((card_width * 0.61).min(152.) + if brief { 37. } else { 58. }).min(fit);
            ui.set_height((h * rows + gap * (rows - 1.)).min(max_h) + 106.);
            let (_, heading) = ui.allocate_space(vec2(width, 42.));
            label(ui, heading, "Switch interface", 22., c.text);
            if key(
                ui,
                heading.with_min_x(heading.right() - 42.),
                ph::X,
                "Close interface gallery",
                false,
            )
            .clicked()
            {
                ui.close();
            }
            if width > 590. {
                label(
                    ui,
                    heading.with_min_x(heading.left() + 215.),
                    "I   Open gallery       Shift + I   Previous interface",
                    13.,
                    c.muted(),
                );
            }
            if toolbar::editor::shortcut(ui, prefs, c) {
                toolbar::editor::request(ctx);
                ui.close();
            }
            ui.add_space(5.);
            egui::ScrollArea::vertical()
                .max_height(max_h)
                .id_salt(PICKER)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = gap;
                    for group in layouts.chunks(cols) {
                        let (_, row) = ui.allocate_space(vec2(width - 10., h));
                        for (i, l) in group.iter().copied().enumerate() {
                            let r = Rect::from_min_size(
                                row.min + vec2(i as f32 * (card_width + gap), 0.),
                                vec2(card_width, h),
                            );
                            let selected = l == current;
                            let target = ui
                                .interact(r, ui.id().with(l), Sense::click())
                                .named_toggle(
                                    &format!(
                                        "Switch to {}",
                                        if l == Harbor { "Original" } else { l.name() }
                                    ),
                                    selected,
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let hot = target.hovered() || target.has_focus();
                            ui.painter().rect(
                                r,
                                11,
                                if selected || hot {
                                    c.selected()
                                } else {
                                    c.surface
                                },
                                Stroke::new(
                                    if selected { 2. } else { 1. },
                                    if hot || selected { c.accent } else { c.border },
                                ),
                                StrokeKind::Inside,
                            );
                            let photo = r
                                .shrink(5.)
                                .with_max_y(r.bottom() - if brief { 32. } else { 53. });
                            if !thumbnail(ui, l, photo, true) {
                                label(ui, photo.shrink(5.), l.category(), 15., c.secondary);
                            }
                            let name = if l == Harbor { "Original" } else { l.name() };
                            let body = r.shrink2(vec2(10., 0.)).with_min_y(photo.bottom() + 1.);
                            label(
                                ui,
                                body.with_max_y(body.top() + 29.),
                                name,
                                16.,
                                if selected { c.accent } else { c.text },
                            );
                            if !brief {
                                label(
                                    ui,
                                    body.with_min_y(body.top() + 22.),
                                    if l == Harbor {
                                        "Harbor layout"
                                    } else {
                                        l.audience()
                                    },
                                    12.,
                                    c.muted(),
                                );
                            }
                            if selected || Some(l) == previous {
                                let badge = Rect::from_min_size(
                                    photo.left_top() + vec2(4., 4.),
                                    vec2(70., 22.),
                                );
                                ui.painter().rect_filled(
                                    badge,
                                    6,
                                    if selected { c.accent } else { c.bg },
                                );
                                label(
                                    ui,
                                    badge.shrink2(vec2(9., 0.)),
                                    if selected { "Current" } else { "Previous" },
                                    12.,
                                    if selected { c.bg } else { c.secondary },
                                );
                            }
                            if target.clicked() {
                                pick = Some(l);
                                ui.close();
                            }
                        }
                    }
                });
        });
    if pick.is_some() || modal.should_close() {
        set(ctx, PICKER, false);
    }
    pick
}

impl HookEchoApp {
    pub(super) fn record_interface_change(&self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::new(PREVIOUS), self.settings.layout));
        set(ctx, COLLAPSED, false);
        set(ctx, WIPE, false);
    }

    fn change_interface(&mut self, ctx: &Context, next: Layout) {
        if next == self.settings.layout {
            return;
        }
        self.record_interface_change(ctx);
        self.settings.layout = next;
        self.settings.setup_done = true;
        if self.map_margin_open() {
            self.close_map_margin();
        }
        self.weather_layers.open = false;
        self.lean_warnings.location_open = false;
        self.forecast_tools = Default::default();
        self.finish_map_tools();
        ctx.data_mut(|d| d.remove::<ControlsPage>(Id::new("lightweight_controls_drawer")));
        self.apply_layout(ctx);
        self.sync_weather_layers(ctx);
        self.settings_checked = None;
        self.request_settings_save();
        ctx.request_repaint();
    }

    pub(super) fn apply_interface(&mut self, ctx: &Context, l: Layout) {
        let pin = self.analysis_pin;
        if self.comparing_forecast() {
            self.close_forecast_comparison(ctx, true);
        }
        if self.lean_national_active() {
            self.open_lean_radar(ctx);
        }
        if l == Prism {
            self.prism_count(ctx, 4, false);
        } else if self.analyst_open || self.views.len() > 1 {
            // Carry the selected pane through a return to Radar, including its
            // archive time. The standard mode switch alone restores the old map.
            let view = &self.views[self.active];
            let local = view.show_radar && view.site.is_some();
            let pane = crate::workspace::PaneSnap::capture(view);
            let session = PaneSession::capture(view);
            self.open_lean_radar(ctx);
            if local {
                pane.apply(&mut self.views[0]);
                session.restore(&mut self.views[0]);
                self.views[0].camera_placed = true;
                self.views[0].recenter_on_ready = false;
                self.rebuild_overlays();
            }
        }
        self.analysis_pin = pin;
        self.analysis_pick = false;
        match l {
            Almanac => self.weather_layers.almanac_obs = true,
            Pulse | Ascent if self.views[self.active].moment != Moment::Reflectivity => {
                self.apply_palette(PaletteAction::SetMoment(Moment::Reflectivity, false), ctx)
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    pub(in crate::app) fn interface_pin_enabled(&self) -> bool {
        LIGHTWEIGHT_VIEWER
            && !self.embed
            && !self.obs_mode
            && self.monitor.is_none()
            && (self.phone_active || self.settings.layout.pins_map())
            && !self.analyst_open
            && !self.lean_national_active()
            && !self.comparing_forecast()
    }
    pub(in crate::app) fn floating_legend(&self) -> bool {
        LIGHTWEIGHT_VIEWER
            && !self.obs_mode
            && !self.embed
            && self.monitor.is_none()
            && !self.tour.open
            && (self.phone_active || self.settings.layout.experience())
            && !self.analyst_open
            && !self.lean_national_active()
            && !self.comparing_forecast()
    }

    pub(super) fn interface_chrome(&mut self, root: &mut Ui) {
        let ctx = root.ctx().clone();
        let w = root.available_width();
        if w < 205. || self.embed || (self.map_margin_open() && ctx.content_rect().width() < 600.) {
            return;
        }
        let previous = ctx
            .data(|d| d.get_temp::<Layout>(Id::new(PREVIOUS)))
            .filter(|&l| l != self.settings.layout);
        // The site picker is a modeless window. During a resize its search
        // field can lose focus between a tap and the first letter of a site ID.
        if self.site_dialog.is_none()
            && !ctx.text_edit_focused()
            && !egui::Popup::is_any_open(&ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::I)) {
                if let Some(target) = previous {
                    self.change_interface(&ctx, target);
                }
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::I)) {
                set(&ctx, PICKER, true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::T)) {
                toolbar::editor::request(&ctx);
            }
        }
        let l = self.settings.layout;
        let local = !self.lean_national_active() && !self.comparing_forecast();
        let show_panel = matches!(l, Almanac | Lookout | Dispatch | Ascent | Pulse)
            && local
            && !self.analyst_open;
        let c = active();
        let light = matches!(l, Almanac | Lookout) && self.settings.colorway == Colorway::Signal;
        let bg = if light {
            Color32::from_rgb(239, 246, 250)
        } else {
            c.bg
        };
        let fg = if light {
            Color32::from_rgb(13, 40, 55)
        } else {
            c.text
        };
        let alert = l.experience() && local && !self.analysis_grid();
        let bar = egui::Panel::top("interface bar")
            .exact_size(if alert { 52. } else { 46. })
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(bg))
            .show(root, |ui| {
                let mut r = ui
                    .max_rect()
                    .shrink2(vec2(if w < 540. { 5. } else { 12. }, 4.));
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().bottom() - 0.5,
                    Stroke::new(1., c.border),
                );
                if w >= 970. {
                    logo(ui, r, fg);
                    r.min.x += 139.;
                }
                let named = w >= 530. && (w < 660. || w >= 775. || l != Prism);
                let switch = r.with_max_x(r.left() + if named { 181. } else { 117. });
                let button = ui
                    .interact(switch, Id::new("choose interface"), Sense::click())
                    .named_hint("Switch interface", "Choose an interface · I")
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let fill = if button.hovered() || button.has_focus() {
                    c.selected()
                } else {
                    c.surface
                };
                ui.painter().rect(
                    switch.shrink2(vec2(0., 2.)),
                    10,
                    fill,
                    Stroke::new(
                        1.,
                        if button.has_focus() {
                            c.accent
                        } else {
                            c.border
                        },
                    ),
                    StrokeKind::Inside,
                );
                let icon = match l {
                    Sweep => ph::BROADCAST,
                    Almanac => ph::CLOUD_SUN,
                    Pulse => ph::WAVE_SINE,
                    Dispatch => ph::WARNING,
                    Lookout => ph::MAP_PIN,
                    Prism => ph::SQUARES_FOUR,
                    Ascent => ph::MOUNTAINS,
                    _ => ph::LAYOUT,
                };
                if named {
                    label(ui, switch.shrink2(vec2(10., 0.)), icon, 19., c.secondary);
                }
                label(
                    ui,
                    switch.with_min_x(switch.left() + if named { 36. } else { 9. }),
                    if l == Harbor { "Original" } else { l.name() },
                    15.,
                    c.text,
                );
                if named && (l.experience() || l == Harbor) {
                    label(
                        ui,
                        switch.with_min_x(switch.right() - 73.),
                        "Switch UI",
                        11.,
                        c.muted(),
                    );
                }
                label(
                    ui,
                    switch.with_min_x(switch.right() - 22.),
                    ph::CARET_DOWN,
                    14.,
                    c.text,
                );
                if button.clicked() {
                    set(&ctx, PICKER, true);
                }
                r.min.x = switch.right() + 5.;
                if alert {
                    let mut right = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(r)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    glacier::apply(&mut right);
                    let alerts = self.lean_warning_button(&mut right, w < 680.);
                    self.tour_anchors.alerts = Some(alerts.rect);
                    r.max.x = alerts.rect.left() - 5.;
                    if alerts.clicked() {
                        self.weather_layers.open = false;
                        if self.map_margin_open() {
                            self.close_map_margin();
                        } else {
                            self.open_station_alerts();
                        }
                        ctx.data_mut(|d| {
                            d.remove::<ControlsPage>(Id::new("lightweight_controls_drawer"))
                        });
                    }
                }
                if show_panel && r.width() >= 37. {
                    let hidden = flag(&ctx, COLLAPSED);
                    let rr = r.with_max_x(r.left() + if w > 1000. { 113. } else { 40. });
                    let word = if hidden { "Show panel" } else { "Expand map" };
                    let caption = if w > 1000. {
                        word
                    } else if hidden {
                        ph::SIDEBAR
                    } else {
                        ph::ARROWS_OUT
                    };
                    if light {
                        ui.painter().rect_filled(rr.shrink(2.), 8, c.surface);
                    }
                    if key(ui, rr, caption, word, false).clicked() {
                        set(&ctx, COLLAPSED, !hidden);
                    }
                    r.min.x = rr.right() + 6.;
                }
                if l.experience() && local && w >= 660. {
                    let count = if l == Prism { 4 } else { 2 };
                    let group_w = if r.width() > 480. {
                        count as f32 * 66.
                    } else {
                        count as f32 * 41.
                    };
                    let room = group_w + 80.;
                    if r.width() >= room {
                        let section = r.with_max_x(r.left() + group_w);
                        self.comparison_switch(ui, section, l == Prism);
                        r.min.x = section.right() + 8.;
                    }
                    if r.width() >= 78. {
                        let shortcuts =
                            r.with_min_x(r.right() - if r.width() > 288. { 149. } else { 78. });
                        if light {
                            ui.painter().rect_filled(shortcuts, 8, c.surface);
                        }
                        self.location_archive(ui, shortcuts);
                        r.max.x = shortcuts.left() - 6.;
                    }
                    if self.interface_pin_enabled() && r.width() > 48. {
                        if let Some([lon, lat]) = self.analysis_pin {
                            let value = self.analysis_reading(self.active, [lon, lat]);
                            let title = if r.width() > 258. {
                                format!("{lat:.3}°, {lon:.3}°     {value}   {}", ph::X)
                            } else if r.width() > 114. {
                                format!("{value}   {}", ph::X)
                            } else {
                                ph::X.into()
                            };
                            if light {
                                ui.painter().rect_filled(r, 8, c.surface);
                            }
                            if key(ui, r, &title, "Clear pinned readings", false).clicked() {
                                self.analysis_pin = None;
                            }
                        } else if r.width() > 215. {
                            label(
                                ui,
                                r.shrink2(vec2(12., 0.)),
                                "Tap the map to inspect a point",
                                13.,
                                fg.lerp_to_gamma(bg, 0.21),
                            );
                        }
                    }
                } else if r.width() > 280. {
                    label(ui, r.shrink2(vec2(12., 0.)), l.concept(), 13., c.muted());
                }
            });
        self.mobile_occlusion.push(bar.response.rect);
        if flag(&ctx, PICKER) {
            if let Some(next) = gallery(&ctx, l, previous, &self.settings.toolbar) {
                self.change_interface(&ctx, next);
                return;
            }
        }
        if l.experience() && local && w < 660. {
            egui::Panel::top("compact comparison")
                .exact_size(40.)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(c.bg))
                .resizable(false)
                .show(root, |ui| {
                    let rr = ui.max_rect().shrink2(vec2(5., 0.));
                    let shortcuts = rr.with_min_x(rr.right() - if w >= 490. { 144. } else { 84. });
                    self.location_archive(ui, shortcuts);
                    let end = shortcuts.left() - 5.;
                    let reading = self
                        .analysis_pin
                        .filter(|_| self.interface_pin_enabled() && l != Prism);
                    let section = rr.with_max_x(if reading.is_some() {
                        rr.left() + 90.
                    } else {
                        end
                    });
                    self.comparison_switch(ui, section, l == Prism);
                    if let Some(point) = reading {
                        let value = self.analysis_reading(self.active, point);
                        let text = format!("{value}    {}", ph::X);
                        if key(
                            ui,
                            rr.with_min_x(section.right() + 3.).with_max_x(end),
                            &text,
                            "Clear pinned readings",
                            false,
                        )
                        .clicked()
                        {
                            self.analysis_pin = None;
                        }
                    }
                });
        }
        if show_panel && !flag(&ctx, COLLAPSED) && !self.map_margin_open() {
            self.experience_panel(root, l);
        }
    }
    fn experience_panel(&mut self, root: &mut Ui, l: Layout) {
        let r = root.available_rect_before_wrap();
        let compact = r.width() < 884.;
        if r.height() < 328.
            || compact
                && (self.weather_layers.open
                    || self.lean_warnings.location_open
                    || self.forecast_tools.open
                    || self.drawer.is_open()
                    || self.map_tools_active()
                    || root.ctx().data(|d| {
                        d.get_temp::<ControlsPage>(Id::new("lightweight_controls_drawer"))
                            .is_some()
                    }))
        {
            return;
        }
        let instrument = |which: Layout, section: bool, ui: &mut Ui| {
            ui.set_clip_rect(ui.max_rect());
            self.mobile_occlusion.push(ui.max_rect());
            match which {
                Almanac => self.almanac_panel(ui, compact),
                Lookout => self.lookout_panel(ui, compact),
                Dispatch => self.dispatch_panel(ui, compact),
                Pulse => self.pulse_panel(ui, compact),
                Ascent if section => self.ascent_section(ui, compact),
                Ascent => self.ascent_panel(ui, compact),
                _ => {}
            }
        };
        let mut draw = instrument;
        let strip = compact && r.height() >= 520.;
        if compact && !strip && r.width() < 620. {
            return;
        }
        let (panel, size) = if l == Pulse {
            (
                egui::Panel::bottom("echo history"),
                if compact {
                    145.
                } else {
                    r.height().mul_add(0.22, 0.).clamp(158., 228.)
                },
            )
        } else if strip {
            (egui::Panel::top("phone report"), 152.)
        } else {
            let panel = if matches!(l, Almanac | Dispatch) {
                egui::Panel::left("station report")
            } else {
                egui::Panel::right("point report")
            };
            (
                panel,
                (r.width() * 0.32).clamp(if compact { 266. } else { 332. }, 422.),
            )
        };
        panel
            .exact_size(size)
            .frame(egui::Frame::NONE)
            .resizable(false)
            .show_separator_line(false)
            .show(root, |ui| draw(l, false, ui));
        if l == Ascent && root.available_height() > if compact { 584. } else { 480. } {
            egui::Panel::bottom("height section")
                .exact_size(if compact {
                    105.
                } else {
                    (r.height() * 0.18).clamp(146., 205.)
                })
                .frame(egui::Frame::NONE)
                .resizable(false)
                .show_separator_line(false)
                .show(root, |ui| draw(l, true, ui));
        }
    }

    fn location_archive(&mut self, ui: &mut Ui, r: Rect) {
        let small = r.width() < 130.;
        if key(
            ui,
            cells(r, 0, 2),
            if small { ph::CROSSHAIR } else { "GPS" },
            "Locate with GPS",
            false,
        )
        .clicked()
        {
            self.weather_layers.open = false;
            self.open_lean_location(None);
            self.request_lean_fix();
        }
        let res = key(
            ui,
            cells(r, 1, 2),
            if small { ph::CALENDAR_BLANK } else { "Archive" },
            "Archive scans",
            !self.views[self.active].timeline.following,
        );
        self.archive_menu(&res);
    }
}

impl HookEchoApp {
    fn comparison_switch(&mut self, ui: &mut Ui, r: Rect, prism: bool) {
        let ctx = ui.ctx().clone();
        let wipe = flag(&ctx, WIPE)
            && self.link_cameras
            && prism
            && self.views.len() == 2
            && !self.analysis_focus;
        let current = if self.analysis_focus {
            1
        } else {
            self.views.len()
        };
        let n = if prism { 4 } else { 2 };
        let short = r.width() / (n as f32) < 56.;
        let c = active();
        ui.painter()
            .rect_filled(r.shrink2(vec2(0., 1.)), 8, c.surface);
        for (j, (count, word, icon, title)) in [
            (2, "Dual", ph::COLUMNS, "Dual panes"),
            (4, "Quad", ph::SQUARES_FOUR, "Four panes"),
            (2, "Wipe", ph::SQUARE_HALF, "Wipe comparison"),
            (1, "Single", ph::SQUARE, "Single pane"),
        ]
        .into_iter()
        .take(n)
        .enumerate()
        {
            let cut = j == 2;
            let on = current == count && cut == wipe;
            let cell = cells(r, (j + usize::from(prism)) % n, n);
            let action = key(ui, cell, if short { icon } else { word }, title, on);
            if action.clicked() {
                if on && !prism {
                    self.apply_interface(&ctx, self.settings.layout);
                } else if !on {
                    self.prism_count(&ctx, count, cut);
                }
            }
        }
    }

    pub(super) fn prism_count(&mut self, ctx: &Context, count: usize, wipe: bool) {
        let pin = self.analysis_pin;
        if !self.analysis_grid() {
            self.open_lean_analysis(ctx);
        }
        if count == 1 {
            self.analysis_focus = true;
        } else {
            self.analysis_focus = false;
            let old = self.views.len();
            if old != count {
                let camera = self.views[self.active].camera;
                self.set_pane_count(count);
                self.views[self.active].camera = camera;
                // Grow the current pair in place. Fill unused slots with missing
                // products from the standard grid instead of resetting the pair.
                for i in old..count {
                    if let Some(moment) = crate::app::pane_layout::STORM_ANALYSIS_MOMENTS
                        .into_iter()
                        .find(|m| !self.views[..i].iter().any(|v| v.moment == *m))
                    {
                        let v = &mut self.views[i];
                        v.moment = moment;
                        v.srv = false;
                        v.show_radar = true;
                        v.fields_on.clear();
                    }
                }
            }
        }
        self.link_cameras = true;
        self.link_times = true;
        self.lock_source_frame = true;
        self.analysis_pin = pin;
        self.analysis_pick = false;
        set(ctx, WIPE, wipe);
        self.sync_weather_layers(ctx);
    }

    pub(in crate::app) fn prism_wipe(&self, ctx: &Context, full: Rect) -> Option<[Rect; 2]> {
        if self.settings.layout != Prism
            || !self.analysis_grid()
            || self.views.len() != 2
            || self.analysis_focus
            || !self.link_cameras
            || !flag(ctx, WIPE)
        {
            return None;
        }
        let fraction = ctx
            .data(|d| d.get_temp::<f32>(Id::new("wipe x")))
            .unwrap_or(0.5);
        Some(split(full, fraction))
    }

    pub(in crate::app) fn prism_handle(&mut self, ui: &mut Ui, full: Rect, x: f32) {
        let center = pos2(x, full.center().y);
        let strip = Rect::from_center_size(center, vec2(30., (full.height() - 132.).max(44.)));
        let response = ui
            .interact(strip, Id::new("wipe handle"), Sense::click_and_drag())
            .named("Drag product divider")
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        self.mobile_occlusion.push(strip);
        let p = ui.painter();
        p.vline(
            x,
            full.y_range(),
            Stroke::new(4., Color32::from_black_alpha(175)),
        );
        p.vline(x, full.y_range(), Stroke::new(1.5, Color32::WHITE));
        p.circle_filled(center, 17., active().accent);
        p.text(
            center,
            Align2::CENTER_CENTER,
            ph::ARROWS_OUT_LINE_HORIZONTAL,
            FontId::proportional(20.),
            active().bg,
        );
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|_| response.dragged() || response.clicked())
        {
            let portion = ((pos.x - full.left()) / full.width()).clamp(0., 1.);
            ui.data_mut(|d| d.insert_temp(Id::new("wipe x"), portion));
            ui.ctx().request_repaint();
        }
        if response.double_clicked() {
            ui.data_mut(|d| d.remove::<f32>(Id::new("wipe x")));
        }
    }

    pub(super) fn interface_player(
        &mut self,
        ui: &mut Ui,
        width: f32,
        page: &mut Option<ControlsPage>,
    ) {
        let (_, space) = ui.allocate_space(vec2(width, 56.));
        let r = Rect::from_center_size(space.center(), vec2(width.min(788.), 56.));
        let legend_w = if width > 500. { 244. } else { width * 0.49 };
        let legend = r.with_max_x(r.left() + legend_w);
        self.product_legend(ui, legend);
        self.loop_line(ui, r.with_min_x(legend.right() + 8.), page);
    }

    pub(super) fn interface_map_controls(&mut self, ctx: &Context, map: Rect, toolbar: Rect) {
        if toolbar.top() - map.top() < 365. || self.map_margin_open() {
            return;
        }
        let rail = egui::Area::new("map zoom".into())
            .order(egui::Order::Middle)
            .constrain_to(map)
            .anchor(Align2::RIGHT_CENTER, vec2(-12., -20.))
            .show(ctx, |ui| {
                let pin = self.interface_pin_enabled();
                let (_, r) = ui.allocate_space(vec2(43., if pin { 129. } else { 86. }));
                super::presets::frame(ui, r);
                for (i, (icon, name)) in [
                    (ph::PLUS, "Zoom in"),
                    (ph::MINUS, "Zoom out"),
                    (ph::CROSSHAIR, "Pin a reading"),
                ]
                .into_iter()
                .take(if pin { 3 } else { 2 })
                .enumerate()
                {
                    let cell =
                        Rect::from_min_size(r.min + vec2(0., 43. * i as f32), vec2(43., 43.));
                    if key(ui, cell, icon, name, i == 2 && self.analysis_pick).clicked() {
                        if i == 2 {
                            self.analysis_pick = !self.analysis_pick;
                            self.tool = MapTool::Interrogate;
                        } else {
                            let v = &mut self.views[self.active];
                            let target = v.camera.zoom + if i == 0 { 1. } else { -1. };
                            v.camera_motion.zoom_to(
                                &mut v.camera,
                                target,
                                self.last_viewport,
                                crate::ui::motion::reduced(),
                            );
                        }
                    }
                }
            });
        self.mobile_occlusion.push(rail.response.rect);
    }

    pub(super) fn product_legend(&mut self, ui: &mut Ui, r: Rect) {
        let c = active();
        let v = &self.views[self.active];
        let target = ui
            .interact(r, ui.id().with("moment"), Sense::click())
            .named("Choose radar product")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter_at(r);
        p.rect(
            r,
            12,
            Color32::from_rgb(12, 24, 38),
            Stroke::new(
                1.,
                if target.hovered() {
                    c.accent
                } else {
                    Color32::from_rgb(50, 73, 96)
                },
            ),
            StrokeKind::Inside,
        );
        let caption = r.shrink2(vec2(10., 0.)).with_max_y(r.top() + 30.);
        let name = if r.width() < 222. {
            match v.moment {
                Moment::Reflectivity => "Reflectivity",
                Moment::Velocity => "Velocity",
                Moment::CorrelationCoefficient => "Particle mix",
                Moment::DifferentialReflectivity => "Drop shape",
                _ => v.moment.short_name(),
            }
        } else {
            crate::products::name(v.moment, v.srv)
        };
        label(
            ui,
            caption.with_max_x(caption.right() - 16.),
            name,
            14.,
            Color32::WHITE,
        );
        label(
            ui,
            caption.with_min_x(caption.right() - 15.),
            ph::CARET_DOWN,
            15.,
            Color32::LIGHT_BLUE,
        );
        if self.model_only(self.active) {
            label(ui, r.shrink2(vec2(10., 0.)).with_min_y(r.top() + 27.), "Choose to restore radar", 12., c.accent);
        } else if v.show_legend {
            let scale = r.shrink2(vec2(7., 0.)).with_min_y(r.top() + 29.);
            crate::ui::legend::draw_horizontal(
                &p,
                scale,
                v.moment,
                &v.appearance
                    .table(&self.palettes, v.moment, self.settings.theme),
                (
                    v.active_threshold(),
                    v.appearance.upper_bounds[v.moment.index()],
                ),
                display_units(v.moment, &self.settings),
            );
        }
        let ctx = ui.ctx().clone();
        egui::Popup::menu(&target).width(212.).show(|ui| {
            glacier::apply(ui);
            for (moment, code, name, action) in [
                (
                    Moment::Reflectivity,
                    "REF",
                    "Reflectivity",
                    "Show rain intensity",
                ),
                (Moment::Velocity, "VEL", "Radial velocity", "Show velocity"),
                (
                    Moment::CorrelationCoefficient,
                    "CC",
                    "Particle similarity",
                    "Show particle similarity",
                ),
                (
                    Moment::DifferentialReflectivity,
                    "ZDR",
                    "Drop shape",
                    "Show drop shape",
                ),
            ] {
                let selected = self.views[self.active].moment == moment;
                if ui
                    .add_sized(
                        [209., 44.],
                        egui::Button::new(format!("{code}    {name}")).selected(selected),
                    )
                    .named_toggle(action, selected)
                    .clicked()
                {
                    self.apply_palette(PaletteAction::SetMoment(moment, false), &ctx);
                    ui.close();
                }
            }
        });
    }

    fn loop_line(&mut self, ui: &mut Ui, r: Rect, page: &mut Option<ControlsPage>) {
        let c = active();
        ui.painter().rect(
            r,
            27,
            c.surface,
            Stroke::new(1., c.border),
            StrokeKind::Inside,
        );
        let play = Rect::from_center_size(r.left_center() + vec2(28., 0.), vec2(44., 44.));
        let running = self.views[self.active].timeline.playing;
        let action = if running {
            "Pause radar loop"
        } else {
            "Play radar loop"
        };
        let button = ui
            .interact(play, ui.id().with("loop"), Sense::click())
            .named(action)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let tint = if button.hovered() || button.has_focus() {
            c.accent
        } else {
            c.secondary
        };
        ui.painter().circle_filled(play.center(), 19., tint);
        if running {
            for x in [-3.5, 3.5] {
                ui.painter().rect_filled(
                    Rect::from_center_size(play.center() + vec2(x, 0.), vec2(4., 14.)),
                    1,
                    c.bg,
                );
            }
        } else {
            let v = play.center();
            ui.painter().add(egui::Shape::convex_polygon(
                vec![v + vec2(-4., -7.), v + vec2(8., 0.), v + vec2(-4., 7.)],
                c.bg,
                Stroke::NONE,
            ));
        }
        if button.clicked() {
            self.toggle_radar_loop();
        }
        let mut line = r.shrink2(vec2(11., 4.)).with_min_x(play.right() + 2.);
        let chart = self.settings.layout == Pulse
            && !flag(ui.ctx(), COLLAPSED)
            && !self.map_margin_open()
            && !self.weather_layers.open
            && !self.drawer.is_open()
            && !self.forecast_tools.open
            && !self.lean_warnings.location_open
            && !self.map_tools_active()
            && page.is_none();
        if r.width() > 316. || chart {
            let t = self.views[self.active]
                .presented_time()
                .map(|v| crate::timefmt::fmt_clock(v, self.active_tz(), true))
                .unwrap_or_else(|| "Loading…".into());
            label(ui, line, &t, 13., c.text);
            if chart && r.width() <= 316. {
                return;
            }
            line.min.x += 115.;
            let speed = line.with_min_x(line.right() - 68.);
            let fps = self
                .settings
                .source_animation_speeds
                .get(crate::settings::AnimationSource::Radar);
            if key(ui, speed, &format!("{fps} fps"), "Loop speed", false).clicked() {
                *page = Some(ControlsPage::Playback);
            }
            line.max.x = speed.left();
        }
        if chart {
            label(ui, line, "Scrub the chart below", 13., c.muted());
        } else {
            self.scrub_line(ui, line);
        }
    }
}

fn split(full: Rect, fraction: f32) -> [Rect; 2] {
    let floor = (135. / full.width().max(1.)).clamp(0.12, 0.48);
    let x = full.left() + full.width() * fraction.clamp(floor, 1. - floor);
    [full.with_max_x(x), full.with_min_x(x)]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_has_one_path_per_interface() {
        for last in Layout::ALL {
            let cards = gallery_order(Some(last));
            assert_eq!(cards[0], last);
            for l in Layout::PRIMARY {
                assert_eq!(cards.iter().filter(|&&x| x == l).count(), 1);
            }
        }
    }
    #[test]
    fn wipe_panes_partition_the_identical_viewport() {
        for width in [260., 390., 740., 1480.] {
            let r = Rect::from_min_size(pos2(11., 36.), vec2(width, 620.));
            for fraction in [-1., 0.3, 0.5, 1.2] {
                let [a, b] = split(r, fraction);
                assert_eq!(a.right(), b.left());
                assert_eq!(a.union(b), r);
                assert!(a.width() > 120. && b.width() > 120.);
            }
        }
    }
}
