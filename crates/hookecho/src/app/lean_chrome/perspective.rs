//! Direct camera controls for the tilted radar map. Only the orientation
//! and per-pane relief belong in a saved scene, never the open tool.
use super::{detail, national, HookEchoApp, MapTool, Moment};
use crate::radar_appearance::NORMAL_RELIEF;
use crate::ui::{
    a11y::{record_target, Named as _},
    forecast_style as fs,
};
use egui::{
    pos2, vec2, Align2, Button, Color32, Context, FontId, Id, Rect, RichText, Sense, Stroke, Ui,
};
use egui_phosphor::regular as ph;

pub(super) const DEFAULT_TILT_DEG: f64 = 45.0;
// One row of touch targets, frame margin and stroke on both sides, bottom gap.
pub(super) const DOCK_SPACE: f32 = 44. + 2. * (5. + 1.) + 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Panel {
    Dock,
    Camera,
    Profile,
}

fn panel(ctx: &Context) -> Panel {
    ctx.data(|d| d.get_temp(Id::new("3d_panel")).unwrap_or(Panel::Dock))
}

fn show(ctx: &Context, next: Panel) {
    ctx.data_mut(|d| d.insert_temp(Id::new("3d_panel"), next));
    ctx.request_repaint();
}

pub(super) fn toggle(ctx: &Context, tilted: bool) {
    let next = if tilted && panel(ctx) == Panel::Dock {
        Panel::Camera
    } else {
        Panel::Dock
    };
    show(ctx, next);
}

pub(super) fn preset(ctx: &Context, profile: bool) {
    show(ctx, if profile { Panel::Profile } else { Panel::Dock });
}

pub(super) fn clear(ctx: &Context) {
    show(ctx, Panel::Dock);
}

// Dialogs, monitor mode, etc. can suppress the whole card. Only flatten the
// active sweep and draw a crosshair in a pass that actually draws the profile.
pub(in crate::app) fn profile_visible(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(Id::new("3d_sampling")) == Some(pass))
}

fn icon(ui: &mut Ui, glyph: &str, name: &str) -> bool {
    ui.add_sized(
        [44., 44.],
        Button::new(RichText::new(glyph).size(20.).color(fs::MUTED))
            .frame_when_inactive(false)
            .corner_radius(9),
    )
    .named(name)
    .clicked()
}

fn heading(degrees: f64) -> String {
    let angle = degrees.round() as u16 % 360;
    let direction = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][((angle + 22) / 45 % 8) as usize];
    format!("{direction}  {angle:03}°")
}

fn compass(ui: &mut Ui, bearing: f64) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(44., 44.), Sense::click());
    let center = rect.center();
    let p = ui.painter();
    p.circle_filled(center, 19., fs::BASE);
    p.circle_stroke(
        center,
        19.,
        Stroke::new(
            1.,
            if response.hovered() || response.has_focus() {
                fs::ACCENT
            } else {
                fs::EDGE
            },
        ),
    );
    for n in 0..16 {
        let radius = egui::Vec2::angled((n as f32 * 22.5).to_radians());
        let major = n % 4 == 0;
        p.line_segment(
            [
                center + radius * if major { 14. } else { 16. },
                center + radius * 17.,
            ],
            Stroke::new(1., if major { fs::MUTED } else { fs::EDGE }),
        );
    }
    let (sin, cos) = (bearing as f32).to_radians().sin_cos();
    let north = vec2(-sin, -cos);
    let side = vec2(cos, -sin) * 4.6;
    for (tip, color) in [(north, Color32::from_rgb(255, 120, 102)), (-north, fs::INK)] {
        p.add(egui::Shape::convex_polygon(
            vec![center + tip * 13., center + side, center - side],
            color,
            Stroke::NONE,
        ));
    }
    p.circle_filled(center, 2., fs::BASE);
    response.named("Face north").clicked()
}

fn angle(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> bool {
    ui.horizontal(|ui| {
        let start = ui.cursor().min;
        let width = ui.available_width();
        let (caption, _) = ui.allocate_exact_size(vec2(64., 36.), Sense::hover());
        ui.painter().text(
            caption.left_center(),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.),
            fs::INK,
        );
        ui.spacing_mut().slider_width = (width - 122.).max(60.);
        ui.spacing_mut().interact_size.y = 30.;
        ui.spacing_mut().slider_rail_height = 5.;
        ui.visuals_mut().selection.bg_fill = fs::ACCENT;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = fs::EDGE;
        widgets.inactive.fg_stroke = Stroke::new(2., fs::ACCENT);
        widgets.hovered.bg_fill = fs::ACCENT;
        widgets.active.bg_fill = fs::ACCENT;
        let slider = ui.add(
            egui::Slider::new(value, range)
                .show_value(false)
                .trailing_fill(true)
                .handle_shape(egui::style::HandleShape::Circle)
                .step_by(1.),
        );
        record_target(&slider, label);
        slider.widget_info(|| egui::WidgetInfo::slider(true, *value, label));
        ui.painter().text(
            pos2(start.x + width - 2., caption.center().y),
            Align2::RIGHT_CENTER,
            format!("{:.0}°", *value),
            FontId::proportional(14.),
            fs::ACCENT,
        );
        slider.changed()
    })
    .inner
}

impl HookEchoApp {
    pub(super) fn camera_tools_available(&self) -> bool {
        let camera = &self.views[self.active].camera;
        camera.pitch_deg > 0.
            && !camera.globe
            && !self.weather_layers.open
            && !self.tour.open
            && !self.drawer.is_open()
            && !self.map_margin_open()
            && !self.comparing_forecast()
            && self.tool == MapTool::Interrogate
            && !self.map_tools.is_open()
    }

    pub(super) fn perspective_expanded(&self, ctx: &Context) -> bool {
        self.camera_tools_available() && panel(ctx) != Panel::Dock
    }

    pub(super) fn rain_map(&self) -> bool {
        let view = &self.views[self.active];
        view.show_radar
            && view.site.is_some()
            && view.moment == Moment::Reflectivity
            && view.custom_product.is_none()
            && !self.radar_hidden_by_layer(self.active)
            && view.timeline.forecast_hour().is_none()
            && crate::app::lean_modes::analysis_field(view).is_none()
    }

    #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
    pub(super) fn volume_focus(&self) -> Option<(&str, f64, f64)> {
        let pane = &self.views[self.active];
        let site = pane.site.as_deref()?;
        if !self.rain_map() || !wxdata::sites::is_nexrad(site) || !crate::storm_volume::available()
        {
            return None;
        }
        let (x, y) = pane.camera.center;
        let (lon, lat) = crate::render::mercator::world_to_lonlat(x.rem_euclid(1.), y);
        (lon.is_finite() && lat.is_finite()).then_some((site, lon, lat))
    }

    /// Only enter replay when the currently painted frame has a named
    /// complete archive source. Partial chunks must never fall back to live.
    #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
    pub(in crate::app) fn volume_object(&self) -> Option<&str> {
        let view = &self.views[self.active];
        if view.timeline.following { return Some(""); }
        let frame = view.painted_frame_details()?;
        let site = view.site.as_deref()?;
        let name = frame["object"].as_str()?;
        (frame["site"].as_str() == Some(site) && name.starts_with(site)
            && frame["selected_cut_end_ms"].is_null()
            && !name.contains('/')).then_some(name)
    }

    pub(super) fn lean_perspective(&mut self, ctx: &Context, map: Rect, bar: Rect,
        template: Option<&crate::settings::radar_layout::Template>) {
        if !self.camera_tools_available() {
            return;
        }
        let rain = self.rain_map();
        let mut current = panel(ctx);
        if current == Panel::Profile && !rain {
            current = Panel::Dock;
            show(ctx, current);
        }
        let compact = current == Panel::Dock;
        let mut next = current;
        if !compact
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            next = Panel::Dock;
        }

        #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
        let volume = self.volume_focus().is_some() && self.volume_object().is_some();
        #[cfg(not(all(feature = "storm-volume", target_arch = "wasm32")))]
        let volume = false;
        // Keep the volume action out of unsupported scans. Reclaim its space
        // for the map rather than leaving a disabled button in the dock.
        let width = if compact {
            let desired = if volume {
                280.
            } else if rain {
                182.
            } else {
                142.
            };
            (map.width() - 36.).clamp(136., desired)
        } else {
            (map.width() - 48.).clamp(211., 296.)
        };
        let mut bottom = bar.top()
            - 8.
            - if self.layer_sat_on() && map.width() < 1000. {
                23.
            } else {
                0.
            };
        let mut top = if self.analysis_grid() {
            map.top() + 64.
        } else if rain && !self.lean_national_active() {
            map.top() + 172.
        } else if map.width() < 500. {
            map.top() + 148.
        } else {
            map.top() + 100.
        };
        // In the four-pane layout the active pane can be in the lower left.
        // Keep the crosshair clear by placing the profile above that pane.
        let right = self.touch_prefs(ctx).camera_right;
        if current == Panel::Profile {
            let center = self
                .pane_bounds
                .get(self.active)
                .map_or(map.center(), Rect::center);
            if (if right { map.right() - center.x } else { center.x - map.left() }) < width + 54. {
                if center.y - top > bottom - center.y && self.analysis_grid() {
                    bottom = center.y - 16.;
                } else {
                    top = top.max(center.y + 16.);
                }
            }
        }
        let frame = national::surface().inner_margin(if compact {
            egui::Margin::same(5)
        } else {
            egui::Margin::same(super::glacier::PANEL_PADDING)
        });
        let room = (bottom - top - frame.total_margin().sum().y - 48.).clamp(74., 510.);
        let slot=super::arrange::native_slot(ctx,"3D controls");
        let width=slot.map_or(width, |r|r.width()-frame.total_margin().sum().x);
        let room=slot.map_or(room,|r|r.height()-frame.total_margin().sum().y-48.);
        let id = Id::new(("3d_camera", current, rain, volume));
        let movable = template.filter(|_| slot.is_none() && map.width() > width + 54.);
        let mut card = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .constrain_to(slot.unwrap_or(map));
        card = if slot.is_some() {
            card.anchor(Align2::LEFT_TOP, egui::Vec2::ZERO)
        } else if let Some(t) = movable {
            let fallback = vec2(width + 12., if compact { 56. } else { room + 68. });
            let size = egui::AreaState::load(ctx, id).and_then(|a| a.size).unwrap_or(fallback);
            let mut region = map.shrink(10.);
            region.min.y += if map.height() > 330. { 60. } else { 0. };
            region.max.y = region.max.y.min(bottom);
            if map.width() > 500. { region.max.x -= 56.; }
            let pos = self.camera_grip(ctx, t, region, size, compact, right);
            card.fixed_pos(pos)
        } else {
            card.anchor(if right { Align2::RIGHT_BOTTOM } else { Align2::LEFT_BOTTOM },
                vec2(if right { -12. } else { 12. }, bottom - map.bottom()))
        };
        let area = card
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    fs::apply(ui);
                    ui.set_width(width);
                    // The scroll viewport otherwise inherits the last frame's
                    // height and clips the last action even when there's room.
                    ui.set_max_height(room + 48.);
                    ui.spacing_mut().item_spacing = vec2(4., 4.);
                    if compact {
                        self.camera_dock(ui, rain, volume, &mut next);
                        return;
                    }
                    if current == Panel::Profile {
                        let pass = ctx.cumulative_pass_nr();
                        ctx.data_mut(|d| d.insert_temp(Id::new("3d_sampling"), pass));
                        ui.horizontal(|ui| {
                            if icon(ui, ph::CARET_LEFT, "Back to 3D controls") {
                                next = Panel::Dock;
                            }
                            ui.label(RichText::new("Storm profile").size(16.).strong());
                        });
                        egui::ScrollArea::vertical()
                            .min_scrolled_height(60.)
                            .max_height(room)
                            .auto_shrink([false, true])
                            .show(ui, |ui| self.storm_profile(ui));
                        return;
                    }
                    self.camera_header(ui, rain, &mut next);
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(60.)
                        .max_height(room)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.camera_body(ui, rain));
                });
            });
        #[cfg(target_arch = "wasm32")]
        let bounds = super::arrange::panel(ctx, "3D controls", &area.response);
        #[cfg(not(target_arch = "wasm32"))]
        let bounds = area.response.rect;
        self.mobile_occlusion.push(bounds);
        if next != current {
            show(ctx, next);
        }
    }

    fn camera_dock(&self, ui: &mut Ui, rain: bool, volume: bool, next: &mut Panel) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.spacing_mut().button_padding = vec2(3., 2.);
            let width = ui.available_width();
            let button = |glyph: &str, text: &str, color: Color32| {
                Button::new((
                    RichText::new(glyph).size(18.).color(color),
                    RichText::new(text).size(14.).strong().color(color),
                ))
                .frame_when_inactive(false)
                .corner_radius(10)
            };
            #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
            if volume {
                let action = button(ph::CUBE, "Volume", super::glacier::ON_ACCENT)
                    .frame_when_inactive(true)
                    .fill(fs::ACCENT)
                    .stroke(Stroke::NONE);
                if ui
                    .add_sized([width * 0.35, 44.], action)
                    .named_hint(if self.views[self.active].timeline.following { "Live storm volume" } else { "Archive storm volume" }, "Open the Level II volume at map center")
                    .clicked()
                {
                    if let Some((station, lon, lat)) = self.volume_focus() {
                        if let Some(object) = self.volume_object() {
                            crate::storm_volume::open(&self.views[self.active], station, lon, lat, object, false, 0.);
                        }
                    }
                }
            }
            if rain {
                let profile_width = width * if volume { 0.355 } else { 0.54 };
                if ui
                    .add_sized(
                        [profile_width, 44.],
                        button(ph::CHART_BAR, "Profile", fs::INK),
                    )
                    .named_hint("Storm profile", "Compare beam heights at map center")
                    .clicked()
                {
                    *next = Panel::Profile;
                }
                let (line, _) = ui.allocate_exact_size(vec2(1., 24.), Sense::hover());
                ui.painter()
                    .vline(line.center().x, line.y_range(), Stroke::new(1., fs::EDGE));
            }
            let tilt = self.views[self.active].camera.pitch_deg;
            let label = if rain {
                format!("{tilt:.0}°")
            } else {
                format!("Camera  {tilt:.0}°")
            };
            if ui
                .add_sized(
                    [ui.available_width(), 44.],
                    button(ph::SLIDERS_HORIZONTAL, &label, fs::ACCENT),
                )
                .named_hint("Expand 3D controls", "Map camera settings")
                .clicked()
            {
                *next = Panel::Camera;
            }
        });
    }

    fn camera_header(&mut self, ui: &mut Ui, rain: bool, next: &mut Panel) {
        let view = &mut self.views[self.active];
        let camera = &mut view.camera;
        ui.horizontal(|ui| {
            if compass(ui, camera.bearing_deg) {
                view.camera_motion.cancel();
                camera.set_orientation(camera.pitch_deg, 0.);
            }
            let wide = ui.available_width() >= 225.;
            ui.vertical(|ui| {
                ui.set_width(if wide { 96. } else { 65. });
                ui.spacing_mut().item_spacing.y = 1.;
                ui.label(
                    RichText::new(if wide { "Map camera" } else { "Camera" })
                        .size(16.)
                        .strong(),
                );
                ui.label(
                    RichText::new(heading(camera.bearing_deg))
                        .size(12.5)
                        .color(fs::MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon(ui, ph::X, "Collapse 3D controls") {
                    *next = Panel::Dock;
                }
                let reset = if wide {
                    ui.add_sized(
                        [78., 44.],
                        Button::new((RichText::new(ph::ARROW_CLOCKWISE).size(17.), "Reset"))
                            .frame_when_inactive(false),
                    )
                    .named("Reset 3D view")
                    .clicked()
                } else {
                    icon(ui, ph::ARROW_CLOCKWISE, "Reset 3D view")
                };
                if reset {
                    view.camera_motion.cancel();
                    camera.set_orientation(DEFAULT_TILT_DEG, 0.);
                    if rain {
                        view.appearance.radar_relief = 0.;
                    }
                }
            });
        });
    }

    fn camera_body(&mut self, ui: &mut Ui, rain: bool) {
        let view = &mut self.views[self.active];
        let (mut tilt, mut bearing) = (view.camera.pitch_deg, view.camera.bearing_deg);
        ui.separator();
        let tilted = angle(ui, "Map tilt", &mut tilt, 2.0..=60.0);
        let turned = angle(ui, "Bearing", &mut bearing, 0.0..=359.0);
        if tilted || turned {
            view.camera_motion.cancel();
            view.camera.set_orientation(tilt, bearing);
        }
        fs::caption(
            ui,
            if self.phone_active || ui.input(|i| i.has_touch_screen()) {
                "Twist with two fingers to turn."
            } else {
                "Right-drag the map to tilt or turn."
            },
        );
        ui.add_space(3.);
        ui.separator();
        if rain {
            detail::heading(ui, ph::MOUNTAINS, "Intensity peaks · One tilt");
            fs::caption(ui, "Peaks show strength, not altitude.");
            ui.add_space(3.);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 8.) / 3.;
                for (scale, name, label) in [
                    (0., "Flat rain", "Flat"),
                    (NORMAL_RELIEF, "Normal rain peaks", "Normal"),
                    (2., "High rain peaks", "High"),
                ] {
                    if detail::option(ui, w, view.appearance.radar_relief == scale, name, label) {
                        view.appearance.radar_relief = scale;
                    }
                }
            });
        } else {
            fs::caption(
                ui,
                "This layer stays flat. Select Rain at a radar site for peaks and a storm profile.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_wraps_and_uses_the_nearest_compass_point() {
        assert_eq!(heading(359.9), "N  000°");
        assert_eq!(heading(45.), "NE  045°");
        assert_eq!(heading(270.), "W  270°");
    }

    #[test]
    fn projection_button_toggles_controls_and_clears_profile() {
        let ctx = Context::default();
        assert_eq!(panel(&ctx), Panel::Dock);
        toggle(&ctx, false);
        assert_eq!(panel(&ctx), Panel::Dock);
        toggle(&ctx, true);
        assert_eq!(panel(&ctx), Panel::Camera);
        toggle(&ctx, true);
        assert_eq!(panel(&ctx), Panel::Dock);
        preset(&ctx, true);
        assert_eq!(panel(&ctx), Panel::Profile);
        toggle(&ctx, true);
        assert_eq!(panel(&ctx), Panel::Dock);
        preset(&ctx, false);
        assert_eq!(panel(&ctx), Panel::Dock);
        show(&ctx, Panel::Profile);
        clear(&ctx);
        assert!(panel(&ctx) == Panel::Dock && !profile_visible(&ctx));
    }
}
