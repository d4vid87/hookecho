//! Four linked radar products. Headers own their controls, so a map gesture can
//! start anywhere on the weather without passing through a floating caption.
use super::{glacier, HookEchoApp, MapTool, Moment, LIGHTWEIGHT_VIEWER};
use crate::app::lean_modes::analysis_field;
use crate::timefmt::{fmt_clock, fmt_date_clock};
use crate::ui::a11y::Named as _;
use crate::workspace_style::SIGNAL_YELLOW;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;

pub(in crate::app) const HEADER_HEIGHT: f32 = 48.;
const SURFACE: Color32 = Color32::BLACK;
const TEXT: Color32 = Color32::from_rgb(239, 246, 255);
const MUTED: Color32 = Color32::from_rgb(176, 198, 221);
const AMBER: Color32 = Color32::from_rgb(255, 199, 121);
const LILAC: Color32 = Color32::from_rgb(198, 174, 255);

struct Product {
    moment: Moment,
    code: &'static str,
    title: &'static str,
    compact: &'static str,
    icon: &'static str,
    color: Color32,
    meaning: &'static str,
}

// Put the initial four together, in their map order. The technical code stays
// on the scale so the title can say what to look for.
fn products() -> [Product; 8] {
    use Moment::*;
    let product = |moment: Moment, title, compact, icon, color, meaning| Product {
        moment,
        code: moment.short_name(),
        title,
        compact,
        icon,
        color,
        meaning,
    };
    [
        product(
            Reflectivity,
            "Rain intensity",
            "Intensity",
            ph::CLOUD_RAIN,
            glacier::accent(),
            "Reflectivity  ·  Weak to strong echoes",
        ),
        product(
            Velocity,
            "Radial velocity",
            "Velocity",
            ph::WIND,
            SIGNAL_YELLOW,
            "Motion  ·  − toward radar, + away",
        ),
        product(
            CorrelationCoefficient,
            "Particle similarity",
            "Similarity",
            ph::CIRCLES_THREE,
            LILAC,
            "Correlation  ·  Mixed to uniform targets",
        ),
        product(
            DifferentialReflectivity,
            "Drop shape",
            "Shape",
            ph::DROP,
            AMBER,
            "ZDR  ·  − taller, + wider targets",
        ),
        Product {
            code: "SRV",
            ..product(
                Velocity,
                "Storm-relative velocity",
                "Storm flow",
                ph::WIND,
                SIGNAL_YELLOW,
                "Motion relative to the storm",
            )
        },
        product(
            SpectrumWidth,
            "Spectrum width",
            "Spread",
            ph::WAVES,
            SIGNAL_YELLOW,
            "Spread of velocities within the beam",
        ),
        product(
            SpecificDifferentialPhase,
            "Specific differential phase",
            "KDP",
            ph::CHART_LINE,
            LILAC,
            "Change in phase difference per km",
        ),
        product(
            DifferentialPhase,
            "Differential phase",
            "Phase",
            ph::WAVE_SINE,
            LILAC,
            "Phase difference along the radar beam",
        ),
    ]
}

pub(in crate::app) fn header_rect(rect: Rect) -> Rect {
    Rect::from_min_size(
        rect.min,
        vec2(rect.width(), HEADER_HEIGHT.min(rect.height())),
    )
}

/// Use the same compact footprint for painting and input occlusion. Leave the
/// map to the right of the title available for panning and picking points.
pub(in crate::app) fn phone_header_rect(map: Rect) -> Rect {
    let inset = if map.width() < 220. { 4. } else { 8. };
    let rect = map.shrink(inset);
    // Reserve the right edge for the divider's swap button in portrait.
    let available = if map.width() < 220. {
        rect.width()
    } else {
        map.width() - inset - 58.
    };
    Rect::from_min_size(
        rect.min,
        vec2(
            available.clamp(0., 201.),
            rect.height().clamp(0., HEADER_HEIGHT),
        ),
    )
}

pub(in crate::app) fn reticle(painter: &egui::Painter, point: egui::Pos2, pinned: bool) {
    let color = if pinned { AMBER } else { Color32::WHITE };
    for stroke in [
        Stroke::new(3.5, Color32::from_black_alpha(220)),
        Stroke::new(1.5, color),
    ] {
        painter.circle_stroke(point, 6., stroke);
        for dir in [vec2(1., 0.), vec2(-1., 0.), vec2(0., 1.), vec2(0., -1.)] {
            painter.line_segment([point + dir * 7., point + dir * 12.], stroke);
        }
    }
}

impl HookEchoApp {
    pub(super) fn shelf_products(&mut self, ui: &mut Ui, row: Rect) {
        let products = products();
        let view = &self.views[self.active];
        let selected = (view.show_radar && view.custom_product.is_none())
            .then_some((view.moment, view.moment == Moment::Velocity && view.srv));
        for (i, product) in products.iter().enumerate() {
            let relative = product.code == "SRV";
            let vertical = row.width() < 460.;
            let cell = if vertical {
                let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 33.));
                rect
            } else {
                super::presets::cells(row, i, products.len())
            };
            let label = if vertical {
                format!("{}   {}", product.code, product.title)
            } else {
                product.code.to_owned()
            };
            if super::presets::key_with_hint(
                ui, cell, &label, product.title,
                selected == Some((product.moment, relative)), product.meaning,
            )
            .clicked()
            {
                self.apply_palette(
                    super::PaletteAction::SetMoment(product.moment, relative),
                    ui.ctx(),
                );
            }
        }
    }

    pub(in crate::app) fn analysis_grid(&self) -> bool {
        LIGHTWEIGHT_VIEWER
            && self.analyst_open
            && matches!(self.views.len(), 2 | 4)
            && !self.obs_mode
            && !self.comparing_forecast()
    }

    pub(in crate::app) fn analysis_focused(&self) -> bool {
        self.analysis_grid() && self.analysis_focus
    }

    pub(super) fn analysis_top_bar(&mut self, root: &mut Ui, map: Rect, toolbar: Rect) {
        let frame = egui::Frame::NONE.fill(glacier::panel());
        // Reserve the toolbar's actual height so compact layouts don't lose
        // the center of the two lower maps behind playback controls.
        let available = (map.height() - 52. - 190.).max(0.);
        egui::Panel::bottom("analysis_footer")
            .exact_size((map.bottom() - toolbar.top()).min(available))
            .frame(frame)
            .resizable(false)
            .show_separator_line(false)
            .show(root, |_| {});
        egui::Panel::top("analysis_status")
            .exact_size(52.)
            .resizable(false)
            .frame(frame)
            .show_separator_line(false)
            .show(root, |ui| {
                glacier::apply(ui);
                let width = ui.available_width();
                let compact = width < 600.;
                let pad = if compact { 4. } else { 10. };
                let rect = ui.max_rect().shrink2(vec2(pad, 4.));
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    rect.bottom() + 3.5,
                    Stroke::new(1., glacier::TINT),
                );
                let mut right = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                right.spacing_mut().item_spacing.x = if compact { 3. } else { 16. };
                let alerts = self.lean_warning_button(&mut right, compact);
                self.tour_anchors.alerts = Some(alerts.rect);
                if alerts.clicked() {
                    if self.map_margin_open() {
                        self.close_map_margin();
                    } else {
                        self.open_station_alerts();
                    }
                    ui.data_mut(|d| {
                        d.remove::<super::ControlsPage>(egui::Id::new(
                            "lightweight_controls_drawer",
                        ))
                    });
                }
                let proj_width = PROJECTION_WIDTH * 2. + 3.;
                let mut projection = right.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            pos2(
                                right.available_rect_before_wrap().right() - proj_width,
                                rect.top(),
                            ),
                            vec2(proj_width, 44.),
                        ))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                self.lean_projection(&mut projection);
                let mut left = rect;
                left.set_right(projection.max_rect().left() - pad);
                self.analysis_status(ui, left);
            });
    }

    fn analysis_status(&mut self, ui: &mut Ui, row: Rect) {
        if self.tool != MapTool::Interrogate
            || self.velocity_pin_pick_pending()
            || self.storm_inspector.is_picking(self.active)
        {
            self.analysis_pick = false;
        }
        let (site, info, pin) = status_controls(row, self.analysis_pin.is_some());
        let station = self.views[self.active].site.as_deref().unwrap_or("Site");
        let station_button = status_button(ui, site, "station", "Choose radar station", false);
        let painter = ui.painter_at(site);
        let y = site.center().y;
        let mut label = site.center();
        if site.width() >= 100. {
            let radio = pos2(site.left() + 22., y);
            painter.circle_filled(radio, 16., glacier::TINT);
            painter.text(
                radio,
                Align2::CENTER_CENTER,
                ph::BROADCAST,
                FontId::proportional(20.),
                glacier::accent(),
            );
            label.x += 12.;
        } else if site.width() >= 64. {
            label.x -= 8.;
        }
        if site.width() >= 64. {
            painter.text(
                pos2(site.right() - 12., y),
                Align2::CENTER_CENTER,
                ph::CARET_DOWN,
                FontId::proportional(13.),
                glacier::accent(),
            );
        }
        let size = if site.width() >= 100. { 17. } else { 14. };
        painter.text(
            label,
            Align2::CENTER_CENTER,
            station,
            FontId::proportional(size),
            TEXT,
        );
        if station_button.clicked() {
            self.site_dialog = Some(Default::default());
        }

        let pinned = self.analysis_pin.is_some();
        let pinning = self.analysis_pick;
        let (title, action) = if let Some([lon, lat]) = self.analysis_pin {
            let title = if pin.width() >= 200. {
                format!("{}  {lat:.3}, {lon:.3}   {}", ph::PUSH_PIN, ph::X)
            } else if pin.width() >= 92. {
                format!("Pinned   {}", ph::X)
            } else {
                format!("{}  {}", ph::PUSH_PIN, ph::X)
            };
            (title, "Clear pinned readings")
        } else if pinning {
            let title = if pin.width() >= 92. {
                format!("Tap map   {}", ph::X)
            } else {
                format!("Tap map\n{} Cancel", ph::X)
            };
            (title, "Cancel pin")
        } else {
            let label = if pin.width() >= 120. {
                "Pin readings"
            } else {
                "Pin"
            };
            (
                format!("{}  {label}", ph::PUSH_PIN),
                "Pin readings at next tap",
            )
        };
        let button = status_button(ui, pin, "pin", action, pinned || pinning);
        ui.painter_at(pin).text(
            pin.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(if pin.width() >= 92. {
                14.
            } else if pinning {
                11.
            } else {
                12.
            }),
            if pinned || pinning {
                AMBER
            } else {
                glacier::accent()
            },
        );
        if button.clicked() {
            self.analysis_pin = None;
            self.analysis_pick = !pinned && !pinning;
            if self.analysis_pick {
                self.tool = MapTool::Interrogate;
                self.cancel_velocity_pin_pick();
                self.storm_inspector.cancel_pick();
            }
            ui.ctx().request_repaint();
        }
        let mut info = info;
        if !self.phone_active && info.width() >= 160. {
            let target = info.with_min_x(info.right() - 94.);
            info.max.x = target.left() - 6.;
            let mut menu = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(target)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            menu.spacing_mut().interact_size.y = 38.;
            menu.menu_button(format!("{}  Panes", ph::SQUARES_FOUR), |ui| {
                ui.set_min_width(196.);
                ui.spacing_mut().interact_size.y = 36.;
                ui.strong(format!("Active pane {}", self.active + 1));
                ui.checkbox(&mut self.link_cameras, "Link cameras")
                    .named("Link cameras");
                ui.checkbox(&mut self.link_times, "Link times")
                    .named("Link times");
                if self.can_edit_layout(ui.ctx())
                    && ui
                        .button("Edit splits and charts")
                        .named("Edit splits and charts")
                        .clicked()
                {
                    self.begin_layout();
                    ui.close();
                }
            })
            .response
            .named("Pane options");
        }
        if info.width() >= 58. {
            self.analysis_scan_status(ui, info);
        }
    }

    fn analysis_scan_status(&self, ui: &Ui, info: Rect) {
        let view = &self.views[self.active];
        let room = info.width();
        let small = room < 112.;
        let grid = !view.show_radar && analysis_field(view).is_some();
        let live = view.timeline.following;
        let scan = view
            .presented_time()
            .filter(|_| view.displayed_station() == view.site.as_deref());
        let (title, subtitle, color): (String, String, Color32) = if grid {
            let names = if room >= 165. {
                ("Storm environment", "Times vary by pane")
            } else {
                ("Grids", "Pane times")
            };
            (names.0.into(), names.1.into(), MUTED)
        } else if self.interrupted_station() {
            ("Delayed".into(), "Controls".into(), AMBER)
        } else if let Some(time) = scan {
            let clock = if !live && room >= 176. {
                fmt_date_clock(time, self.active_tz())
            } else if small {
                self.active_tz().map_or_else(
                    || time.format("%H:%MZ").to_string(),
                    |tz| time.with_timezone(&tz).format("%-I:%M %p").to_string(),
                )
            } else {
                fmt_clock(time, self.active_tz(), room >= 140.)
            };
            let age = (chrono::Utc::now() - time).num_minutes().max(0);
            let state = self.scan_state();
            let state = if live && room >= 170. {
                format!("{state} · {age}m ago")
            } else if small {
                match state.as_str() {
                    "Replay paused" => "Replay".into(),
                    "LIVE · Loop off" => "Live".into(),
                    _ => state,
                }
            } else {
                state
            };
            let tint = if !live || self.lightweight_waiting_for_fresh_radar(self.active) {
                AMBER
            } else if view.timeline.playing {
                glacier::accent()
            } else {
                crate::workspace_style::MIDNIGHT_ACCENT
            };
            (clock, state, tint)
        } else {
            (
                "Loading".into(),
                (if live { "radar scan" } else { "replay" }).into(),
                MUTED,
            )
        };
        let p = ui.painter_at(info);
        let y = info.center().y;
        let left = info.left();
        if room < 290. {
            let size = if small { 11. } else { 14. };
            p.text(
                pos2(left, y - 8.),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(size),
                TEXT,
            );
            p.text(
                pos2(left, y + 9.),
                Align2::LEFT_CENTER,
                subtitle,
                FontId::proportional(size.min(12.)),
                color,
            );
            return;
        }
        let rule = Stroke::new(1., glacier::EDGE.gamma_multiply(0.7));
        p.vline(left, info.y_range().shrink(11.), rule);
        let clock = p.text(
            pos2(left + 18., y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.),
            TEXT,
        );
        let mut x = clock.right() + 14.;
        if !grid && scan.is_some() {
            p.circle_filled(pos2(x, y), 3., color);
            x += 9.;
        }
        let state = p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(13.),
            color,
        );

        // Leave room for the longest replay date and age so the link never moves during a loop.
        if room >= 490. {
            let (icon, label) = if self.analysis_focus {
                (ph::CORNERS_OUT, "Single pane")
            } else if self.link_times && self.link_cameras {
                (ph::LINK_SIMPLE, "Maps & time linked")
            } else if self.link_times {
                (ph::LINK_SIMPLE, "Time linked")
            } else if self.link_cameras {
                (ph::LINK_SIMPLE, "Maps linked")
            } else {
                (ph::SQUARES_FOUR, "Independent panes")
            };
            let divider = (left + if grid || !live { 306. } else { 255. }).max(state.right() + 16.);
            p.vline(divider, info.y_range().shrink(11.), rule);
            p.text(
                pos2(divider + 18., y),
                Align2::LEFT_CENTER,
                format!("{icon}  {label}"),
                FontId::proportional(13.),
                MUTED,
            );
        }
    }

    // Only call a scan current after the map has acknowledged that specific sweep.
    fn pane_time(&self, pane: usize, compact: bool) -> (String, Color32) {
        let view = &self.views[pane];
        let clock = |t| fmt_clock(t, self.settings.tz_for(view.site.as_deref()), !compact);
        if let Some((layer, _, source)) = analysis_field(view) {
            let source = match layer {
                crate::render::FieldLayer::Cape => {
                    if self.env_cape_ml {
                        "MLCAPE"
                    } else {
                        "SBCAPE"
                    }
                }
                crate::render::FieldLayer::Srh => {
                    if self.env_srh_km == 1 {
                        "SRH 0–1 km"
                    } else {
                        "SRH 0–3 km"
                    }
                }
                crate::render::FieldLayer::RtmaDewpoint2m => match self.analysis_source {
                    wxdata::rtma::Source::Rtma => "RTMA",
                    wxdata::rtma::Source::Urma => "URMA",
                },
                _ => source,
            };
            return match self.field_time_status(pane, layer) {
                Some((valid, _, _, true)) if self.field_aligned(pane, layer) => (
                    if compact {
                        clock(valid)
                    } else {
                        format!("{source}  ·  {}", clock(valid))
                    },
                    MUTED,
                ),
                Some((_, _, _, false)) => ("Out of sync".into(), AMBER),
                _ => {
                    use crate::app::{HealthState, RequestLane};
                    let lane = if layer.is_pane_field() {
                        RequestLane::PaneField(pane, layer)
                    } else {
                        RequestLane::Field(layer)
                    };
                    let state = match self.request_health(lane).state() {
                        HealthState::Failed => "Unavailable",
                        HealthState::Fetching => "Loading",
                        _ => "Waiting for grid",
                    };
                    (format!("{source} · {state}"), AMBER)
                }
            };
        }
        if view.displayed_time().is_some()
            && !view.alignment_acceptable(self.settings.linked_time_limit_seconds)
        {
            return ("Out of sync".into(), AMBER);
        }
        if let Some(site) = view
            .displayed_station()
            .filter(|site| Some(*site) != view.site.as_deref())
        {
            return (format!("Showing {site}"), AMBER);
        }
        if view.product_unavailable() {
            if view
                .volume
                .as_ref()
                .is_some_and(|v| wxdata::level3::is_base_frame(&v.name))
                && view.preview_base_product.is_none()
            {
                return ("Loading Level II".into(), MUTED);
            }
            if view
                .volume
                .as_ref()
                .and_then(|v| v.live_status.as_ref())
                .is_some_and(|s| s.stream_active)
            {
                return ("Waiting for sweep".into(), MUTED);
            }
            return ("Missing from scan".into(), AMBER);
        }
        let Some(time) = view
            .presented_time()
            .filter(|_| self.station_measurement_is_painted(pane))
        else {
            return if view.error.is_some() {
                ("No scan".into(), AMBER)
            } else if view.timeline.alignment_target.is_some() {
                ("Matching scan".into(), AMBER)
            } else {
                ("Loading scan".into(), MUTED)
            };
        };
        let mut text = clock(time);
        if let Some(target) = view.timeline.alignment_target {
            let offset = (time - target).num_milliseconds();
            if offset != 0 {
                let lag = format!("{:+.3}s", offset as f64 / 1000.);
                if compact {
                    return (lag, MUTED);
                }
                text.push_str(&format!("  ·  {lag}"));
            }
        }
        if !compact {
            if let Some(level) = view.painted_nexrad_level() {
                text.push_str(&format!("  ·  {}", level.label()));
            }
        }
        (text, MUTED)
    }

    pub(in crate::app) fn analysis_header(&mut self, ui: &mut Ui, pane: usize, map: Rect) {
        let phone = self.phone_active;
        let rect = if phone {
            phone_header_rect(map)
        } else {
            header_rect(map)
        };
        let active = self.active == pane;
        let view = &self.views[pane];
        let relative = view.moment == Moment::Velocity && view.srv;
        let product = products()
            .into_iter()
            .find(|p| p.moment == view.moment && (p.code == "SRV") == relative)
            .unwrap();
        let layer = analysis_field(view);
        let custom = view.custom_product.as_deref();
        let small = rect.width() < 290.;
        let compact = rect.width() < 480.;
        let model = self.model_header(pane).or_else(|| {
            (phone && self.satellite_only(pane)).then(|| {
                (
                    "Satellite".to_owned(),
                    self.layer_sat_stamp().unwrap_or_default(),
                )
            })
        });
        let title = model
            .as_ref()
            .map(|(name, _)| name.as_str())
            .or_else(|| layer.map(|(_, name, _)| name))
            .or(custom)
            .unwrap_or(
                if small && (rect.width() < 168. || product.title.len() > 14) {
                    product.compact
                } else {
                    product.title
                },
            );
        use crate::render::FieldLayer;
        let (icon, color) = if model.is_some() {
            (ph::CLOUD_RAIN, SIGNAL_YELLOW)
        } else if let Some((layer, _, _)) = layer {
            match layer {
                FieldLayer::Cape => (ph::LIGHTNING, AMBER),
                FieldLayer::GoesC13 => (ph::CLOUD, glacier::accent()),
                FieldLayer::RtmaDewpoint2m => (ph::DROP, SIGNAL_YELLOW),
                FieldLayer::Srh => (ph::SPIRAL, LILAC),
                _ => (ph::STACK, glacier::accent()),
            }
        } else if custom.is_some() {
            (ph::STACK, glacier::accent())
        } else {
            (product.icon, product.color)
        };
        let (mut status, ink) = model.as_ref().map_or_else(
            || self.pane_time(pane, compact && !phone),
            |(_, valid)| (valid.clone(), SIGNAL_YELLOW),
        );
        if phone && model.is_none() && layer.is_none() {
            // In a comparison the actual sweep time matters more than an offset
            // on its own. The picker retains the full offset, source and mask.
            if let Some((time, _)) = status.split_once("  ·  ") {
                status.truncate(time.len());
            }
            if custom.is_none() && ink != AMBER && rect.width() >= 178. {
                status = format!("{} · {status}", product.code);
            }
        } else if model.is_none() && layer.is_none() {
            if let Some(filter) = self.mask_caption(pane) {
                status = format!("{filter} · {status}");
            }
        }
        let reading = if self.radar_only_active() || (model.is_some() && compact) {
            None
        } else if let Some(point) = self.linked_probe {
            Some(self.analysis_reading(pane, point))
        } else if !view.show_radar && layer.is_some() && ink != AMBER {
            let (x, y) = view.camera.center;
            let (lon, lat) = crate::render::mercator::world_to_lonlat(x, y);
            let value = self.analysis_reading(pane, [(lon + 180.).rem_euclid(360.) - 180., lat]);
            Some(format!("Center · {value}"))
        } else {
            None
        };
        let p = ui.painter_at(rect);
        let (pick, expand) = header_controls(rect);
        if phone {
            let edge = if active {
                crate::workspace_style::NEON_GREEN
            } else {
                glacier::EDGE
            };
            p.rect(rect, 12, SURFACE, Stroke::new(1., edge), StrokeKind::Inside);
            p.vline(
                expand.left(),
                rect.y_range().shrink(10.),
                Stroke::new(1., glacier::EDGE),
            );
        } else {
            p.rect_filled(rect, 0, if active { glacier::TINT } else { SURFACE });
        }
        let button = |r, key| {
            ui.interact(r, ui.id().with(("analysis", pane, key)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        let picker = button(pick, 0).named(&format!("Change product in pane {}", pane + 1));
        let zoom = button(expand, 1).named(&if self.analysis_focus {
            "Restore analysis grid".into()
        } else {
            format!("Expand pane {}", pane + 1)
        });
        for response in [&picker, &zoom] {
            if response.hovered() || response.has_focus() {
                p.rect_filled(response.rect, 7, Color32::from_white_alpha(18));
                if response.has_focus() {
                    p.rect_stroke(
                        response.rect,
                        7,
                        Stroke::new(1., glacier::accent()),
                        StrokeKind::Inside,
                    );
                }
            }
        }
        let center = rect.center().y;
        p.text(
            expand.center(),
            Align2::CENTER_CENTER,
            if self.analysis_focus {
                ph::CORNERS_IN
            } else {
                ph::CORNERS_OUT
            },
            FontId::proportional(18.),
            MUTED,
        );
        let mut x = pick.left()
            + if small && (!phone || rect.width() < 178.) {
                5.
            } else {
                10.
            };
        if !small {
            let badge = Rect::from_center_size(pos2(x + 15., center), vec2(30., 30.));
            p.rect_filled(badge, 8, color.gamma_multiply(0.14));
            p.text(
                badge.center(),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(20.),
                color,
            );
            x += 40.;
        }
        let mut right = expand.left() - 5.;
        if !compact {
            if let Some(value) = &reading {
                let value_rect = p.text(
                    pos2(right - 9., center),
                    Align2::RIGHT_CENTER,
                    value,
                    FontId::proportional(16.),
                    if self.analysis_pin.is_some() {
                        AMBER
                    } else {
                        color
                    },
                );
                right = value_rect.left() - 13.;
                p.vline(
                    right,
                    rect.y_range().shrink(12.),
                    Stroke::new(1., glacier::EDGE),
                );
                right -= 10.;
            }
        }
        let binding;
        let title = if !phone && self.settings.radar_layout.active.is_some() && !small {
            binding = format!("{}  ·  {title}", pane + 1);
            &binding
        } else {
            title
        };
        let name = fitted(
            &p,
            title,
            if small { 13. } else { 15. },
            if small && !phone { color } else { TEXT },
            right - x - 16.,
        );
        let end = x + name.size().x;
        p.galley(pos2(x, center - 9. - name.size().y / 2.), name, TEXT);
        p.text(
            pos2(end + 10., center - 8.),
            Align2::CENTER_CENTER,
            ph::CARET_DOWN,
            FontId::proportional(12.),
            MUTED,
        );
        let (detail, tint) = match &reading {
            Some(value) if compact && ink != AMBER => (
                value.as_str(),
                if self.analysis_pin.is_some() {
                    AMBER
                } else {
                    color
                },
            ),
            _ if phone && ink == MUTED => (
                status.as_str(),
                if active {
                    crate::workspace_style::NEON_GREEN
                } else {
                    MUTED
                },
            ),
            _ => (status.as_str(), ink),
        };
        let label = fitted(&p, detail, if small { 11.5 } else { 12. }, tint, right - x);
        p.galley(pos2(x, center + 10. - label.size().y / 2.), label, tint);

        if zoom.clicked() {
            self.active = pane;
            self.analysis_focus = !self.analysis_focus;
            ui.ctx().request_repaint();
        }
        if picker.clicked() {
            self.active = pane;
        }
        // Anchor near this pane, keeping the whole product list in the viewport
        // even when a lower-pane title is close to the toolbar.
        let screen = ui.ctx().content_rect().shrink(6.);
        let width = screen.width().min(360.);
        let height = screen.height().min(562.);
        let origin = pos2(
            pick.left().min(screen.right() - width).max(screen.left()),
            (pick.bottom() + 4.)
                .min(screen.bottom() - height)
                .max(screen.top()),
        );
        let frame = super::national::surface().inner_margin(glacier::PANEL_PADDING);
        let content = vec2(width, height) - frame.total_margin().sum();
        if let Some(menu) = egui::Popup::from_toggle_button_response(&picker)
            .at_position(origin)
            .align_alternatives(&[])
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .align(egui::RectAlign::BOTTOM_START)
            .gap(0.)
            .width(width)
            .frame(frame)
            .show(|ui| self.analysis_picker(ui, pane, content.x, content.y))
        {
            self.mobile_occlusion.push(menu.response.rect);
        }
    }

    fn analysis_picker(&mut self, ui: &mut Ui, pane: usize, width: f32, height: f32) {
        let ctx = ui.ctx().clone();

        ui.set_width(width);
        glacier::apply(ui);
        let top = ui.cursor().top();
        let view = &self.views[pane];
        let selected = analysis_field(view).is_none() && view.custom_product.is_none();
        let selected =
            selected.then_some((view.moment, view.moment == Moment::Velocity && view.srv));
        ui.allocate_ui_with_layout(
            vec2(width, glacier::TARGET),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(
                    RichText::new(format!("Pane {}  ·  Radar product", pane + 1))
                        .size(16.)
                        .strong()
                        .color(TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(glacier::header_button(ph::X))
                        .named("Close product picker")
                        .clicked()
                    {
                        ui.close();
                    }
                });
            },
        );
        ui.spacing_mut().item_spacing.y = crate::ui::m3::SP_1;
        let (status, ink) = self.pane_time(pane, false);
        ui.label(RichText::new(status).color(ink).size(12.));
        if let Some((
            m @ (Moment::Reflectivity
            | Moment::CorrelationCoefficient
            | Moment::DifferentialReflectivity),
            _,
        )) = selected
        {
            let caption = if m == Moment::Reflectivity {
                "Adjust gate filter".to_owned()
            } else {
                self.mask_caption(pane)
                    .unwrap_or_else(|| "Filter by reflectivity".into())
            };
            if ui
                .add_sized([width, glacier::TARGET], egui::Button::new(&caption))
                .named(&caption)
                .clicked()
            {
                super::open_colors(&ctx, m);
                ui.close();
            }
        }
        ui.add_space(4.);

        let height = height - (ui.cursor().top() - top);
        egui::ScrollArea::vertical()
            .id_salt(("analysis_products", pane))
            .min_scrolled_height(height.max(70.))
            .max_height(height.max(70.))
            .show(ui, |ui| {
                for product in products() {
                    let relative = product.code == "SRV";
                    let active = selected == Some((product.moment, relative));
                    if product_button(ui, &product, active) {
                        self.active = pane;
                        self.select_analysis_product(product.moment, relative, &ctx);
                        ui.close();
                    }
                }
                ui.add_space(4.);
                let tip = if self.phone_active {
                    "Tap the map to compare readings. Tap the expand icon to focus on one pane."
                } else if ctx.content_rect().width() >= 650. {
                    "Hold Alt over the map for scan details. Open Controls for more tools."
                } else {
                    "Tap Pin, then tap the map to compare readings. Open Controls for more tools."
                };
                ui.label(RichText::new(tip).size(12.).color(MUTED));
            });
    }
}

// Reserve station and pin targets first. The readout can collapse because
// each pane also shows the valid time of its own scan.
fn status_controls(row: Rect, pinned: bool) -> (Rect, Rect, Rect) {
    let width = row.width();
    let (station, pin, gap): (f32, f32, f32) = if width >= 460. {
        (118., if pinned { 208. } else { 134. }, 12.)
    } else if width >= 300. {
        (80., 96., 8.)
    } else if width >= 186. {
        (68., 50., 5.)
    } else {
        (68., 48., 4.)
    };
    let site = row.with_max_x(row.left() + station.min(width - pin - 2.));
    let pin = row.with_min_x(row.right() - pin);
    let info = row
        .with_min_x(site.right() + gap)
        .with_max_x(pin.left() - gap);
    (site, info, pin)
}

fn status_button(ui: &Ui, rect: Rect, id: &str, name: &str, active: bool) -> egui::Response {
    let response = ui
        .interact(rect, ui.id().with(id), Sense::click())
        .named(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if active {
        AMBER.gamma_multiply(0.13)
    } else if response.hovered() || response.has_focus() {
        glacier::TINT
    } else {
        Color32::TRANSPARENT
    };
    let edge = if response.has_focus() {
        Stroke::new(1., glacier::accent())
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect.shrink2(vec2(0., 4.)),
        9,
        fill,
        edge,
        StrokeKind::Inside,
    );
    response
}

const PROJECTION_WIDTH: f32 = 44.;

pub(super) fn projection_segment(ui: &mut Ui, active: bool, label: &str) -> egui::Response {
    let (id, rect) = ui.allocate_space(vec2(PROJECTION_WIDTH, 44.));
    super::arrange::control(ui, label, rect, |ui, rect| {
        let response = ui.interact(rect, id, Sense::click());
        let painter = ui.painter_at(rect);
        let ink = crate::workspace_style::active();
        let accent = ink.selection_green();
        let midnight = ink.bg == Color32::BLACK;
        let fill = if active {
            ink.surface.lerp_to_gamma(accent, 0.16)
        } else if response.hovered() {
            ink.surface.lerp_to_gamma(ink.text, 0.12)
        } else if midnight {
            Color32::from_gray(10)
        } else {
            ink.bg
        };
        let edge = if response.has_focus() {
            ink.text
        } else if active {
            ink.surface.lerp_to_gamma(accent, 0.36)
        } else if midnight {
            Color32::from_gray(49)
        } else {
            ink.border
        };
        painter.rect(
            rect.shrink2(vec2(1., 6.)),
            6,
            fill,
            Stroke::new(1., edge),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.),
            if active { accent } else { ink.text },
        );
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
}

fn product_button(ui: &mut Ui, product: &Product, active: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
    let response = response
        .named_toggle(&format!("Use {} in this pane", product.code), active)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(r);
    if active || response.hovered() || response.has_focus() {
        p.rect_filled(
            r,
            8,
            if active {
                glacier::SELECTED
            } else {
                glacier::TINT
            },
        );
    }
    if response.has_focus() {
        p.rect_stroke(r, 8, Stroke::new(1., glacier::accent()), StrokeKind::Inside);
    }
    let center = r.center().y;
    let x = r.left() + 50.;
    p.text(
        pos2(r.left() + 24., center),
        Align2::CENTER_CENTER,
        product.code,
        FontId::proportional(13.),
        product.color,
    );
    let name = fitted(&p, product.title, 14., TEXT, r.right() - x - 26.);
    p.galley(pos2(x, center - 17.), name, TEXT);
    if active {
        p.text(
            pos2(r.right() - 16., center - 9.),
            Align2::CENTER_CENTER,
            ph::CHECK,
            FontId::proportional(16.),
            TEXT,
        );
    }
    let meaning = fitted(
        &p,
        product.meaning,
        12.,
        if active { TEXT } else { MUTED },
        r.right() - x - 4.,
    );
    p.galley(pos2(x, center + 2.), meaning, TEXT);
    response.clicked()
}

fn fitted(
    p: &egui::Painter,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap.max_rows = 1;
    job.wrap.max_width = width.max(1.);
    job.wrap.break_anywhere = true;
    p.layout_job(job)
}

fn header_controls(rect: Rect) -> (Rect, Rect) {
    let frame = rect.shrink(2.);
    let cut = frame.right() - 44.;
    let pick = Rect::from_min_max(
        frame.min,
        pos2(cut.min(frame.left() + 247.), frame.bottom()),
    );
    let expand = Rect::from_min_max(pos2(cut, frame.top()), frame.max);
    (pick, expand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_compare_floating_controls_fit_quad_and_leave_dual_swap_clear() {
        for width in [280., 320., 390., 430., 580.] {
            let map = Rect::from_min_size(pos2(6., 70.), vec2(width - 12., 416.));
            for count in [2, 4] {
                for pane in crate::app::pane_rects(map, count, Some(true)) {
                    let chip = phone_header_rect(pane);
                    assert!(pane.contains_rect(chip));
                    let (product, expand) = header_controls(chip);
                    for target in [product, expand] {
                        assert!(target.width() >= 44. && target.height() >= 44.);
                    }
                    if count == 2 {
                        assert!(chip.right() <= map.right() - 58.);
                    }
                }
            }
        }
    }

    #[test]
    fn station_and_pin_keep_their_touch_targets_when_the_clock_collapses() {
        for width in [94., 121., 194., 200., 300., 460., 750., 1100.] {
            let row = Rect::from_min_size(pos2(4., 4.), vec2(width, 44.));
            for pinned in [false, true] {
                let (site, info, pin) = status_controls(row, pinned);
                assert!(row.contains_rect(site) && row.contains_rect(pin));
                assert!(site.width() >= 44. && pin.width() >= 44.);
                assert!(site.right() < pin.left());
                if width >= 194. {
                    assert!(info.width() >= 58.);
                    assert!(site.right() < info.left() && info.right() < pin.left());
                }
            }
        }
    }

    #[test]
    fn product_headers_fit_in_their_map_and_keep_touch_targets() {
        for width in [280., 320., 393., 675., 890., 976., 1280., 1392.] {
            let map = Rect::from_min_size(pos2(8., 60.), vec2(width - 16., 500.));
            for pane in crate::app::pane_rects(map, 4, None) {
                let (product, expand) = header_controls(header_rect(pane));
                assert!(pane.contains_rect(product) && pane.contains_rect(expand));
                assert!(product.right() <= expand.left());
                for target in [product, expand] {
                    assert!(target.width() >= 44. && target.height() >= 44.);
                }
            }
        }
    }

    #[test]
    fn picker_leads_with_the_grid_and_offers_every_radar_moment() {
        let choices = products();
        assert_eq!(
            choices[..4].iter().map(|p| p.moment).collect::<Vec<_>>(),
            crate::app::STORM_ANALYSIS_MOMENTS
        );
        for moment in Moment::ALL {
            assert_eq!(
                choices
                    .iter()
                    .filter(|p| p.moment == moment && p.code == moment.short_name())
                    .count(),
                1
            );
        }
        assert_eq!(
            choices
                .iter()
                .filter(|p| p.code == "SRV" && p.moment == Moment::Velocity)
                .count(),
            1
        );
    }
}
