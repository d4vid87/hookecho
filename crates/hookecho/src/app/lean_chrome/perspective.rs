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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Panel {
    Compact,
    Camera,
    Profile,
}

fn panel(ctx: &Context) -> Panel {
    ctx.data(|d| d.get_temp(Id::new("3d_panel")).unwrap_or(Panel::Compact))
}

fn show(ctx: &Context, next: Panel) {
    ctx.data_mut(|d| d.insert_temp(Id::new("3d_panel"), next));
    ctx.request_repaint();
}

pub(super) fn toggle(ctx: &Context, tilted: bool) {
    let next = if tilted && panel(ctx) != Panel::Compact {
        Panel::Compact
    } else {
        Panel::Camera
    };
    show(ctx, next);
}

pub(super) fn preset(ctx: &Context, profile: bool) {
    show(ctx, if profile { Panel::Profile } else { Panel::Camera });
}

pub(super) fn clear(ctx: &Context) {
    show(ctx, Panel::Compact);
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
    fn camera_tools_available(&self) -> bool {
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
        self.camera_tools_available() && panel(ctx) != Panel::Compact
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

    #[cfg(all(feature = "experimental-volume", target_arch = "wasm32"))]
    pub(super) fn volume_focus(&self) -> Option<(&str, f64, f64)> {
        let pane = &self.views[self.active];
        let site = pane.site.as_deref()?;
        if !self.rain_map() || !wxdata::sites::is_nexrad(site) || !crate::storm_volume::available() {
            return None;
        }
        let (x, y) = pane.camera.center;
        let (lon, lat) = crate::render::mercator::world_to_lonlat(x.rem_euclid(1.), y);
        (lon.is_finite() && lat.is_finite()).then_some((site, lon, lat))
    }

    pub(super) fn lean_perspective(&mut self, ctx: &Context, map: Rect, bar: Rect) {
        if !self.camera_tools_available() {
            return;
        }
        let rain = self.rain_map();
        let mut current = panel(ctx);
        if current == Panel::Profile && !rain {
            current = Panel::Camera;
            show(ctx, current);
        }
        let compact = current == Panel::Compact;
        let mut next = current;
        if !compact
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            next = if current == Panel::Profile {
                Panel::Camera
            } else {
                Panel::Compact
            };
        }

        // Leave room for the panel padding and map insets on both sides.
        let width = (map.width() - 48.).clamp(211., if compact { 218. } else { 296. });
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
        if current == Panel::Profile {
            let center = self
                .pane_bounds
                .get(self.active)
                .map_or(map.center(), Rect::center);
            if center.x < map.left() + width + 54. {
                if center.y - top > bottom - center.y && self.analysis_grid() {
                    bottom = center.y - 16.;
                } else {
                    top = top.max(center.y + 16.);
                }
            }
        }
        let frame = national::surface().inner_margin(if compact {
            egui::Margin::symmetric(12, 4)
        } else {
            egui::Margin::same(super::glacier::PANEL_PADDING)
        });
        let room = (bottom - top - frame.total_margin().sum().y - 48.).clamp(74., 510.);
        let area = egui::Area::new(Id::new(("3d_camera", current)))
            .order(egui::Order::Foreground)
            .constrain_to(map)
            .anchor(Align2::LEFT_BOTTOM, vec2(12., bottom - map.bottom()))
            .show(ctx, |ui| {
                frame.show(ui, |ui| {
                    fs::apply(ui);
                    ui.set_width(width);
                    // The scroll viewport otherwise inherits the last frame's
                    // height and clips the last action even when there's room.
                    ui.set_max_height(room + 48.);
                    ui.spacing_mut().item_spacing = vec2(4., 4.);
                    if current == Panel::Profile {
                        let pass = ctx.cumulative_pass_nr();
                        ctx.data_mut(|d| d.insert_temp(Id::new("3d_sampling"), pass));
                        ui.horizontal(|ui| {
                            if icon(ui, ph::CARET_LEFT, "Back to 3D controls") {
                                next = Panel::Camera;
                            }
                            ui.label(RichText::new("Storm profile").size(16.).strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon(ui, ph::CARET_DOWN, "Collapse 3D controls") {
                                        next = Panel::Compact;
                                    }
                                },
                            );
                        });
                        egui::ScrollArea::vertical()
                            .min_scrolled_height(60.)
                            .max_height(room)
                            .auto_shrink([false, true])
                            .show(ui, |ui| self.storm_profile(ui));
                        return;
                    }
                    self.camera_header(ui, compact, rain, &mut next);
                    if !compact {
                        egui::ScrollArea::vertical()
                            .min_scrolled_height(60.)
                            .max_height(room)
                            .auto_shrink([false, true])
                            .show(ui, |ui| self.camera_body(ui, rain, &mut next));
                    }
                });
            });
        self.mobile_occlusion.push(area.response.rect);
        if next != current {
            show(ctx, next);
        }
    }

    fn camera_header(&mut self, ui: &mut Ui, compact: bool, rain: bool, next: &mut Panel) {
        let view = &mut self.views[self.active];
        let camera = &mut view.camera;
        ui.horizontal(|ui| {
            if compass(ui, camera.bearing_deg) {
                view.camera_motion.cancel();
                camera.set_orientation(camera.pitch_deg, 0.);
            }
            let actions = if compact { 1. } else { 2. };
            let reserved = actions * (super::glacier::TARGET + ui.spacing().item_spacing.x);
            let size = vec2(ui.available_width() - reserved, super::glacier::TARGET);
            let (rect, action) = ui.allocate_exact_size(size, Sense::click());
            let pos = rect.left_center() + vec2(3., 0.);
            let (title, sub) = if compact {
                (
                    heading(camera.bearing_deg),
                    format!("{} · {:.0}°", if rain && view.appearance.radar_relief > 0. { "Peaks" } else { "Tilt" }, camera.pitch_deg),
                )
            } else {
                (if rain && view.appearance.radar_relief > 0. { "Intensity peaks" } else { "Tilted map" }.to_owned(), heading(camera.bearing_deg))
            };
            ui.painter().text(
                pos - vec2(0., 9.),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(16.),
                fs::INK,
            );
            ui.painter().text(
                pos + vec2(0., 10.),
                Align2::LEFT_CENTER,
                sub,
                FontId::proportional(12.5),
                fs::MUTED,
            );
            if action
                .named(if compact {
                    "Open 3D view"
                } else {
                    "Point map north"
                })
                .clicked()
            {
                if compact {
                    *next = Panel::Camera;
                } else {
                    view.camera_motion.cancel();
                    camera.set_orientation(camera.pitch_deg, 0.);
                }
            }
            if !compact && icon(ui, ph::ARROW_CLOCKWISE, "Reset 3D view") {
                view.camera_motion.cancel();
                camera.set_orientation(DEFAULT_TILT_DEG, 0.);
                if rain {
                    view.appearance.radar_relief = 0.;
                }
            }
            if compact {
                if icon(ui, ph::CARET_UP, "Expand 3D controls") {
                    *next = Panel::Camera;
                }
            } else if icon(ui, ph::CARET_DOWN, "Collapse 3D controls") {
                *next = Panel::Compact;
            }
        });
    }

    fn camera_body(&mut self, ui: &mut Ui, rain: bool, next: &mut Panel) {
        #[cfg(all(feature = "experimental-volume", target_arch = "wasm32"))]
        if let Some((station, lon, lat)) = self.volume_focus() {
            let live = self.views[self.active].timeline.following;
            if fs::action(ui, ph::CUBE, "Live storm volume", live) && live {
                crate::storm_volume::open(station, lon, lat);
            }
            fs::caption(ui, if live {
                "Level II · Latest scan around map center"
            } else {
                "Go live to explore the latest volume"
            });
        }
        let view = &mut self.views[self.active];
        let (mut tilt, mut bearing) = (view.camera.pitch_deg, view.camera.bearing_deg);
        ui.separator();
        if rain && fs::action(ui, ph::CHART_LINE, "Storm profile", true) {
            *next = Panel::Profile;
        }
        let tilted = angle(ui, "Map tilt", &mut tilt, 2.0..=60.0);
        let turned = angle(ui, "Bearing", &mut bearing, 0.0..=359.0);
        if tilted || turned {
            view.camera_motion.cancel();
            view.camera.set_orientation(tilt, bearing);
        }
        fs::caption(
            ui,
            if ui.input(|i| i.has_touch_screen()) {
                "Twist with two fingers to turn."
            } else {
                "Right-drag the map to tilt or turn."
            },
        );
        ui.add_space(3.);
        ui.separator();
        if rain {
            detail::heading(ui, ph::MOUNTAINS, "Intensity peaks · One tilt");
            fs::caption(ui, "Peaks show echo strength. Use Storm profile for beam heights.");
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
        toggle(&ctx, false);
        assert!(panel(&ctx) == Panel::Camera);
        toggle(&ctx, true);
        assert!(panel(&ctx) == Panel::Compact);
        show(&ctx, Panel::Profile);
        clear(&ctx);
        assert!(panel(&ctx) == Panel::Compact && !profile_visible(&ctx));
    }
}
