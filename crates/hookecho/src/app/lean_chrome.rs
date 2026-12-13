use super::*;
use crate::theme::glacier;
use crate::ui::a11y::Named as _;

pub(super) mod colors;
pub(super) mod detail;
mod playback;
mod toolbar;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ControlsPage {
    Home,
    Settings,
    MapColors { from_display: bool },
    Playback,
    Display,
    RadarDetail,
    WarningPreferences,
}

impl ControlsPage {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Controls",
            Self::Settings => "Settings",
            Self::MapColors { .. } => "Map & colors",
            Self::Playback => "Playback",
            Self::Display => "Display",
            Self::RadarDetail => "Radar detail",
            Self::WarningPreferences => "Warning preferences",
        }
    }
}

impl HookEchoApp {
    pub(super) fn start_lightweight(&mut self, ctx: &egui::Context) {
        self.open_lean_radar(ctx);
        self.firstrun.open = false;
        self.tour.open = false;
        self.quick_start_offer = false;
        self.station_inspector_due = None;
        self.panel_open = false;
        self.basemap_open = false;
        self.obs_mode = false;
        self.autoplay_pending = true;
        self.active_workspace = None;
        for overlay in OverlayToggle::ALL {
            *self.overlay_flag(overlay) = overlay.visible_in_lightweight();
        }
        self.filters = OverlayFilters {
            show_alerts: true,
            show_mds: false,
            show_watches: false,
            show_cells: false,
            show_tracks: false,
            ..Default::default()
        };
        let view = &mut self.views[self.active];
        if view.basemap.weather_product_kind().is_some() {
            view.basemap = crate::tiles::BasemapStyle::default();
        }
        view.show_radar = true;
        view.show_legend = true;
        view.fields_on.clear();
        view.moment = Moment::Reflectivity;
        view.custom_product = None;
        view.tilt = 0;
        view.srv = false;
        view.timeline.go_head();
        view.satellite.time = None;
        self.rebuild_overlays();
    }

    pub(super) fn uses_single_phone_pane(&self, ctx: &egui::Context) -> bool {
        self.views.len() > 1 && !LIGHTWEIGHT_VIEWER && chrome::compact(ctx)
    }

    pub(super) fn lean_chrome(&mut self, ctx: &egui::Context, root: &mut egui::Ui) {
        let map = root.available_rect_before_wrap();
        self.chrome_rect = map;
        // The phone's warning sheet already owns the bottom edge and its footer.
        if self.map_margin_open() && ctx.content_rect().width() < 600.0 {
            return;
        }
        let national = self.lean_national_active();
        let analysis = self.analyst_open;
        let width = (map.width() - 36.0).clamp(1.0, 440.0);
        let id = egui::Id::new("lightweight_controls_drawer");
        let previous = ctx.data(|data| data.get_temp::<ControlsPage>(id));
        let mut page = previous.filter(|page| !national || *page != ControlsPage::RadarDetail);
        let focus_id = id.with("focus");
        let entering = ctx.data_mut(|data| data.remove_temp::<bool>(focus_id).unwrap_or(false));
        let restore = ctx.data_mut(|data| data.remove_temp::<Option<ControlsPage>>(id.with("restore"))).flatten().or(previous);
        if page.is_some()
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|memory| memory.top_modal_layer().is_none())
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            page = None;
        }

        let toolbar = egui::Area::new(egui::Id::new("lightweight_toolbar"))
            .order(egui::Order::Foreground)
            .constrain_to(map)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -12.0))
            .show(ctx, |ui| self.lean_toolbar(ui, map.width(), &mut page, restore));
        self.mobile_occlusion.push(toolbar.response.rect);
        if let Some(current) = page {
            use egui_phosphor::regular as ph;
            let picker = matches!(current, ControlsPage::MapColors { .. });
            // Leave the storm in the center visible while comparing styles.
            let beside = picker && map.width() >= 980.0;
            let offset_x = if beside { (map.width() - width) * 0.5 - 24.0 } else { 0.0 };
            let height = toolbar.response.rect.top() - map.top() - if beside { 110.0 } else { 30.0 };
            let drawer = egui::Area::new(id)
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::CENTER_BOTTOM,
                    egui::vec2(offset_x, toolbar.response.rect.top() - map.bottom() - 6.0))
                .show(ctx, |ui| {
                    lean_surface().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(width);
                        glacier::apply(ui);
                        // The Area's last measured height can be shorter than the next page.
                        ui.set_max_height(height.max(70.0));
                        ui.spacing_mut().interact_size.y = 44.0;
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        let top = ui.cursor().top();
                        ui.horizontal(|ui| {
                            let root_page = matches!(current, ControlsPage::Home | ControlsPage::RadarDetail);
                            if !root_page {
                                let (parent, name) = match current {
                                    ControlsPage::MapColors { from_display: true } => (ControlsPage::Display, "Back to display"),
                                    ControlsPage::Settings | ControlsPage::MapColors { .. } => (ControlsPage::Home, "Back to map controls"),
                                    _ => (ControlsPage::Settings, "Back to settings"),
                                };
                                let back = ui.add(egui::Button::new(egui::RichText::new(ph::CARET_LEFT).size(18.0))
                                    .corner_radius(8).min_size(egui::vec2(44.0, 44.0))).named(name);
                                if entering { back.request_focus(); }
                                if back.clicked() { page = Some(parent); }
                            }
                            ui.heading(egui::RichText::new(current.title()).size(18.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let close = if picker || current == ControlsPage::RadarDetail {
                                    egui::Button::new(egui::RichText::new("Done").strong().color(glacier::ON_ACCENT))
                                        .fill(glacier::ACCENT).corner_radius(9).min_size(egui::vec2(66.0, 44.0))
                                } else {
                                    egui::Button::new(ph::X).min_size(egui::vec2(44.0, 44.0))
                                };
                                let close = ui.add(close).named("Close controls");
                                if entering && root_page { close.request_focus(); }
                                if close.clicked() {
                                    page = None;
                                    ctx.data_mut(|data| data.insert_temp(id.with("restore"), Some(current)));
                                }
                            });
                        });
                        ui.separator();
                        if picker {
                            let remaining = height - (ui.cursor().top() - top);
                            self.lean_colors(ui, remaining, entering);
                            return;
                        }
                        let header = ui.cursor().top() - top;
                        let scroll = egui::ScrollArea::vertical().id_salt(current)
                            .auto_shrink([false, true]).max_height((height - header).max(25.0));
                        let scroll = if entering { scroll.vertical_scroll_offset(0.0) } else { scroll };
                        scroll.show(ui, |ui| self.lean_controls_page(ui, ctx, current, &mut page));
                    });
                });
            self.mobile_occlusion.push(drawer.response.rect);
        }
        if page != previous {
            ctx.data_mut(|data| {
                if let Some(page) = page {
                    data.insert_temp(id, page);
                    data.insert_temp(focus_id, true);
                } else {
                    data.remove::<ControlsPage>(id);
                }
            });
            ctx.request_repaint();
        }

        let alerts = egui::Area::new(egui::Id::new("lightweight_warning_button"))
            .order(egui::Order::Foreground)
            .constrain_to(map)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 28.0))
            .show(ctx, |ui| {
                lean_surface().show(ui, |ui| {
                    glacier::apply(ui);
                    if self.lean_warning_button(ui, map.width() < 560.0).clicked() {
                        if self.map_margin_open() { self.close_map_margin(); }
                        else { self.open_station_alerts(); }
                        ctx.data_mut(|data| data.remove::<ControlsPage>(id));
                    }
                });
            });
        self.mobile_occlusion.push(alerts.response.rect);
        // Keep the view switch under the legend. On phones the station card can
        // occupy the entire left side, so stack the switch below Warnings.
        let wide = map.width() >= 890.0;
        if page.is_none() || (wide && map.height() >= 720.0) {
            let (anchor, offset) = if wide {
                (egui::Align2::CENTER_TOP, egui::vec2(0.0, 28.0))
            } else {
                (egui::Align2::RIGHT_TOP, egui::vec2(-12.0, alerts.response.rect.bottom() - map.top() + 6.0))
            };
            let projection = egui::Area::new("lightweight_projection".into())
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(anchor, offset)
                .show(ctx, |ui| {
                    lean_surface().show(ui, |ui| self.lean_projection(ui, wide));
                });
            self.mobile_occlusion.push(projection.response.rect);
        }
        if !analysis {
            let status = egui::Area::new(egui::Id::new("lightweight_status"))
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 28.0))
                .show(ctx, |ui| {
                    lean_surface().show(ui, |ui| {
                        glacier::apply(ui);
                        ui.set_max_width((map.width() - 150.0).clamp(88.0, 330.0));
                        if national {
                            let stamp = self.field_state(self.active, crate::render::FieldLayer::Mrms)
                                .and_then(|state| state.metadata.as_ref())
                                .map(|(_, stamp)| crate::timefmt::fmt_clock(stamp.valid_time, self.active_tz(), false));
                            ui.small(stamp.map_or_else(|| "Loading national radar".into(), |time| format!("MRMS · {time}")));
                        } else {
                            self.lean_radar_status(ui);
                            if self.filters.show_alerts {
                                if let Some(notice) = self.archive_warning_notice(self.archive_warning_frame()) {
                                    ui.small(notice);
                                }
                            }
                            self.lean_warning_status(ui);
                        }
                        let day = self.filters.outlook_day;
                        if day != 0 {
                            let status = self.displayed_outlook().and_then(|layer| layer.area_status.as_deref());
                            if let Some(status) = status {
                                ui.small(format!("Current SPC Day {day} · {status}"));
                            } else if !self.views[self.active].timeline.following {
                                ui.small(format!("Current SPC Day {day} outlook"));
                            }
                        }
                    });
                });
            self.mobile_occlusion.push(status.response.rect);
        }
        self.lean_warning_details(ctx);
    }

    fn lean_projection(&mut self, ui: &mut egui::Ui, wide: bool) {
        use egui_phosphor::regular as ph;
        let tilted = self.views[self.active].camera.pitch_deg > 0.0;
        ui.horizontal(|ui| {
            glacier::apply(ui);
            ui.spacing_mut().item_spacing.x = 3.0;
            for (raised, icon, label, name) in [
                (false, ph::MAP_TRIFOLD, "2D", "2D map"),
                (true, ph::CUBE, "3D", "3D map"),
            ] {
                let active = raised == tilted;
                let text = egui::RichText::new(label).strong().size(15.0);
                let button = if wide {
                    glacier::tab(active, (egui::RichText::new(icon).size(19.0), text))
                } else {
                    glacier::tab(active, text)
                };
                let choice = ui.add(button.corner_radius(7).min_size(egui::vec2(if wide { 68.0 } else { 44.0 }, 44.0)))
                    .named_toggle(name, active);
                let hint = if raised { "Tilt the map. Peaks show rain intensity, not altitude." }
                    else { "Return to a flat, north-up map" };
                if choice.on_hover_text(hint).clicked() {
                    let view = &mut self.views[self.active];
                    view.camera_motion.cancel();
                    view.camera.set_globe(false);
                    if raised {
                        if !tilted { view.camera.set_orientation(45.0, view.camera.bearing_deg); }
                        self.hint("lean_map_3d", "3D peaks show rain intensity, not altitude. Adjust the angle in Settings → Display.");
                    } else {
                        view.camera.reset_orientation();
                    }
                }
            }
        });
    }

    fn lean_controls_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, current: ControlsPage, page: &mut Option<ControlsPage>) {
        use egui_phosphor::regular as ph;
        match current {
            ControlsPage::Home => {
                let national = self.lean_national_active();
                let analysis = self.analyst_open;
                ui.strong("Radar view");
                ui.horizontal_wrapped(|ui| {
                    let local = !analysis && !national;
                    if ui.add(glacier::tab(local, "Radar")).named_toggle("Local radar", local).clicked() {
                        self.open_lean_radar(ctx);
                        *page = None;
                    }
                    if ui.add(glacier::tab(national, "National Overview")).named_toggle("National Overview", national).clicked() {
                        self.open_lean_national(ctx);
                        *page = None;
                    }
                    if ui.add(glacier::tab(analysis, "Analysis")).named_toggle("Analysis mode", analysis).clicked() {
                        self.open_lean_analysis(ctx);
                        *page = None;
                    }
                });
                if self.lean_map_actions(ui, national) { *page = None; }
                if colors::shortcut(ui) {
                    *page = Some(ControlsPage::MapColors { from_display: false });
                }
                if !national {
                    ui.separator();
                    self.lean_loop_controls(ui);
                }
                if analysis {
                    ui.separator();
                    ui.strong("Analysis tools");
                    self.lean_analysis_controls(ui, ctx);
                }
                ui.separator();
                if lean_controls_link(ui, ControlsPage::Settings, ph::GEAR) {
                    *page = Some(ControlsPage::Settings);
                }
            }
            ControlsPage::Settings => {
                for (destination, icon) in [
                    (ControlsPage::Playback, ph::PLAY),
                    (ControlsPage::Display, ph::STACK),
                    (ControlsPage::WarningPreferences, ph::BELL),
                ] {
                    if lean_controls_link(ui, destination, icon) { *page = Some(destination); }
                }
            }
            ControlsPage::Playback => self.lean_playback_settings(ui),
            ControlsPage::MapColors { .. } => unreachable!("Map & colors has a fixed tab bar"),
            ControlsPage::Display => {
                if colors::shortcut(ui) {
                    *page = Some(ControlsPage::MapColors { from_display: true });
                }
                let camera = &mut self.views[self.active].camera;
                if camera.pitch_deg > 0.0 {
                    ui.strong("3D map");
                    let (mut tilt, mut bearing) = (camera.pitch_deg, camera.bearing_deg);
                    let angle = ui.add(egui::Slider::new(&mut tilt, 2.0..=60.0).suffix("°").text("Map tilt"));
                    let rotation = ui.add(egui::Slider::new(&mut bearing, 0.0..=359.0).suffix("°").text("Bearing"));
                    if angle.changed() || rotation.changed() { camera.set_orientation(tilt, bearing); }
                }
                if !self.lean_national_active() {
                    ui.strong("Radar edges");
                    self.radar_sampling_controls(ui);
                }
                let opacity = ui.add(egui::Slider::new(&mut self.views[self.active].appearance.opacity, 0.0..=1.0)
                    .text("Radar opacity"));
                crate::ui::a11y::record_target(&opacity, "Radar opacity");
                if ui.checkbox(&mut self.settings.reduce_motion, "Reduce motion").changed() {
                    self.request_settings_save();
                }
            }
            ControlsPage::RadarDetail => {
                if !self.analyst_open {
                    self.lean_radar_source_control(ui);
                    ui.add_space(3.0);
                    ui.separator();
                    ui.add_space(3.0);
                }
                self.lean_tilt_controls(ui);
            }
            ControlsPage::WarningPreferences => {
                ui.strong("Storm tracks");
                ui.label("Time marks show estimated positions every 15 minutes after the report. Tracks end when the warning expires.");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let width = (ui.available_width() - 12.0) / 4.0;
                    for minutes in [0, 15, 30, 45] {
                        let selected = self.settings.warning_horizon() == minutes;
                        let (label, name) = if minutes == 0 {
                            ("Off".to_owned(), "Warning tracks off".to_owned())
                        } else {
                            (format!("{minutes} min"), format!("Time marks: {minutes} min"))
                        };
                        let button = glacier::tab(selected, egui::RichText::new(label)
                            .size(if width < 72.0 { 12.0 } else { 14.0 })).corner_radius(8);
                        if ui.add_sized([width, 44.0], button).named_toggle(&name, selected).clicked() {
                            self.settings.warning_track_minutes = minutes;
                            self.settings_checked = None;
                            self.request_settings_save();
                        }
                    }
                });
                ui.separator();
                let mute = ui.checkbox(&mut self.settings.mute_alerts, "Mute warning tone");
                crate::ui::a11y::record_target(&mute, "Mute warning tone");
                if mute.changed() { self.request_settings_save(); }
            }
        }
    }

    fn set_lean_palette(&mut self, moment: Moment, value: Option<String>) {
        let key = moment.short_name();
        if let Some(value) = value {
            self.settings.palettes.insert(key.into(), value);
        } else {
            self.settings.palettes.remove(key);
        }
        for view in &mut self.views {
            view.appearance.palettes.remove(key);
        }
        for session in [&mut self.radar_session, &mut self.analyst_session, &mut self.workspace_return_session]
            .into_iter().flatten() {
            for pane in &mut session.workspace.panes {
                pane.appearance.palettes.remove(key);
            }
        }
        self.settings_checked = None;
        self.request_settings_save();
    }

    fn lean_playback_settings(&mut self, ui: &mut egui::Ui) {
        self.lean_loop_presets(ui);
        self.lean_loop_controls(ui);
        let mut hold = self.settings.playback_end_hold().as_secs_f32();
        let hold_slider = ui.add(egui::Slider::new(&mut hold, 0.0..=5.0)
            .step_by(0.5).suffix(" s").text("Hold newest scan"));
        crate::ui::a11y::record_target(&hold_slider, "Hold newest scan");
        let hold_changed = hold_slider.changed();
        if hold_changed {
            self.settings.playback_hold_ms = (hold * 1000.0).round() as u32;
            self.request_settings_save();
        }
    }

    fn lean_radar_status(&mut self, ui: &mut egui::Ui) {
        let view = &self.views[self.active];
        let scan = view.presented_time();
        let selected = view.site.as_deref().unwrap_or("Radar");
        let displayed = view.painted_frame_details().and_then(|frame| frame["site"].as_str())
            .or_else(|| view.displayed_station()).unwrap_or(selected);
        let tz = self.settings.tz_for(Some(displayed));
        let archive = !view.timeline.following;
        let waiting = self.lightweight_waiting_for_fresh_radar(self.active)
            && (scan.is_some() || self.boot_at.elapsed() >= Duration::from_secs(5));
        let clock = scan.map(|time| crate::timefmt::fmt_clock(time, tz, false));
        let level = view.painted_nexrad_level();
        let detail = if let Some(time) = scan {
            if displayed != selected {
                format!("Showing {displayed} · Loading {selected}")
            } else if archive {
                let day = tz.map_or(time.date_naive(), |zone| time.with_timezone(&zone).date_naive());
                format!("Archive · {}", day.format("%b %-d, %Y"))
            } else if waiting {
                "Waiting for fresh radar".into()
            } else {
                let age = (Utc::now() - time).num_minutes().max(0);
                if level.is_some() { format!("{age} min ago") }
                else { format!("{age} min ago · {}", view.radar_source_label()) }
            }
        } else if archive {
            "Loading archive".into()
        } else if waiting {
            "Waiting for fresh radar".into()
        } else {
            "Loading latest scan".into()
        };
        let secondary = if archive || waiting || displayed != selected {
            egui::Color32::from_rgb(255, 211, 129)
        } else {
            egui::Color32::from_rgb(188, 207, 220)
        };
        ui.horizontal(|ui| {
            let label = egui::RichText::new(format!("{displayed} {}", egui_phosphor::regular::CARET_DOWN))
                .size(15.0).strong().color(glacier::ACCENT);
            let station = egui::Button::new(label).min_size(egui::vec2(0.0, 44.0));
            if ui.add(station).named("Choose radar station").clicked() {
                self.site_dialog = Some(Default::default());
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if let Some(clock) = clock {
                    ui.spacing_mut().interact_size.y = 17.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(egui::RichText::new(clock).strong().size(15.0));
                        if let Some(level) = level {
                            let label = egui::RichText::new(level.label()).strong().size(13.0).color(glacier::ACCENT);
                            ui.add(egui::Label::new(label).extend());
                        }
                    });
                }
                ui.label(egui::RichText::new(detail).size(12.0).color(secondary));
            });
        });
    }
}

fn lean_controls_link(ui: &mut egui::Ui, page: ControlsPage, icon: &str) -> bool {
    let title = page.title();
    let button = egui::Button::new((icon, title)).right_text(egui_phosphor::regular::CARET_RIGHT)
        .min_size(egui::vec2(ui.available_width(), 44.0));
    ui.add(button).named(title).clicked()
}

fn lean_surface() -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(21, 26, 32))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(81, 97, 107)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(6, 4))
}
