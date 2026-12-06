//! Station-first navigation. Menus edit the same panes, preferences and layers as the map.
use super::*;
use crate::render::FieldLayer;
use crate::tiles::BasemapStyle;

// Keep navigation labels and links together; shared destinations use the same controls from every entry.
macro_rules! pages {
    ($( $page:ident => $title:literal [$($child:ident),*] ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(super) enum Page { $( $page ),+ }
        impl Page {
            pub(super) fn title(self) -> &'static str {
                match self { $( Self::$page => $title ),+ }
            }
            fn children(self) -> &'static [Self] {
                match self { $( Self::$page => &[$( Self::$child ),*] ),+ }
            }
            #[cfg(test)]
            const ALL: &'static [Self] = &[$(Self::$page),+];
        }
    };
}

pages! {
    Home => "Station inspector" [Radar, Compare, Around, Other],
    Radar => "Station radar" [Playback, Products, Tilts, Compare, Feed],
    Compare => "Compare products" [Tilts, Playback],
    Around => "Around this station" [Alerts, Layers, Places, Chasers, Sensors, Chase],
    Other => "Other views & tools" [Worldwide, National, Analysis, Notifications, Display, Settings, Help],
    Playback => "History & playback" [Memory, Units],
    Products => "Radar products" [Compare, Playback],
    Tilts => "Elevation tilts" [Units, Analysis],
    Feed => "Radar data source" [],
    Memory => "Replay storage" [],
    Units => "Units & time" [],
    Alerts => "Weather alerts" [],
    Layers => "Weather & map overlays" [Warnings, Outlooks, Storm, Surface, LayerManager],
    Warnings => "Warning polygons" [Alerts],
    Outlooks => "Outlooks" [Severe, Rain, Fire, Winter, Climate],
    Severe => "Severe weather outlooks" [],
    Rain => "Hydrological outlooks" [],
    Fire => "Fire weather outlooks" [],
    Winter => "Winter weather outlooks" [],
    Climate => "Climate outlooks" [],
    Storm => "Storm analysis" [Discussions, Tracks, Tropical, Mrms, Severe],
    Surface => "Surface & observations" [Fronts, Metar, Reports, Lightning, Outages],
    Discussions => "Mesoscale discussions" [LayerManager],
    Tracks => "Storm tracks" [LayerManager],
    Tropical => "Tropical cyclones" [LayerManager],
    Mrms => "MRMS reflectivity" [LayerManager],
    Fronts => "Surface fronts" [LayerManager],
    Metar => "METAR observations" [LayerManager],
    Reports => "Local storm reports" [LayerManager],
    Lightning => "Lightning detection (GLM)" [LayerManager],
    Outages => "Power outages" [LayerManager],
    LayerManager => "Layer manager" [],
    Places => "Custom locations" [],
    Chasers => "Storm chasers" [ChaserList, Cameras, Spotters, ChaseReplay],
    ChaserList => "Chaser list" [],
    Cameras => "Public camera streams" [],
    Spotters => "Spotter Network settings" [],
    ChaseReplay => "Chase replay" [],
    Sensors => "Sensors" [Observations, Units],
    Observations => "Observation details" [],
    Chase => "Chase" [Places, Chasers, Sensors, Alerts, Products, ChaseReplay],
    Worldwide => "Worldwide radar" [Europe, Asia, Canada, Global],
    Europe => "Europe" [], Asia => "Asia" [], Canada => "Canada" [], Global => "Global" [],
    National => "National overview" [Mrms, Severe, Layers, Alerts, Radar],
    Analysis => "Analysis" [Tilts, Compare, ProductInspector, Units],
    ProductInspector => "Product inspector" [Compare],
    Notifications => "Notifications" [Delivery, Quiet, TestAlert],
    Delivery => "Delivery & speech" [], Quiet => "Quiet hours & grouping" [], TestAlert => "Test a notification" [],
    Display => "Display settings" [Appearance, TimeAnimation],
    Appearance => "Map appearance" [Warnings],
    TimeAnimation => "Time & animation" [Units, Playback],
    Settings => "Radar settings" [Feed, Memory, Playback, Units, Products, Display, Notifications, Help],
    Help => "Help & support" [Tour, Keys, Terms],
    Tour => "Take the map tour" [], Keys => "Keyboard shortcuts" [], Terms => "What the map is saying" [],
}

impl Page {
    fn layer(self) -> Option<OverlayToggle> {
        use OverlayToggle as O;
        Some(match self {
            Self::Discussions => O::Mds,
            Self::Tracks => O::Tracks,
            Self::Tropical => O::Tropical,
            Self::Fronts => O::Fronts,
            Self::Metar => O::Metar,
            Self::Reports => O::StormReports,
            Self::Lightning => O::GlmLightning,
            Self::Outages => O::Outages,
            _ => return None,
        })
    }

    fn outlook(self) -> Option<&'static str> {
        Some(match self {
            Self::Severe => "severe",
            Self::Rain => "rainfall",
            Self::Fire => "fire",
            Self::Winter => "winter",
            Self::Climate => "climate",
            _ => return None,
        })
    }

    fn sources(self) -> &'static [BasemapStyle] {
        use BasemapStyle as B;
        match self {
            Self::Europe => &[B::OperaRadar, B::DwdRadarWN, B::DwdRadarRV],
            Self::Asia => &[B::JmaRadar, B::TaiwanRadar, B::KoreaRadar],
            Self::Canada => &[B::EcccRadarRain, B::EcccRadarSnow],
            Self::Global => &[B::RainViewerGlobal, B::ImergRate],
            _ => &[],
        }
    }

    fn enter(self, app: &mut HookEchoApp, ctx: &egui::Context) -> Nav {
        // Detailed editors keep their asynchronous loads, persistence, and existing validation.
        let window = match self {
            Self::LayerManager => Some(AppWindow::LayerManager),
            Self::ChaserList => Some(AppWindow::StormChasers),
            Self::Cameras => Some(AppWindow::PublicStreams),
            Self::ChaseReplay => Some(AppWindow::ChaseReplay),
            Self::Tour => Some(AppWindow::Tour),
            _ => None,
        };
        if let Some(w) = window {
            app.apply_workspace_menu_action(PaletteAction::OpenWindow(w), ctx);
            return Nav::Close;
        }
        if let Some(focus) = self.outlook() {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("outlook_menu_focus"), focus));
            app.apply_palette(PaletteAction::OpenOutlooks, ctx);
            return Nav::Close;
        }
        match self {
            Self::Alerts => return Nav::Alerts,
            Self::Compare if !app.analyst_open || app.views.len() < 2 => {
                app.compare_radar_products(2, ctx)
            }
            Self::Keys => {
                app.show_cheatsheet = true;
                return Nav::Close;
            }
            Self::Observations => {
                app.show_sensors = true;
                return Nav::Close;
            }
            Self::Spotters => {
                app.apply_palette(PaletteAction::OpenSpotterSettings, ctx);
                return Nav::Close;
            }
            Self::Worldwide => app.discover_worldwide_providers(ctx),
            _ => {}
        }
        Nav::Page(self)
    }

    pub(super) fn show(self, app: &mut HookEchoApp, ui: &mut egui::Ui) -> Option<Nav> {
        let ctx = ui.ctx().clone();
        let idx = app.active;
        if matches!(self, Self::Warnings | Self::Notifications)
            && crate::ui::style::toggle(
                ui,
                &mut app.settings.show_warning_summary,
                "Floating warning summary",
            )
            .changed()
        {
            app.request_settings_save();
        }
        match self {
            Self::Radar => {
                if (app.worldwide_view() || app.analyst_open || app.active_workspace.is_some())
                    && menu_row(ui, "Return to single-site radar", false).clicked()
                {
                    app.return_to_radar(&ctx);
                }
            }
            Self::Compare => comparison(app, ui),
            Self::Playback => playback(app, ui),
            Self::Products | Self::ProductInspector => {
                app.radar_product_controls(ui, true);
                if self == Self::ProductInspector
                    && menu_row(ui, "Inspect radar on map", app.analyst_inspector_open).clicked()
                {
                    if !app.analyst_open {
                        app.compare_radar_products(2, &ctx);
                    }
                    app.analyst_inspector_open = true;
                    return Some(Nav::Close);
                }
            }
            Self::Tilts => {
                let view = &mut app.views[idx];
                if let Some(volume) = &view.volume {
                    let mut tilt = view.tilt;
                    for i in volume.available_tilts(view.moment) {
                        if let Some(angle) = volume.elevations.get(i) {
                            if menu_row(ui, &format!("{angle:.1}°"), i == tilt).clicked() {
                                tilt = i;
                            }
                        }
                    }
                    if view.tilt != tilt {
                        view.tilt = tilt;
                        view.follow_low_cut = false;
                        view.error = None;
                    }
                } else {
                    ui.weak("Elevation angles appear when the station scan loads.");
                }
                if menu_row(ui, "Compare four tilts", false).clicked() {
                    app.apply_palette(PaletteAction::AllTilts, &ctx);
                }
            }
            Self::Feed => feed(app, ui),
            Self::Memory => {
                let limit = app.live_loop_limit(idx);
                #[cfg(target_arch = "wasm32")]
                super::super::scrubber::browser_radar_memory_controls(
                    ui,
                    &mut app.settings.web_radar_memory_mib,
                    limit,
                );
                ui.label(format!("Up to {limit} live frames at this station."));
                ui.add(
                    egui::Slider::new(&mut app.settings.live_loop_frames, 1..=limit.max(1))
                        .clamping(egui::SliderClamping::Edits)
                        .text("Loop frames"),
                );
            }
            Self::Units => crate::ui::settings_window::units_tab(ui, &mut app.settings),
            Self::Warnings => {
                overlay(ui, app, OverlayToggle::Alerts, "Official alert areas");
                overlay(ui, app, OverlayToggle::Watches, "SPC watch boxes");
                section(ui, "Alert areas");
                let mut changed = false;
                for (flag, label) in app.filters.alert_areas.iter_mut().zip([
                    "Warning areas",
                    "Watch areas",
                    "Advisory areas",
                ]) {
                    changed |= crate::ui::style::toggle(ui, flag, label).changed();
                }
                section(ui, "Hazards");
                for category in wxdata::alerts::Category::ALL {
                    changed |= ui
                        .checkbox(
                            &mut app.filters.alert_cats[category.index()],
                            category.label(),
                        )
                        .changed();
                }
                if changed {
                    app.rebuild_overlays();
                }
            }
            Self::Mrms => {
                let enabled = app.views[idx].fields_on.contains(&FieldLayer::Mrms);
                if menu_row(ui, "Show MRMS reflectivity", enabled).clicked() {
                    app.apply_palette(PaletteAction::ToggleField(FieldLayer::Mrms), &ctx);
                }
            }
            Self::Places => {
                if menu_row(ui, "Add a location", false).clicked() {
                    app.marker_window.open_add();
                    app.apply_workspace_menu_action(
                        PaletteAction::OpenWindow(AppWindow::Markers),
                        &ctx,
                    );
                    return Some(Nav::Close);
                }
                section(ui, "Saved locations");
                if app.settings.markers.is_empty() {
                    ui.weak("Your saved locations will appear here.");
                }
                for mark in &app.settings.markers {
                    if menu_row(ui, &mark.name, false).clicked() {
                        app.marker_window.open_marker(&mark.id);
                        app.apply_workspace_menu_action(
                            PaletteAction::OpenWindow(AppWindow::Markers),
                            &ctx,
                        );
                        return Some(Nav::Close);
                    }
                }
            }
            Self::Chasers => {
                for (key, label) in [
                    (OverlayToggle::Spotters, "Spotter Network positions"),
                    (OverlayToggle::Webcams, "Weather & highway cameras"),
                    (OverlayToggle::Stations, "Live station cards"),
                ] {
                    overlay(ui, app, key, label);
                }
            }
            Self::Sensors => {
                if let Some(Ok(obs)) = &app.sensor_data {
                    ui.label(format!("{} · {}", obs.station_id, obs.name));
                }
                if menu_row(ui, "Surface stations on map", app.show_metar).clicked() {
                    app.apply_palette(PaletteAction::ToggleOverlay(OverlayToggle::Metar), &ctx);
                }
            }
            Self::Chase | Self::National | Self::Analysis => {
                if let Some(i) = app
                    .settings
                    .workspaces
                    .iter()
                    .position(|ws| ws.name == self.title())
                {
                    let active = app.active_workspace.as_deref() == Some(self.title());
                    if menu_row(ui, &format!("Open {} view", self.title()), active).clicked() {
                        app.activate_workspace_view(i, &ctx);
                    }
                }
            }
            Self::Worldwide => {
                if menu_row(
                    ui,
                    "Follow map location automatically",
                    app.worldwide_view()
                        && ctx.data(|d| {
                            d.get_temp(egui::Id::new(("worldwide_auto_source", idx)))
                                .unwrap_or(false)
                        }),
                )
                .clicked()
                {
                    app.open_worldwide_radar(&ctx);
                }
            }
            Self::Europe | Self::Asia | Self::Canada | Self::Global => {
                for &style in self.sources() {
                    let response = ui
                        .add_enabled_ui(style.available(false, false, false), |ui| {
                            menu_row(ui, style.label(), app.views[idx].basemap == style)
                        })
                        .inner;
                    if response
                        .on_disabled_hover_text("This provider requires server access.")
                        .clicked()
                    {
                        if !app.worldwide_view() {
                            app.open_worldwide_radar(&ctx);
                        }
                        clear_worldwide_auto_source(&ctx, app.active);
                        app.select_worldwide_source(style);
                        if let Some((lon, lat, zoom)) = provider_camera(style) {
                            app.views[app.active].camera =
                                crate::render::mercator::Camera::at_lonlat(lon, lat, zoom);
                            app.views[app.active].camera_placed = true;
                        }
                    }
                }
            }
            Self::Notifications => {
                if menu_row(ui, "Mute alert audio", app.settings.mute_alerts).clicked() {
                    app.apply_palette(PaletteAction::ToggleMute, &ctx);
                }
            }
            Self::Delivery => {
                let s = &mut app.settings;
                if ui
                    .add_enabled(
                        !cfg!(target_os = "android"),
                        egui::Checkbox::new(&mut s.desktop_notify, "Desktop notifications"),
                    )
                    .changed()
                    && s.desktop_notify
                {
                    crate::notify::ask_permission();
                }
                if ui
                    .checkbox(&mut s.speak_warnings, "Read new warnings aloud")
                    .changed()
                    && s.speak_warnings
                {
                    crate::speech::enable();
                }
                ui.checkbox(&mut s.alert_sound, "Play alert sounds");
                ui.add(
                    egui::Slider::new(&mut s.alert_volume, 0.0..=1.0)
                        .step_by(0.05)
                        .text("Volume"),
                );
                if ui.button("Stop speech").clicked() {
                    crate::speech::stop();
                }
                if ui.button("Notification settings").clicked() {
                    app.settings_window.open_notifications();
                    return Some(Nav::Close);
                }
            }
            Self::Quiet => {
                let s = &mut app.settings;
                ui.checkbox(&mut s.quiet_hours, "Quiet hours");
                if s.quiet_hours {
                    ui.add(egui::Slider::new(&mut s.quiet_start_hour, 0..=23).text("From hour"));
                    ui.add(egui::Slider::new(&mut s.quiet_end_hour, 0..=23).text("Until hour"));
                    ui.weak("Times use the local clock.");
                }
                ui.add(
                    egui::Slider::new(&mut s.alert_rollup_threshold, 0..=50).text("Group after"),
                );
                ui.add(
                    egui::Slider::new(&mut s.alert_rollup_window_min, 1..=120)
                        .text("Within minutes"),
                );
                ui.weak("Escalated warnings can interrupt quiet hours.");
            }
            Self::TestAlert => {
                if app.settings.mute_alerts {
                    ui.label("Alert audio is muted.");
                }
                if ui
                    .add_enabled(
                        !app.settings.mute_alerts,
                        egui::Button::new("Play example warning"),
                    )
                    .clicked()
                {
                    crate::ui::settings_window::speak_test(&app.settings);
                }
                if ui.button("Stop sample").clicked() {
                    crate::speech::stop();
                }
            }
            Self::Appearance => {
                overlay(ui, app, OverlayToggle::RadarSites, "Radar station markers");
                if menu_row(ui, "Map appearance & basemap", false).clicked() {
                    app.apply_palette(PaletteAction::OpenMapSettings, &ctx);
                    return Some(Nav::Close);
                }
                if menu_row(ui, "App appearance", false).clicked() {
                    app.settings_window.open_appearance();
                    return Some(Nav::Close);
                }
            }
            Self::Settings => {
                if menu_row(ui, "All settings", false).clicked() {
                    app.apply_workspace_menu_action(
                        PaletteAction::OpenWindow(AppWindow::Settings),
                        &ctx,
                    );
                    return Some(Nav::Close);
                }
            }
            Self::Terms => {
                for (term, description) in crate::ui::glossary::ENTRIES
                    .iter()
                    .map(|e| (e.term, e.body))
                {
                    ui.collapsing(term, |ui| {
                        ui.label(description);
                    });
                }
            }
            page => {
                if let Some(key) = page.layer() {
                    overlay(ui, app, key, "Show on map");
                }
            }
        }
        for &child in self.children() {
            if menu_row(ui, child.title(), false).clicked() {
                return Some(child.enter(app, &ctx));
            }
        }
        if self == Self::Radar {
            if menu_row(ui, "Recenter on station", false).clicked() {
                if let Some(site) = app.views[idx]
                    .site
                    .as_deref()
                    .and_then(wxdata::sites::site_by_id)
                {
                    app.views[idx].camera.center = crate::render::mercator::lonlat_to_world(
                        site.longitude as f64,
                        site.latitude as f64,
                    );
                    app.views[idx].camera_placed = true;
                }
            }
            if menu_row(ui, "Choose station", false).clicked() {
                app.apply_palette(PaletteAction::OpenWindow(AppWindow::Site), &ctx);
                return Some(Nav::Close);
            }
        }
        if self == Self::Other && menu_row(ui, "Zoom to area", app.tool == MapTool::BoxZoom).clicked() {
            app.apply_palette(PaletteAction::Tool(MapTool::BoxZoom), &ctx);
            return Some(Nav::Close);
        }
        #[cfg(target_os = "android")]
        if self == Self::Other && menu_row(ui, "Quick tools", false).clicked() {
            let alert_count = app.alert_badge().0 as i32;
            let view = &app.views[idx];
            if !crate::platform::quiet_shelf::show(
                "Tools",
                view.site.as_deref().unwrap_or("Radar"),
                view.moment.short_name(),
                alert_count,
            ) {
                app.panel_section = PanelSection::Tools;
                app.show_alert_panel = false;
                app.panel_open = true;
            }
            return Some(Nav::Close);
        }
        None
    }
}

fn provider_camera(style: BasemapStyle) -> Option<(f64, f64, f64)> {
    use BasemapStyle::*;
    Some(match style {
        OperaRadar => (12., 50., 4.),
        DwdRadarWN | DwdRadarRV => (10.4, 51., 6.),
        JmaRadar => (138., 36., 5.),
        TaiwanRadar => (121., 23.7, 7.),
        KoreaRadar => (127.8, 36., 6.),
        EcccRadarRain | EcccRadarSnow => (-96., 55., 4.),
        _ => return Option::None,
    })
}

fn overlay(ui: &mut egui::Ui, app: &mut HookEchoApp, key: OverlayToggle, label: &str) {
    let selected = *app.overlay_flag(key);
    if menu_row(ui, label, selected).clicked() {
        app.apply_palette(PaletteAction::ToggleOverlay(key), ui.ctx());
    }
}

fn feed(app: &mut HookEchoApp, ui: &mut egui::Ui) {
    use crate::settings::RadarFeed;
    for (value, label) in [
        (RadarFeed::Automatic, "Automatic"),
        (RadarFeed::ArchiveOnly, "NOAA S3"),
        (RadarFeed::Iem, "Iowa State"),
    ] {
        ui.radio_value(&mut app.settings.radar_feed, value, label);
    }
    ui.add(
        egui::Slider::new(&mut app.settings.poll_interval_secs, 10..=600)
            .suffix(" s")
            .text("Poll interval"),
    );
    ui.weak("Iowa State supplies recent US Level II volumes. Historical dates use NOAA S3.");
}

fn comparison(app: &mut HookEchoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Panes");
        for count in [1, 2, 4] {
            if ui
                .selectable_label(app.views.len() == count, count.to_string())
                .clicked()
            {
                if count == 1 {
                    app.return_to_radar(&ctx)
                } else {
                    app.compare_radar_products(count, &ctx)
                }
            }
        }
    });
    if app.views.len() == 2 && !crate::app::chrome::compact(&ctx) {
        let orientation = egui::Id::new(COMPARE_ORIENTATION);
        let old = ctx.data(|d| d.get_temp::<bool>(orientation));
        let mut selected = old;
        egui::ComboBox::from_label("Layout")
            .selected_text(match old {
                None => "Automatic",
                Some(false) => "Side by side",
                Some(true) => "Stacked",
            })
            .show_ui(ui, |ui| {
                for (choice, label) in [
                    (None, "Automatic"),
                    (Some(false), "Side by side"),
                    (Some(true), "Stacked"),
                ] {
                    ui.selectable_value(&mut selected, choice, label);
                }
            });
        if old != selected {
            ctx.data_mut(|d| match selected {
                Some(value) => {
                    d.insert_temp(orientation, value);
                }
                None => d.remove::<bool>(orientation),
            });
        }
    }
    let mut active = app.active;
    ui.horizontal_wrapped(|ui| {
        ui.label("Edit pane");
        for index in 0..app.views.len() {
            ui.selectable_value(&mut active, index, (index + 1).to_string());
        }
    });
    app.active = active;
    app.radar_product_controls(ui, true);
    ui.checkbox(&mut app.link_cameras, "Link map positions");
    ui.checkbox(&mut app.link_times, "Link timelines");
    if app.link_times {
        let mut limited = app.settings.linked_time_limit_seconds.is_some();
        if ui
            .checkbox(&mut limited, "Limit scan time difference")
            .changed()
        {
            app.settings.linked_time_limit_seconds = limited.then_some(120);
            app.request_settings_save();
        }
        if let Some(t) = &mut app.settings.linked_time_limit_seconds {
            if ui
                .add(egui::Slider::new(t, 0..=1800).text("Maximum seconds"))
                .changed()
            {
                app.request_settings_save();
            }
        }
    }
    ui.checkbox(&mut app.analyst_inspector_open, "Show product inspector");
}

fn playback(app: &mut HookEchoApp, ui: &mut egui::Ui) {
    let idx = app.active;
    let tz = app.active_tz();
    let timeline = &mut app.views[idx].timeline;
    ui.label("Archive date (UTC)");
    if let Some(day) = archive_day_input(ui, timeline.date) {
        let today = Utc::now().date_naive();
        timeline.date = day.clamp(wxdata::level2::ARCHIVE_START, today);
        timeline.following = timeline.date == today;
    }
    if let Some(time) = timeline.selected_time() {
        ui.label(crate::timefmt::fmt_date_clock(time, tz));
    }
    let frames = timeline.slot_count();
    if frames > 0 {
        let mut frame = timeline.playhead.min(frames - 1) + 1;
        if ui
            .add(egui::Slider::new(&mut frame, 1..=frames).text("Scan"))
            .changed()
        {
            timeline.scrub_to(frame - 1, 0.);
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Previous").clicked() {
            timeline.step_cut(-1);
        }
        if ui
            .button(if timeline.playing { "Pause" } else { "Play" })
            .clicked()
        {
            timeline.toggle_play();
        }
        if ui.button("Next").clicked() {
            timeline.step_cut(1);
        }
    });
    if ui
        .add(
            egui::Slider::new(&mut timeline.speed, 0.5..=20.)
                .clamping(egui::SliderClamping::Edits)
                .step_by(0.5)
                .suffix(" FPS"),
        )
        .changed()
    {
        timeline.clear_station_pacing();
    }
    let mut seconds = app.settings.playback_hold_ms as f32 / 1000.;
    if ui
        .add(
            egui::Slider::new(&mut seconds, 0.0..=5.)
                .step_by(0.5)
                .text("Hold newest")
                .suffix(" s"),
        )
        .changed()
    {
        app.settings.playback_hold_ms = (seconds * 1000.).round() as u32;
        app.request_settings_save();
    }
    if ui.button("Return to live").clicked() {
        app.apply_palette(PaletteAction::GoLive, ui.ctx());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_pane_layout_switches_orientation_without_changing_the_available_map() {
        let rect = egui::Rect::from_min_size(egui::pos2(50., 60.), egui::vec2(1100., 680.));
        let horizontal = pane_rects(rect, 2, Some(false));
        let vertical = pane_rects(rect, 2, Some(true));
        assert_eq!(pane_rects(rect, 2, None), horizontal);
        assert!(horizontal[0].right() < horizontal[1].left());
        assert!(vertical[0].bottom() < vertical[1].top());
        for layout in [horizontal, vertical] {
            assert_eq!(layout[0].min, rect.min);
            assert_eq!(layout[1].max, rect.max);
        }
    }

    #[test]
    fn legacy_areas_show_all_and_individual_filters_preserve_other_bulletins() {
        use wxdata::overlay::FeatureKind::*;
        let mut filters: OverlayFilters = serde_json::from_str("{}").unwrap();
        assert!([Warning, Watch, WatchBox, Advisory, Statement]
            .into_iter()
            .all(|k| filters.shows_alert_area(k)));
        filters.alert_areas = [false, true, false];
        assert!(!filters.shows_alert_area(Warning) && !filters.shows_alert_area(Advisory));
        assert!(
            filters.shows_alert_area(Watch)
                && filters.shows_alert_area(WatchBox)
                && filters.shows_alert_area(Statement)
        );
        filters.alert_areas[1] = false;
        assert!(!filters.shows_alert_area(WatchBox) && !filters.shows_alert_area(Watch));
    }

    #[test]
    fn station_tree_reaches_every_destination() {
        let mut seen = std::collections::HashSet::new();
        let mut queue = vec![Page::Home];
        while let Some(page) = queue.pop() {
            if seen.insert(page) {
                queue.extend_from_slice(page.children());
            }
        }
        assert_eq!(seen.len(), Page::ALL.len());
        assert_eq!(
            Page::Home.children(),
            &[Page::Radar, Page::Compare, Page::Around, Page::Other]
        );
    }
}
