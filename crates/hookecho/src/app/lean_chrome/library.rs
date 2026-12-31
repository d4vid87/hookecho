//! Desktop tool sets. Resolve persisted IDs against local commands only. The index is
//! built on first use, never as part of loading the default radar or drawing Midnight.
use super::*;
use crate::app::{
    field::compass::Tab as FieldTab, map_tools::palette::CHOICES, weather_layers::Layer,
};
use crate::settings::{tool_library::*, ToolbarKey as Tool};
use egui::{vec2, Color32, Context, Id, RichText, Ui};
use egui_phosphor::regular as ph;
use std::sync::Arc;

mod editor;
const LIBRARY: &str = "desktop tool library";
pub(in crate::app) fn request(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new(LIBRARY), true));
    ctx.request_repaint();
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) enum Action {
    Shortcut(Tool),
    Page(ControlsPage),
    Layer(Layer),
    Palette(PaletteAction),
    Color(colors::Tab),
    Map(usize),
    Field(FieldTab),
    View(usize),
    Projection(bool),
    Bookmark(events::Event),
    Restart,
    Zoom(f64),
    Reading,
    Browse(u8),
    Base(crate::tiles::BasemapStyle),
    Marker(crate::settings::SiteMarker),
    Alert(crate::settings::AlertStyle),
    Paint(Moment, &'static str),
    Loop(Option<u16>),
    Product,
    Replay,
    Sites,
    Warnings,
    Locate,
    Monitor,
    Tour,
    Step(i32),
    Forecast,
    Storms,
    Hazards,
    Sounding,
    Models,
    Briefing,
    Environment,
    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
    Broadcast,
}
pub(super) struct Entry {
    pub id: String,
    pub name: String,
    pub group: &'static str,
    pub icon: &'static str,
    pub action: Action,
    pub(super) search: String,
    hint: &'static str,
}
pub(super) fn shortcut_id(k: Tool) -> String {
    format!("tool.{k:?}")
}
pub(super) fn lookup<'a>(index: &'a [Entry], key: &str) -> Option<&'a Entry> {
    index.iter().find(|e| e.id == key)
}
impl HookEchoApp {
    pub(super) fn tool_index(&mut self, ctx: &Context) -> Arc<Vec<Entry>> {
        let id = Id::new(LIBRARY).with((
            "index",
            self.settings.theme as u8,
            self.settings.temp_unit as u8,
        ));
        if let Some(rows) = ctx.data(|d| d.get_temp::<Arc<Vec<Entry>>>(id)) {
            return rows;
        }
        use Action::*;
        use PaletteAction as A;
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut add = |id: String,
                       group: &'static str,
                       icon: &'static str,
                       label: &str,
                       hint: &'static str,
                       action: Action| {
            if !seen.insert(id.clone()) {
                return;
            }
            let search = format!("{label} {group} {hint} {id}").to_lowercase();
            rows.push(Entry {
                id,
                group,
                icon,
                name: label.into(),
                hint,
                search,
                action,
            });
        };
        for k in Tool::DEFAULT_PINS {
            let (icon, name) = k.studio_label();
            add(shortcut_id(k), "Toolbar", icon, name, "", Shortcut(k));
        }
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        add(
            "tool.Broadcast".into(),
            "Toolbar",
            ph::BROADCAST,
            "Broadcast",
            "Presenter",
            Broadcast,
        );
        for (key, group, icon, name, hint, action) in [
            (
                "sites",
                "Station",
                ph::BROADCAST,
                "Radar stations",
                "Select a site by location or ID",
                Sites,
            ),
            (
                "product",
                "Station",
                ph::DROP,
                "Product menu",
                "Choose radar product",
                Product,
            ),
            (
                "detail",
                "Station",
                ph::SLIDERS_HORIZONTAL,
                "Source & tilt",
                "Radar detail, level, elevation, compare radars and reset motion",
                Page(ControlsPage::RadarDetail),
            ),
            (
                "warnings",
                "Station",
                ph::WARNING,
                "Warnings",
                "Alerts and bulletins",
                Warnings,
            ),
            (
                "replay",
                "Playback",
                ph::CALENDAR_BLANK,
                "Replay",
                "Past scans, archive search, storm library and date",
                Replay,
            ),
            (
                "back",
                "Playback",
                ph::SKIP_BACK,
                "Previous scan",
                "",
                Step(-1),
            ),
            (
                "play",
                "Playback",
                ph::PLAY,
                "Play / pause",
                "Toggle radar loop",
                Step(0),
            ),
            (
                "next",
                "Playback",
                ph::SKIP_FORWARD,
                "Next scan",
                "",
                Step(1),
            ),
            (
                "preferences",
                "Settings",
                ph::GEAR,
                "Preferences",
                "Settings index",
                Page(ControlsPage::Settings),
            ),
            (
                "display",
                "Settings",
                ph::SLIDERS_HORIZONTAL,
                "Display",
                "Radar opacity, edges, smoothing, reduce motion, tilt and bearing",
                Page(ControlsPage::Display),
            ),
            (
                "playback",
                "Settings",
                ph::REPEAT,
                "Playback",
                "Loop presets, frames, duration, speed, hold newest scan",
                Page(ControlsPage::Playback),
            ),
            (
                "alerts",
                "Settings",
                ph::WARNING,
                "Warning preferences",
                "Storm tracks, time marks, watch radius and mute warning tone",
                Page(ControlsPage::WarningPreferences),
            ),
            (
                "studio",
                "Settings",
                ph::VIDEO_CAMERA,
                "Studio",
                "Capture, save PNG, GIF and video loop, publish, share link, copy embed, scene JSON, web page and credit",
                Page(ControlsPage::Studio),
            ),
            (
                "monitor",
                "Settings",
                ph::MONITOR_PLAY,
                "Monitor mode",
                "Full-screen live radar",
                Monitor,
            ),
            (
                "theme",
                "Settings",
                ph::LAYOUT,
                "Layout & theme",
                "Setup",
                Tour,
            ),
            (
                "gps",
                "Places",
                ph::CROSSHAIR,
                "Locate with GPS",
                "Center map on your location",
                Locate,
            ),
            (
                "radar",
                "Views",
                ph::BROADCAST,
                "Radar",
                "Local station",
                View(1),
            ),
            (
                "national",
                "Views",
                ph::GLOBE,
                "National",
                "Mosaic and forecast",
                View(0),
            ),
            ("dual", "Views", ph::COLUMNS, "Dual", "Two panes", View(2)),
            (
                "quad",
                "Views",
                ph::SQUARES_FOUR,
                "Quad",
                "Four panes",
                View(4),
            ),
            (
                "flat",
                "Views",
                ph::MAP_TRIFOLD,
                "2D map",
                "Flat map",
                Projection(false),
            ),
            (
                "raised",
                "Views",
                ph::CUBE,
                "3D map",
                "Volume, tilt, slice and height",
                Projection(true),
            ),
            (
                "local",
                "Forecast",
                ph::CLOUD_RAIN,
                "Local forecast",
                "Next hour, daily outlook and planner",
                Forecast,
            ),
            (
                "hazards",
                "Forecast",
                ph::WARNING,
                "Hazard outlooks",
                "Flood, winter, fire and tropical",
                Hazards,
            ),
            (
                "trends",
                "Forecast",
                ph::LIGHTNING,
                "Storm trends",
                "Hail, wind and tornado odds",
                Storms,
            ),
            (
                "sounding",
                "Forecast",
                ph::WIND,
                "Atmospheric profile",
                "Soundings, parcels and wind shear",
                Sounding,
            ),
            (
                "lab",
                "Forecast",
                ph::CHART_LINE,
                "Ensembles & AI",
                "Compare models and predictions",
                Models,
            ),
            (
                "environment",
                "Forecast",
                ph::SQUARES_FOUR,
                "Storm environment",
                "Moisture, CAPE, helicity and clouds",
                Environment,
            ),
            (
                "briefing",
                "Forecast",
                ph::CLOCK,
                "Forecast briefing",
                "Local outlook and storm arrival times",
                Briefing,
            ),
        ] {
            add(format!("menu.{key}"), group, icon, name, hint, action)
        }
        for (id, icon, name, action) in [
            (
                "restart",
                ph::ARROW_CLOCKWISE,
                "Restart radar loop",
                Restart,
            ),
            ("zoom-in", ph::PLUS, "Zoom in", Zoom(1.)),
            ("zoom-out", ph::MINUS, "Zoom out", Zoom(-1.)),
            ("reading", ph::CROSSHAIR, "Pin a reading", Reading),
            ("browse", ph::STACK, "Browse layers", Browse(1)),
            ("favorites", ph::STAR, "Favorite layers", Browse(2)),
            ("active", ph::STACK, "Active layers", Browse(3)),
        ] {
            add(format!("menu.{id}"), "Radar", icon, name, "", action);
        }
        for (minutes, name) in [
            (Some(15), "15 min"),
            (Some(30), "30 min"),
            (Some(60), "60 min"),
            (None, "Frames"),
        ] {
            add(
                format!("loop.{}", minutes.unwrap_or_default()),
                "Playback",
                ph::REPEAT,
                &format!("Live loop · {name}"),
                "Loop length",
                Loop(minutes),
            );
        }
        for &event in events::EVENTS {
            let (name, tags, site, at, ..) = event;
            add(
                format!("replay.{site}.{at}"),
                "Replay",
                ph::CLOCK,
                name,
                tags,
                Bookmark(event),
            );
        }
        for style in colors::basemaps() {
            add(
                format!("base.{style:?}"),
                "Basemap",
                ph::MAP_TRIFOLD,
                if style == crate::tiles::BasemapStyle::EsriImagery {
                    "Satellite basemap"
                } else {
                    colors::map_name(style)
                },
                style.label(),
                Base(style),
            );
        }
        use crate::settings::SiteMarker;
        for style in [
            SiteMarker::Sweep,
            SiteMarker::Beacon,
            SiteMarker::Focus,
            SiteMarker::Diamond,
        ] {
            add(
                format!("marker.{style:?}"),
                "Station",
                ph::BROADCAST,
                &format!("Site marker · {}", style.label()),
                "",
                Marker(style),
            );
        }
        for style in crate::settings::AlertStyle::ALL {
            let (name, hint) = colors::alert_description(style);
            add(
                format!("alert.{style:?}"),
                "Warnings",
                ph::WARNING,
                &format!("Alert style · {name}"),
                hint,
                Alert(style),
            );
        }
        for (i, c) in CHOICES.iter().enumerate() {
            add(
                format!("draw.{}", c.name),
                "Map tools",
                c.icon,
                c.name,
                c.hint,
                Map(i),
            )
        }
        for layer in crate::app::weather_layers::Layer::ALL {
            let (name, icon, ..) = layer.appearance();
            add(
                format!("layers.{layer:?}"),
                "Layers",
                icon,
                name,
                "",
                Layer(layer),
            );
        }
        for (tab, icon, _, name) in colors::TABS {
            let hint = match tab {
                colors::Tab::Palette(Moment::Reflectivity) => {
                    "Display filter, gate threshold, dBZ, display range, full coverage and 230 km"
                }
                colors::Tab::Alerts => {
                    "Fill opacity, fade-out zoom, polygon appearance and outlines"
                }
                colors::Tab::Map => "Identify roads and landmarks",
                colors::Tab::Layers => "WxTools hail MEHS, echo tops ET, VIL, NROT and PTDS",
                _ => "",
            };
            add(
                format!("colors.{tab:?}"),
                "Map & colors",
                icon,
                name,
                hint,
                Color(tab),
            );
        }
        for (tab, _, product, _) in colors::TABS {
            if let colors::Tab::Palette(moment) = tab {
                for name in crate::colormap::palette_names(moment, self.settings.theme) {
                    add(
                        format!("paint.{moment:?}.{name}"),
                        "Palette",
                        ph::PALETTE,
                        &format!("{product} · {name}"),
                        "Radar colors",
                        Paint(moment, name),
                    );
                }
            }
        }
        for (tab, name) in [
            (FieldTab::Aim, "Target"),
            (FieldTab::Watch, "Watch"),
            (FieldTab::Route, "Route"),
            (FieldTab::Log, "Log"),
            (FieldTab::Offline, "Offline"),
        ] {
            add(
                format!("field.{tab:?}"),
                "Field mode",
                ph::COMPASS,
                name,
                "Compass",
                Field(tab),
            );
        }
        // Station availability is checked at activation so changing sites keeps pins intact.
        for p in crate::products::PRODUCTS.iter() {
            add(
                commands::radar_favorite_id(p.moment, false),
                "Radar",
                ph::BROADCAST,
                p.name,
                p.blurb,
                Palette(A::SetMoment(p.moment, false)),
            );
        }
        add(
            commands::radar_favorite_id(Moment::Velocity, true),
            "Radar",
            ph::WIND,
            "Storm rotation (SRV)",
            "Storm-relative velocity",
            Palette(A::SetMoment(Moment::Velocity, true)),
        );
        for day in 1..=3 {
            add(
                format!("spc.{day}"),
                "SPC",
                ph::POLYGON,
                &format!("SPC Day {day}"),
                "Storm outlook",
                Palette(A::SetOutlookDay(day)),
            );
        }
        for row in self.palette_entries().iter() {
            let (key, icon) = match row.action {
                A::ToggleField(f) => (format!("grid.{}", f.stable_id()), ph::MAP_TRIFOLD),
                A::ToggleOverlay(OverlayToggle::MiniLoop | OverlayToggle::AlertPanel) => continue,
                A::ToggleOverlay(t) => (format!("overlay.{}", t.slug()), ph::STACK),
                A::SetContours(k) => (format!("contour.{k:?}"), ph::WIND),
                A::CycleBasemap
                | A::Reload
                | A::InstantReplay
                | A::GoLive
                | A::CopyViewLink
                | A::CopyLiveSceneLink
                | A::CopyExactSceneLink
                | A::ToggleMute
                | A::OpenInWindy
                | A::SaveDiagnostics => (format!("action.{:?}", row.action), ph::ARROW_RIGHT),
                _ => continue,
            };
            let (name, hint) = match row.action {
                A::ToggleOverlay(OverlayToggle::Tropical) => (
                    "Tropical tracks (NHC)",
                    "Open live hurricane tracks and forecast cones",
                ),
                A::ToggleOverlay(OverlayToggle::Webcams) => (
                    row.label.as_str(),
                    "Browse live weather and highway cameras",
                ),
                A::ToggleOverlay(OverlayToggle::Spotters) => {
                    (row.label.as_str(), "Browse live chasers")
                }
                _ => (row.label.as_str(), row.desc),
            };
            add(key, row.category, icon, name, hint, Palette(row.action));
        }
        let rows = Arc::new(rows);
        ctx.data_mut(|d| d.insert_temp(id, rows.clone()));
        rows
    }

    pub(super) fn tool_active(&mut self, a: Action, page: Option<ControlsPage>) -> bool {
        use Action::*;
        use PaletteAction as A;
        let view = &self.views[self.active];
        match a {
            Palette(A::ToggleField(f)) => view.fields_on.contains(&f),
            Palette(A::ToggleOverlay(t)) => *self.overlay_flag(t),
            Palette(A::SetMoment(m, srv)) => {
                view.moment == m && (m != Moment::Velocity || view.srv == srv)
            }
            Palette(A::SetContours(k)) => self.contour_kind == k,
            Palette(A::SetOutlookDay(d)) => self.filters.outlook_day == d,
            Marker(s) => self.settings.site_marker == s,
            Alert(s) => self.settings.alert_style == s,
            Base(s) => view.basemap == s,
            Loop(n) => self.settings.live_loop_minutes == n,
            Paint(m, n) => self.color_name(m) == n,
            View(n) => {
                !self.comparing_forecast()
                    && n == if self.lean_national_active() {
                        0
                    } else if self.analysis_grid() {
                        self.views.len()
                    } else {
                        1
                    }
            }
            Reading => self.analysis_pick,
            Page(p) => page == Some(p),
            Field(t) => page == Some(ControlsPage::Field) && self.compass.tab == t,
            Step(0) => view.timeline.playing,
            Projection(raised) => (view.camera.pitch_deg > 0.) == raised,
            Map(i) => self.map_choice_selected(&CHOICES[i]),
            _ => false,
        }
    }

    pub(super) fn take_library_action(&mut self, ctx: &Context, page: &mut Option<ControlsPage>) {
        use Action::*;
        let Some(a) = ctx.data_mut(|d| d.remove_temp::<Option<Action>>(Id::new(LIBRARY)).flatten())
        else {
            return;
        };
        let national = self.lean_national_active() || self.comparing_forecast();
        if (national
            && matches!(
                a,
                Page(ControlsPage::RadarDetail)
                    | Step(_)
                    | Restart
                    | Sites
                    | Palette(PaletteAction::SetMoment(..) | PaletteAction::InstantReplay)
            ))
            || (matches!(a, Reading) && !self.interface_pin_enabled())
            || (matches!(a, Environment) && (self.worldwide_view() || self.comparing_forecast()))
        {
            self.toast(ToastKind::Info, "Switch to local radar to use this tool.");
            return;
        }
        if matches!(a, View(_)) && self.tool_active(a, *page) && !self.analysis_focus {
            return;
        }
        let previous = *page;
        if !matches!(
            a,
            Zoom(_) | Restart | Step(_) | Marker(_) | Alert(_) | Base(_) | Paint(..) | Loop(_)
        ) {
            *page = None;
            self.weather_layers.open = false;
            self.forecast_tools = Default::default();
        }
        let (point, label) = self.forecast_target();
        let [lon, lat] = point;
        match a {
            Page(p) => *page = (previous != Some(p)).then_some(p),
            Field(t) => {
                if self.map_tools_active() {
                    self.finish_map_tools()
                }
                *page = Some(ControlsPage::Field);
                ctx.data_mut(|d| {
                    d.insert_temp(Id::new("lightweight_controls_drawer").with("field tab"), t)
                });
            }
            Color(t) => {
                *page = Some(ControlsPage::MapColors {
                    from_display: false,
                });
                ctx.data_mut(|d| d.insert_temp(Id::new("tool palette tab"), Some(t)));
            }
            Layer(l) => self.open_layer_controls(ctx, l),
            Browse(tab) => self.browse_layers(tab),
            Bookmark((_, _, site, at, lon, lat, z)) => {
                if let Ok(t) = at.parse() {
                    self.open_archive_scan(ctx, site, (lon, lat), z, t);
                }
            }
            Loop(length) => {
                if self.settings.live_loop_minutes != length {
                    self.settings.live_loop_minutes = length;
                    self.lean_loop_window_changed();
                    self.settings_checked = None;
                    self.request_settings_save();
                }
            }
            Marker(s) => {
                self.settings.site_marker = s;
                self.settings_checked = None;
                self.request_settings_save();
            }
            Alert(s) => {
                self.settings.alert_style = s;
                self.settings_checked = None;
                self.request_settings_save();
            }
            Base(s) => self.set_lean_basemap(s),
            Paint(m, name) => {
                let custom = name != crate::colormap::default_name(m, self.settings.theme);
                self.set_lean_palette(
                    m,
                    custom.then(|| format!("{}{name}", crate::colormap::BUILTIN_PREFIX)),
                );
            }
            Zoom(delta) => self.zoom_active_map(delta),
            Reading => {
                if self.interface_pin_enabled() {
                    self.analysis_pick = !self.analysis_pick;
                    self.tool = MapTool::Interrogate;
                }
            }
            Restart => {
                self.autoplay_pending = false;
                self.views[self.active].timeline.restart_loop();
            }
            // These feeds are owned by Weather Layers, which recomputes the raw
            // overlay flags each frame. Open their controls just like a layer pin.
            Palette(PaletteAction::ToggleOverlay(OverlayToggle::Tropical)) => {
                self.open_layer_controls(ctx, crate::app::weather_layers::Layer::Tropical)
            }
            Palette(PaletteAction::ToggleOverlay(
                t @ (OverlayToggle::Spotters | OverlayToggle::Webcams),
            )) => self.open_camera_category(ctx, matches!(t, OverlayToggle::Spotters)),
            Palette(p) => {
                if let PaletteAction::SetMoment(m, _) = p {
                    if !self.available_moments()[m.index()] {
                        self.toast(ToastKind::Info, "Product unavailable at this station.");
                        return;
                    }
                }
                if matches!(p, PaletteAction::SetMoment(..)) {
                    self.views[self.active].show_radar = true;
                }
                if national && matches!(p, PaletteAction::GoLive | PaletteAction::ToggleField(_)) {
                    self.open_lean_radar(ctx)
                }
                self.apply_palette(p, ctx)
            }
            Step(n) => {
                self.autoplay_pending = false;
                if n == 0 {
                    self.toggle_radar_loop()
                } else {
                    self.views[self.active].timeline.step_cut(n);
                }
            }
            Map(i) => {
                if self.map_margin_open() {
                    self.close_map_margin()
                }
                if !self.map_tools_active() {
                    self.open_map_tools();
                }
                self.choose_map_tool(&CHOICES[i]);
            }
            View(n) => self.select_studio_view(ctx, n, false),
            Projection(raised) => self.set_projection(ctx, raised),
            Sites => self.site_dialog = Some(Default::default()),
            Warnings => {
                if self.map_margin_open() {
                    self.close_map_margin()
                } else {
                    self.open_station_alerts()
                }
            }
            Locate => {
                if !self.setup_locating() {
                    self.open_lean_location(None);
                    self.request_lean_fix()
                }
            }
            Monitor => {
                if self.can_monitor() {
                    self.start_monitor()
                } else {
                    self.toast(ToastKind::Info, "Monitor mode needs live radar.")
                }
            }
            Tour => self.tour.start(),
            Forecast => self.fetch_point_forecast(ctx, lon, lat),
            Storms | Hazards => {
                self.toggle_forecast_tools();
                self.forecast_tools.page = if matches!(a, Storms) {
                    forecast_tools::Page::Storms
                } else {
                    forecast_tools::Page::Hazards
                };
            }
            Sounding => self.fetch_sounding(lon, lat),
            Models => self.open_forecast_lab(ctx, lon, lat),
            Briefing => {
                self.open_forecast_briefing_at((label != "Map center").then_some((label, point)))
            }
            Environment => {
                let on = self.analysis_grid() && self.views.iter().any(|v| !v.show_radar);
                self.lean_storm_environment(ctx, point, !on);
            }
            #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
            Broadcast => self.open_broadcast_mode(false),
            Shortcut(_) | Product | Replay => unreachable!("handled by the ribbon"),
        }
        ctx.request_repaint();
    }
}
pub(super) fn queue(ctx: &Context, action: Action) {
    ctx.data_mut(|d| d.insert_temp(Id::new(LIBRARY), Some(action)));
    ctx.request_repaint();
}

#[cfg(all(
    test,
    feature = "lightweight-viewer",
    not(any(target_arch = "wasm32", target_os = "android"))
))]
mod tests;
