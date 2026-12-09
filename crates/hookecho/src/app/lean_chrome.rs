use super::*;
use crate::ui::a11y::Named as _;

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
        let national = self.lean_national_active();
        let analysis = self.analyst_open;
        let mut open_display = false;
        egui::Panel::top("lightweight_navigation")
            .resizable(false)
            .frame(lean_bar())
            .show(root, |ui| {
                ui.spacing_mut().interact_size.y = 40.0;
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(!analysis && !national, "Radar").named("Local radar").clicked() {
                        self.open_lean_radar(ctx);
                    }
                    if ui.selectable_label(national, "National Overview").named("National Overview").clicked() {
                        self.open_lean_national(ctx);
                    }
                    if ui.selectable_label(analysis, "Analysis").named("Analysis mode").clicked() {
                        self.open_lean_analysis(ctx);
                    }
                    open_display = ui.button(egui_phosphor::regular::GEAR)
                        .named("Display Settings").on_hover_text("Display Settings").clicked();
                });
            });

        let national = self.lean_national_active();
        egui::Panel::bottom("lightweight_controls")
            .resizable(false)
            .frame(lean_bar())
            .show(root, |ui| {
                ui.spacing_mut().interact_size.y = 40.0;
                if national {
                    ui.strong("National radar");
                    ui.label("Tap a radar site or warning to open local radar.");
                    let stamp = self.field_state(self.active, crate::render::FieldLayer::Mrms)
                        .and_then(|state| state.metadata.as_ref())
                        .map(|(_, stamp)| crate::timefmt::fmt_clock(stamp.valid_time, self.active_tz(), false));
                    ui.small(stamp.map_or_else(|| "Loading national radar".into(), |time| format!("MRMS · {time}")));
                } else if self.analyst_open {
                    self.lean_analysis_controls(ui, ctx);
                } else {
                    self.lean_radar_controls(ui, ctx);
                    self.lean_warning_status(ui);
                }
            });
        self.chrome_rect = root.available_rect_before_wrap();
        self.lean_warning_details(ctx);

        let display = egui::Id::new("lightweight_display_settings");
        if open_display {
            ctx.data_mut(|data| data.insert_temp(display, true));
        }
        if ctx.data(|data| data.get_temp::<bool>(display).unwrap_or(false)) {
            let mut close = false;
            let modal = egui::Modal::new(display).show(ctx, |ui| {
                ui.set_max_width(320.0);
                ui.heading("Display Settings");
                ui.add(egui::Slider::new(&mut self.views[self.active].appearance.opacity, 0.0..=1.0)
                    .text("Radar opacity"));
                ui.checkbox(&mut self.settings.reduce_motion, "Reduce motion");
                ui.checkbox(&mut self.settings.mute_alerts, "Mute warning tone");
                close = ui.button("Done").clicked();
            });
            if close || modal.should_close() {
                ctx.data_mut(|data| data.remove::<bool>(display));
            }
        }
    }

    fn lean_radar_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let moment = self.views[self.active].moment;
        let playing = self.views[self.active].timeline.playing;
        ui.horizontal_wrapped(|ui| {
            for (product, label) in [(Moment::Reflectivity, "Rain intensity"), (Moment::Velocity, "Velocity")] {
                if ui.selectable_label(moment == product, label).named(label).clicked() {
                    self.apply_palette(PaletteAction::SetMoment(product, false), ctx);
                }
            }
            let (icon, label) = if playing {
                (egui_phosphor::regular::PAUSE, "Pause radar loop")
            } else {
                (egui_phosphor::regular::PLAY, "Play radar loop")
            };
            if ui.button(icon).named(label).on_hover_text(label).clicked() {
                self.autoplay_pending = false;
                self.views[self.active].timeline.toggle_play();
            }
            self.lean_warning_controls(ui);
        });
        let view = &self.views[self.active];
        let waiting = self.lightweight_waiting_for_fresh_radar(self.active);
        let scan = view.presented_time();
        let status = if waiting && (scan.is_some() || self.boot_at.elapsed() >= Duration::from_secs(5)) {
            "Waiting for fresh radar".into()
        } else if let Some(time) = scan {
            let age = (Utc::now() - time).num_minutes().max(0);
            let time = crate::timefmt::fmt_clock(time, self.active_tz(), false);
            let selected = view.site.as_deref().unwrap_or("Radar");
            let displayed = view.displayed_station().unwrap_or(selected);
            if displayed != selected {
                format!("Loading {selected} · Showing {displayed} · {age} min ago")
            } else {
                format!("{displayed} · {time} · {age} min ago · {}", view.radar_source_label())
            }
        } else {
            "Loading latest radar".into()
        };
        ui.small(status);
    }
}

fn lean_bar() -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(16, 24, 34))
        .inner_margin(egui::Margin::symmetric(10, 6))
}
