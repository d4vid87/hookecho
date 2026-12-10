use super::*;
use crate::ui::a11y::Named as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ControlsPage {
    Home,
    Settings,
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
        let mut page = previous;
        let focus_id = id.with("focus");
        let entering = ctx.data_mut(|data| data.remove_temp::<bool>(focus_id).unwrap_or(false));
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
            .show(ctx, |ui| {
                lean_surface().show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 40.0;
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let available = egui::vec2((map.width() - 24.0).clamp(1.0, 480.0), 40.0);
                    let row = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
                    ui.allocate_ui_with_layout(available, row, |ui| {
                        let open = page.is_some();
                        let handle = ui.add(egui::Button::selectable(open, "Controls")
                            .min_size(egui::vec2(72.0, 40.0))).named_toggle("Map controls", open);
                        if !open && (entering || previous.is_some()) { handle.request_focus(); }
                        let grip = handle.rect.center_top() + egui::vec2(0.0, 3.0);
                        ui.painter().line_segment(
                            [grip - egui::vec2(11.0, 0.0), grip + egui::vec2(11.0, 0.0)],
                            egui::Stroke::new(2.0, egui::Color32::from_rgb(165, 194, 193)),
                        );
                        if handle.clicked() { page = (!open).then_some(ControlsPage::Home); }
                        if analysis {
                            self.lean_analysis_scan_controls(ui);
                        } else {
                            if !national { self.lean_radar_controls(ui, ctx); }
                            if self.lean_outlook_toggle(ui, ctx) { page = None; }
                        }
                        let timeline = &self.views[self.active].timeline;
                        if !national && (!timeline.following || timeline.cut_playback)
                            && ui.add(egui::Button::new("Go live").min_size(egui::vec2(60.0, 40.0)))
                                .named("Go live").clicked() {
                            self.apply_palette(PaletteAction::GoLive, ctx);
                        }
                    });
                });
            });
        self.mobile_occlusion.push(toolbar.response.rect);
        if let Some(current) = page {
            use egui_phosphor::regular as ph;
            let height = toolbar.response.rect.top() - map.top() - 30.0;
            let drawer = egui::Area::new(id)
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::CENTER_BOTTOM,
                    egui::vec2(0.0, toolbar.response.rect.top() - map.bottom() - 6.0))
                .show(ctx, |ui| {
                    lean_surface().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(width);
                        // The Area's last measured height can be shorter than the next page.
                        ui.set_max_height(height.max(70.0));
                        ui.spacing_mut().interact_size.y = 44.0;
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        let top = ui.cursor().top();
                        ui.horizontal(|ui| {
                            if current != ControlsPage::Home {
                                let (parent, name) = if current == ControlsPage::Settings {
                                    (ControlsPage::Home, "Back to map controls")
                                } else {
                                    (ControlsPage::Settings, "Back to settings")
                                };
                                let back = ui.add(egui::Button::new(ph::CARET_LEFT).min_size(egui::vec2(44.0, 44.0))).named(name);
                                if entering { back.request_focus(); }
                                if back.clicked() { page = Some(parent); }
                            }
                            ui.heading(current.title());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let close = ui.add(egui::Button::new(ph::X).min_size(egui::vec2(44.0, 44.0))).named("Close controls");
                                if entering && current == ControlsPage::Home { close.request_focus(); }
                                if close.clicked() {
                                    page = None;
                                    ctx.data_mut(|data| data.insert_temp(focus_id, true));
                                }
                            });
                        });
                        ui.separator();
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
                    let button = egui::Button::new("Warnings").min_size(egui::vec2(78.0, 36.0));
                    if ui.add(button).named("Open weather alerts").clicked() {
                        if self.map_margin_open() { self.close_map_margin(); }
                        else { self.open_station_alerts(); }
                        ctx.data_mut(|data| data.remove::<ControlsPage>(id));
                    }
                });
            });
        self.mobile_occlusion.push(alerts.response.rect);
        if !analysis {
            let status = egui::Area::new(egui::Id::new("lightweight_status"))
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 28.0))
                .show(ctx, |ui| {
                    lean_surface().show(ui, |ui| {
                        ui.set_max_width((map.width() - 125.0).clamp(88.0, 330.0));
                        if national {
                            let stamp = self.field_state(self.active, crate::render::FieldLayer::Mrms)
                                .and_then(|state| state.metadata.as_ref())
                                .map(|(_, stamp)| crate::timefmt::fmt_clock(stamp.valid_time, self.active_tz(), false));
                            ui.small(stamp.map_or_else(|| "Loading national radar".into(), |time| format!("MRMS · {time}")));
                        } else {
                            self.lean_radar_status(ui);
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

    fn lean_controls_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, current: ControlsPage, page: &mut Option<ControlsPage>) {
        use egui_phosphor::regular as ph;
        match current {
            ControlsPage::Home => {
                let national = self.lean_national_active();
                let analysis = self.analyst_open;
                ui.strong("Radar view");
                ui.horizontal_wrapped(|ui| {
                    let local = !analysis && !national;
                    if ui.add(egui::Button::selectable(local, "Radar")).named_toggle("Local radar", local).clicked() {
                        self.open_lean_radar(ctx);
                        *page = None;
                    }
                    if ui.add(egui::Button::selectable(national, "National Overview")).named_toggle("National Overview", national).clicked() {
                        self.open_lean_national(ctx);
                        *page = None;
                    }
                    if ui.add(egui::Button::selectable(analysis, "Analysis")).named_toggle("Analysis mode", analysis).clicked() {
                        self.open_lean_analysis(ctx);
                        *page = None;
                    }
                });
                if self.lean_map_actions(ui, national) { *page = None; }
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
                    (ControlsPage::RadarDetail, ph::BROADCAST),
                    (ControlsPage::WarningPreferences, ph::BELL),
                ] {
                    if lean_controls_link(ui, destination, icon) { *page = Some(destination); }
                }
            }
            ControlsPage::Playback => self.lean_playback_settings(ui),
            ControlsPage::Display => {
                self.lean_basemap_control(ui);
                self.lean_radar_palette_controls(ui);
                let opacity = ui.add(egui::Slider::new(&mut self.views[self.active].appearance.opacity, 0.0..=1.0)
                    .text("Radar opacity"));
                crate::ui::a11y::record_target(&opacity, "Radar opacity");
                if ui.checkbox(&mut self.settings.reduce_motion, "Reduce motion").changed() {
                    self.request_settings_save();
                }
            }
            ControlsPage::RadarDetail => {
                if self.lean_national_active() {
                    ui.label("National Overview uses the MRMS radar mosaic.");
                } else {
                    if !self.analyst_open { self.lean_radar_source_control(ui); }
                    self.lean_tilt_controls(ui);
                }
            }
            ControlsPage::WarningPreferences => {
                let mute = ui.checkbox(&mut self.settings.mute_alerts, "Mute warning tone");
                crate::ui::a11y::record_target(&mute, "Mute warning tone");
                if mute.changed() { self.request_settings_save(); }
            }
        }
    }

    fn lean_outlook_toggle(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let current = self.filters.outlook_day;
        let on = current != 0;
        if ui.add(egui::Button::selectable(on, "SPC").min_size(egui::vec2(44.0, 40.0))).named_toggle("SPC Outlook", on)
            .on_hover_text("Show or hide the SPC convective outlook").clicked() {
            let last_day = egui::Id::new("lightweight_last_spc_day");
            let day = if on {
                ctx.data_mut(|data| data.insert_temp(last_day, current.clamp(1, 3)));
                0
            } else {
                ctx.data(|data| data.get_temp::<u8>(last_day).unwrap_or(1))
            };
            self.apply_palette(PaletteAction::SetOutlookDay(day), ctx);
        }
        let current = self.filters.outlook_day;
        if current != 0 {
            let picker = ui.button(format!("Day {current} {}", egui_phosphor::regular::CARET_DOWN))
                .named("SPC outlook day").on_hover_text("Choose the SPC outlook day");
            let opened = picker.clicked();
            // A wrapped toolbar can have controls directly above the day button.
            let mut anchor = picker.rect;
            anchor.min.y = ui.min_rect().top();
            let width = (ctx.content_rect().width() - 16.0).clamp(104.0, 184.0);
            let popup = egui::Popup::menu(&picker).anchor(anchor)
                .align(egui::RectAlign::TOP_END).gap(8.0).width(width)
                .frame(lean_surface().inner_margin(egui::Margin::same(10)));
            if let Some(menu) = popup.show(|ui| {
                let row_width = width - 20.0;
                ui.set_width(row_width);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.strong("SPC outlook");
                ui.add_space(3.0);
                for day in 1..=3 {
                    let selected = day == current;
                    let check = if selected { egui_phosphor::regular::CHECK } else { "" };
                    let row = egui::Button::selectable(selected, format!("Day {day}"))
                        .right_text(check).corner_radius(6)
                        .min_size(egui::vec2(row_width, 44.0));
                    if ui.add(row).named_toggle(&format!("SPC outlook Day {day}"), selected).clicked() {
                        self.apply_palette(PaletteAction::SetOutlookDay(day), ctx);
                        ui.close();
                    }
                }
            }) {
                self.mobile_occlusion.push(menu.response.rect);
            }
            return opened;
        }
        false
    }

    fn lean_radar_palette_controls(&mut self, ui: &mut egui::Ui) {
        use crate::colormap::{BUILTIN_PREFIX, alt_names};

        let drawer_layer = ui.layer_id();
        for (moment, label) in [
            (Moment::Reflectivity, "Rain intensity palette"),
            (Moment::Velocity, "Velocity palette"),
        ] {
            let key = moment.short_name();
            let current = self.settings.palettes.get(key).map(String::as_str);
            let overridden = self.views.iter().any(|view| view.appearance.palettes.contains_key(key));
            let selected = if overridden {
                "Scene palette"
            } else {
                current.map_or("Default", |value| {
                    value.strip_prefix(BUILTIN_PREFIX).unwrap_or("Custom palette")
                })
            };
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                egui::ComboBox::from_id_salt(("lean_palette", key))
                    .width(155.0)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.ctx().set_sublayer(drawer_layer, ui.layer_id());
                        ui.spacing_mut().interact_size.y = 38.0;
                        for name in std::iter::once("Default").chain(alt_names(moment)) {
                            let value = (name != "Default").then(|| format!("{BUILTIN_PREFIX}{name}"));
                            let is_selected = !overridden && current == value.as_deref();
                            if ui.selectable_label(is_selected, name)
                                .named_toggle(&format!("{label}: {name}"), is_selected).clicked() {
                                choice = Some(value);
                                ui.close();
                            }
                        }
                    }).response.named(label);
            });
            if let Some(value) = choice {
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
        }
    }

    fn lean_playback_settings(&mut self, ui: &mut egui::Ui) {
        ui.strong("Loop length");
        let old_window = (self.settings.live_loop_minutes, self.settings.live_loop_frames);
        ui.horizontal_wrapped(|ui| {
            for (minutes, label) in [(Some(15), "15 min"), (Some(30), "30 min"), (Some(60), "60 min"), (None, "Frames")] {
                ui.selectable_value(&mut self.settings.live_loop_minutes, minutes, label).named(label);
            }
        });
        if self.settings.live_loop_minutes.is_none() {
            let limit = self.live_loop_limit(self.active).max(1);
            let slider = ui.add(egui::Slider::new(&mut self.settings.live_loop_frames, 1..=limit)
                .clamping(egui::SliderClamping::Edits).text("Frame count"));
            crate::ui::a11y::record_target(&slider, "Frame count");
            ui.small(format!("Device limit: {limit} frames"));
        }
        let window_changed = old_window != (self.settings.live_loop_minutes, self.settings.live_loop_frames);
        if window_changed {
            for view in &mut self.views {
                if view.preview_base_product.is_some() {
                    view.last_poll = None;
                }
                view.level2_candidates.clear();
                view.level2_upgrade = None;
            }
        }
        let speed = ui.add(egui::Slider::new(&mut self.settings.source_animation_speeds.radar, 0.5..=20.0)
            .step_by(0.5).suffix(" fps").text("Playback speed"));
        crate::ui::a11y::record_target(&speed, "Playback speed");
        let mut hold = self.settings.playback_end_hold().as_secs_f32();
        let hold_slider = ui.add(egui::Slider::new(&mut hold, 0.0..=5.0)
            .step_by(0.5).suffix(" s").text("Hold newest scan"));
        crate::ui::a11y::record_target(&hold_slider, "Hold newest scan");
        let hold_changed = hold_slider.changed();
        if hold_changed { self.settings.playback_hold_ms = (hold * 1000.0).round() as u32; }
        if window_changed || speed.changed() || hold_changed { self.request_settings_save(); }
    }

    pub(super) fn lean_playback_button(&mut self, ui: &mut egui::Ui) {
        let playing = self.views[self.active].timeline.playing;
        let (icon, label, foreground, fill) = if playing {
            (egui_phosphor::regular::PLAY, "Pause radar loop",
                egui::Color32::from_rgb(135, 237, 165), egui::Color32::from_rgb(26, 57, 42))
        } else {
            (egui_phosphor::regular::PAUSE, "Play radar loop",
                egui::Color32::from_rgb(255, 219, 111), egui::Color32::from_rgb(68, 51, 24))
        };
        let control = egui::Button::new(egui::RichText::new(icon).color(foreground))
            .fill(fill).min_size(egui::vec2(44.0, 40.0));
        if ui.add(control).named(label).on_hover_text(label).clicked() {
            self.autoplay_pending = false;
            self.views[self.active].timeline.toggle_play();
        }
    }

    fn lean_radar_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.lean_playback_button(ui);
        let (name, hint, next) = if self.views[self.active].moment == Moment::Velocity {
            ("Velocity", "Show rain intensity", Moment::Reflectivity)
        } else {
            ("Rain", "Show velocity", Moment::Velocity)
        };
        if ui.add(egui::Button::new(name).min_size(egui::vec2(66.0, 40.0)))
            .named(hint).on_hover_text(hint).clicked() {
            self.apply_palette(PaletteAction::SetMoment(next, false), ctx);
        }
        let layer = crate::render::FieldLayer::Mrms;
        let mrms = self.views[self.active].fields_on.contains(&layer);
        if ui.add(egui::Button::selectable(mrms, "MRMS").min_size(egui::vec2(49.0, 40.0)))
            .named_toggle("MRMS mosaic", mrms)
            .on_hover_text("Show or hide national composite reflectivity on this map").clicked() {
            self.apply_palette(PaletteAction::ToggleField(layer), ctx);
        }
    }

    fn lean_radar_status(&self, ui: &mut egui::Ui) {
        let view = &self.views[self.active];
        let waiting = self.lightweight_waiting_for_fresh_radar(self.active);
        let scan = view.presented_time();
        let status = if !view.timeline.following {
            scan.map_or_else(|| "Loading archive radar".into(), |time| {
                let tz = self.active_tz();
                let day = tz.map_or(time.date_naive(), |zone| time.with_timezone(&zone).date_naive());
                let day = day.format("%b %-d, %Y");
                let clock = crate::timefmt::fmt_clock(time, tz, false);
                let station = view.displayed_station().or(view.site.as_deref()).unwrap_or("Radar");
                format!("{station} · Archive · {day} · {clock}")
            })
        } else if waiting && (scan.is_some() || self.boot_at.elapsed() >= Duration::from_secs(5)) {
            "Waiting for fresh radar".into()
        } else if let Some(time) = scan {
            let age = (Utc::now() - time).num_minutes().max(0);
            let time = crate::timefmt::fmt_clock(time, self.active_tz(), false);
            let selected = view.site.as_deref().unwrap_or("Radar");
            let displayed = view.displayed_station().unwrap_or(selected);
            if displayed != selected {
                format!("Loading {selected} · Showing {displayed} · {age} min ago")
            } else {
                let source = view.painted_nexrad_level().map(|level| level.label())
                    .unwrap_or_else(|| view.radar_source_label());
                format!("{displayed} · {time} · {age} min ago · {source}")
            }
        } else {
            "Loading latest radar".into()
        };
        ui.small(status);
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
