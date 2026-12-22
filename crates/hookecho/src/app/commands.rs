use super::*;

/// A boolean overlay/panel toggle addressable by name, so the layers panel and command palette
/// can flip any of them without a match arm per surface (see [`HookEchoApp::overlay_flag`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum OverlayToggle {
    AlertPanel,
    StormReports,
    Spotters,
    RadarSites,
    Metar,
    Webcams,
    Fires,
    Aqi,
    Stations,
    Dat,
    Gauges,
    Tropical,
    /// County power outages (ODIN).
    Outages,
    ProbSevere,
    Aviation,
    Tfr,
    RangeRings,
    ScanBoundary,
    Sensors,
    Hodo,
    Cells,
    Tracks,
    ArrivalCones,
    Nowcast,
    Tds,
    Couplets,
    Tbss,
    ZdrColumns,
    Alerts,
    Mds,
    Mping,
    Pireps,
    Recon,
    Fronts,
    /// SPC tornado and severe thunderstorm watches in effect.
    Watches,
    /// Cell tracks computed here from reflectivity, for sites with no Level 3 SCIT product.
    LocalTracks,
    GlmLightning,
    /// Ground strikes republished onto the user's own MQTT broker (see `strikes_topic`).
    Strikes,
    Wind,
    LinkCameras,
    LinkTimes,
    LockSourceFrame,
    /// The always-on-top mini-loop window (desktop only).
    MiniLoop,
    /// Beam-vs-terrain blockage shading for the displayed tilt (chase mode).
    Blockage,
}

impl OverlayToggle {
    /// Every toggle, for the persistence sweep. A new variant belongs here too, or it silently
    /// stops being remembered across restarts.
    pub(crate) const ALL: [OverlayToggle; 44] = [
        Self::AlertPanel,
        Self::StormReports,
        Self::Spotters,
        Self::RadarSites,
        Self::Metar,
        Self::Webcams,
        Self::Fires,
        Self::Aqi,
        Self::Stations,
        Self::Dat,
        Self::Gauges,
        Self::Tropical,
        Self::Outages,
        Self::ProbSevere,
        Self::Aviation,
        Self::Tfr,
        Self::RangeRings,
        Self::ScanBoundary,
        Self::Sensors,
        Self::Hodo,
        Self::Cells,
        Self::Tracks,
        Self::ArrivalCones,
        Self::Nowcast,
        Self::Tds,
        Self::Couplets,
        Self::Tbss,
        Self::ZdrColumns,
        Self::Alerts,
        Self::Mds,
        Self::Mping,
        Self::Pireps,
        Self::Recon,
        Self::Fronts,
        Self::Watches,
        Self::LocalTracks,
        Self::GlmLightning,
        Self::Strikes,
        Self::Wind,
        Self::LinkCameras,
        Self::LinkTimes,
        Self::LockSourceFrame,
        Self::MiniLoop,
        Self::Blockage,
    ];

    /// Toggles that describe the current window arrangement rather than a global layer. Pane
    /// links are captured directly by workspaces; the mini loop is only a temporary window.
    pub(crate) fn session_only(self) -> bool {
        matches!(
            self,
            Self::LinkCameras | Self::LinkTimes | Self::LockSourceFrame | Self::MiniLoop
        )
    }

    /// Tropical tracks and cones stay enabled, including when older saved layouts omit them.
    pub(super) fn enabled(self, requested: bool) -> bool {
        self == Self::Tropical || requested
    }

    pub(super) fn visible_in_lightweight(self) -> bool {
        matches!(self, Self::Alerts | Self::RadarSites)
    }

    /// Missing history uses startup defaults; recorded empty history turns optional layers off.
    pub(super) fn restored(self, saved: Option<&[String]>) -> Option<bool> {
        if self.session_only() { return None; }
        let requested = saved.map_or_else(
            || matches!(self, Self::RadarSites | Self::Outages | Self::Alerts | Self::Mds
                | Self::Watches | Self::Cells | Self::Tracks),
            |names| names.iter().any(|name| *name == self.slug()),
        );
        Some(self.enabled(requested))
    }

    /// Stable name used in the settings file. Persisted as a string, not as the enum: an unknown
    /// name written by a newer build has to be skippable, and a failed `Settings` parse takes the
    /// whole file down with it.
    pub(crate) fn slug(self) -> String {
        // The variant name, which is also the serde name — one list of names, not two.
        format!("{self:?}")
    }

    pub(crate) fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.slug() == s)
    }
}

/// A floating window the palette can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum AppWindow {
    Site,
    Settings,
    Markers,
    Placefiles,
    Palettes,
    Events,
    /// Replay a recorded drive against the archive.
    ChaseReplay,
    StormChasers,
    PublicStreams,
    CameraReplay,
    Digest,
    Afd,
    Cappi,
    Volume3d,
    StormTable,
    /// Shortcuts, vocabulary, the tour, and what changed — one searchable page.
    #[serde(alias = "Glossary")]
    Help,
    /// The user's own alert rules.
    AlertRules,
    /// Warning verification lab (IEM Cow): how the office's warnings scored on an event day.
    Verify,
    Climatology,
    LayerManager,
    /// First-run setup: which radar to open to.
    #[serde(alias = "Wizard")]
    Setup,
    /// The spotlight tour of the live chrome.
    Tour,
    About,
}

/// Stable radar keys share the existing persisted favorites collection with derived fields.
pub(crate) fn radar_favorite_id(moment: Moment, relative: bool) -> String {
    format!("radar.moment.{}.{}", moment.index(), u8::from(moment == Moment::Velocity && relative))
}

/// One thing the user can do, addressable from any surface (layers panel, command palette,
/// mobile quick-layers sheet). The single registry keeps those surfaces in sync for free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum PaletteAction {
    /// Select a radar moment; the bool is the storm-relative flag (velocity only).
    SetMoment(Moment, bool),
    /// Four panes, one product, four distinct tilts, cameras linked.
    AllTilts,
    CompareVelocity,
    ToggleField(crate::render::FieldLayer),
    ToggleFavorite(crate::render::FieldLayer),
    ToggleRadarFavorite(Moment, bool),
    ToggleOverlay(OverlayToggle),
    /// Open the SPC outlook day and hazard controls.
    OpenOutlooks,
    /// Open display and projection controls for the active pane.
    OpenMapSettings,
    /// Open the public Spotter Network's range and active-time controls.
    OpenSpotterSettings,
    /// Show Day 1 SPC outlook, or hide the selected outlook.
    ToggleOutlook,
    SetOutlookDay(u8),
    SetOutlookKind(u8),
    SetContours(ContourKind),
    Tool(MapTool),
    ExportRegionStats,
    ExportDetectorHistory,
    OpenWindow(AppWindow),
    SetPanes(usize),
    UndoWorkspaceAction,
    CycleBasemap,
    ToggleMute,
    /// Show/hide the docked timeline bar under the map (desktop).
    /// Show/hide the docked sidebar on the left (desktop).
    TogglePanel,
    Reload,
    InstantReplay,
    GoLive,
    /// Hand the current view off to windy.com in the browser.
    OpenInWindy,
    /// Share the full scene, preserving whether it is live or pinned to a time.
    CopyViewLink,
    CopyLiveSceneLink,
    CopyExactSceneLink,
    /// Open Help at the glossary entry that explains a label's abbreviation. An index into
    /// `ui::glossary::ENTRIES` rather than the term itself, so the action stays `Copy`.
    Explain(usize),
    /// Snapshot the current pane layout as a new workspace.
    SaveWorkspace,
    SaveDiagnostics,
    ExportCase,
    ExportCaseReport,
    ImportCase,
    /// Restore the saved workspace at this index (an index, not the workspace itself, so the enum
    /// stays `Copy` and the palette rows stay cheap).
    ApplyWorkspace(usize),
    /// A task-oriented, unsaved arrangement built from the existing pane and field systems.
    ApplyAnalystPreset(u8),
}

/// A registry row: what it's called, where it lives, what it does, and (for toggles) its state.
#[derive(Clone)]
pub(crate) struct PaletteEntry {
    pub label: String,
    pub category: &'static str,
    pub action: PaletteAction,
    pub on: Option<bool>,
    /// One line of plain English. Jargon labels ("AzShear (0–2 km)") mean nothing on their own.
    pub desc: &'static str,
    /// Everyday entries sort before specialist entries inside their group.
    pub common: bool,
    /// The key bound to this action, if any — included in the row's hover help.
    pub key: Option<String>,
    /// Current network health. Disabled, static and local-only rows deliberately carry none.
    pub health: Option<SourceHealth>,
    pub favorite: bool,
    pub recent: Option<usize>,
}

impl HookEchoApp {
    /// Does any pane want this field layer? The grids are fetched once and shared, so one pane
    /// asking is enough to keep the download alive.
    pub(super) fn field_wanted(&self, layer: crate::render::FieldLayer) -> bool {
        self.views.iter().any(|v| v.fields_on.contains(&layer))
    }

    /// Turn a field layer on or off in the active pane.
    pub(super) fn set_field(&mut self, layer: crate::render::FieldLayer, on: bool) {
        let set = &mut self.views[self.active].fields_on;
        if on {
            set.insert(layer);
            // A canceled or failed download still has a start time. An explicit
            // tap should fetch immediately unless the cached mosaic is usable.
            if layer == crate::render::FieldLayer::Mrms
                && (self.fields.get(&layer).is_none_or(|s| s.metadata.is_none())
                    || !self.field_aligned(self.active, layer))
            {
                self.fields.entry(layer).or_default().last_fetch = None;
            }
            if let crate::render::FieldLayer::MrmsCatalog(index) = layer {
                if wxdata::mrms::CATALOG.get(index as usize).is_some_and(|entry| {
                    matches!(entry.product.split_once('/').map(|(region, _)| region),
                        Some("ALASKA" | "HAWAII" | "GUAM" | "CARIB"))
                }) {
                    self.fields.entry(layer).or_default().last_fetch = None;
                }
            }
        } else {
            set.remove(&layer);
            if !self.views.iter().any(|view| !view.show_radar && view.fields_on.contains(&layer)) {
                let replay_count = self.mrms_loops.len();
                self.mrms_loops.retain(|loop_state| loop_state.layer != layer);
                if replay_count != self.mrms_loops.len() {
                    let mut requests = self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    requests.cancel(&RequestLane::Field(layer));
                    requests.cancel(&RequestLane::MrmsMeasurement(layer));
                    if let Some(state) = self.fields.get_mut(&layer) {
                        state.last_fetch = None;
                        state.mrms_measurement = None;
                    }
                }
            }
        }
    }

    /// The boolean behind an [`OverlayToggle`]. One place to resolve a named toggle so the
    /// layers panel, command palette, and mobile sheet never drift apart.
    pub(super) fn overlay_flag(&mut self, t: OverlayToggle) -> &mut bool {
        use OverlayToggle as T;
        match t {
            T::AlertPanel => &mut self.show_alert_panel,
            T::StormReports => &mut self.show_storm_reports,
            T::Spotters => &mut self.show_spotters,
            T::RadarSites => &mut self.show_radar_sites,
            T::Metar => &mut self.show_metar,
            T::Webcams => &mut self.show_webcams,
            T::Fires => &mut self.show_fires,
            T::Aqi => &mut self.show_aqi,
            T::Stations => &mut self.show_stations,
            T::Dat => &mut self.show_dat,
            T::Gauges => &mut self.show_gauges,
            T::Tropical => &mut self.show_tropical,
            T::Outages => &mut self.show_outages,
            T::ProbSevere => &mut self.show_probsevere,
            T::Aviation => &mut self.show_aviation,
            T::Tfr => &mut self.show_tfr,
            T::RangeRings => &mut self.show_range_rings,
            T::ScanBoundary => &mut self.show_scan_boundary,
            T::Fronts => &mut self.show_fronts,
            T::GlmLightning => &mut self.show_glm,
            T::Strikes => &mut self.show_strikes,
            T::Wind => &mut self.show_wind,
            T::Sensors => &mut self.show_sensors,
            T::Hodo => &mut self.show_hodo,
            T::Cells => &mut self.filters.show_cells,
            T::Tracks => &mut self.filters.show_tracks,
            T::ArrivalCones => &mut self.filters.show_arrival_cones,
            T::Nowcast => &mut self.filters.show_nowcast,
            T::Tds => &mut self.filters.show_tds,
            T::Tbss => &mut self.filters.show_tbss,
            T::ZdrColumns => &mut self.filters.show_zdr_columns,
            T::Couplets => &mut self.filters.show_couplets,
            T::Alerts => &mut self.filters.show_alerts,
            T::Mds => &mut self.filters.show_mds,
            T::Watches => &mut self.filters.show_watches,
            T::LocalTracks => &mut self.show_local_tracks,
            T::Mping => &mut self.show_mping,
            T::Pireps => &mut self.show_pireps,
            T::Recon => &mut self.show_recon,
            T::LinkCameras => &mut self.link_cameras,
            T::LinkTimes => &mut self.link_times,
            T::LockSourceFrame => &mut self.lock_source_frame,
            T::MiniLoop => &mut self.mini_loop,
            T::Blockage => &mut self.show_blockage,
        }
    }

    /// Startup and bundle import must update the flags before dirty-diff writes them back.
    pub(super) fn restore_overlay_settings(&mut self) {
        let saved = self.settings.overlays_on.clone();
        for toggle in OverlayToggle::ALL {
            if let Some(enabled) = toggle.restored(saved.as_deref()) {
                *self.overlay_flag(toggle) = enabled;
            }
        }
        self.rebuild_overlays();
    }

    /// Run one registry action. Every surface (drawer, pills, mobile sheets) routes through it.
    pub(crate) fn apply_palette(&mut self, action: PaletteAction, ctx: &egui::Context) {
        self.record_interaction(match &action {
            PaletteAction::SetMoment(..) => "select_product",
            PaletteAction::SetPanes(..) => "pane_layout_command",
            PaletteAction::GoLive => "go_live",
            PaletteAction::InstantReplay => "instant_replay",
            PaletteAction::SetContours(..) => "select_contours",
            _ => "command",
        });
        use AppWindow as W;
        if matches!(action, PaletteAction::OpenWindow(_)) { self.drawer.resume(); }
        match action {
            PaletteAction::SetMoment(m, srv) => {
                if self.worldwide_view() {
                    self.toast(ToastKind::Info, "This imagery source has no native radar moments or elevation scans. Choose a radar station for analysis.");
                    return;
                }
                if self.layer_model_on() && !self.layer_prefs().model_show_radar {
                    self.layer_prefs_mut().models = false;
                }
                let v = &mut self.views[self.active];
                v.moment = m;
                v.custom_product = None;
                v.clamp_tilt_to_moment();
                if m == Moment::Velocity {
                    v.srv = srv;
                }
            }
            PaletteAction::ToggleField(layer) => {
                // The active pane's choice, not the app's: that is what makes two panes able to
                // show two fields.
                let on = self.views[self.active].fields_on.contains(&layer);
                if !on && layer.descriptor().is_some() {
                    self.settings.record_recent_field(layer.stable_id());
                    self.request_settings_save();
                }
                self.set_field(layer, !on);
            }
            PaletteAction::ToggleRadarFavorite(moment, relative) => {
                self.settings.toggle_favorite_field(&radar_favorite_id(moment, relative));
                self.request_settings_save();
            }
            PaletteAction::ToggleFavorite(layer) => {
                self.settings.toggle_favorite_field(layer.stable_id());
                self.request_settings_save();
            }
            PaletteAction::ToggleOverlay(t) => {
                let f = self.overlay_flag(t);
                *f = t.enabled(!*f);
                // These feed the assembled feature set rather than a painter flag.
                use OverlayToggle as T;
                if matches!(
                    t,
                    T::Tropical
                        | T::Outages
                        | T::ProbSevere
                        | T::Aviation
                        | T::Tfr
                        | T::Alerts
                        | T::Mds
                        | T::Fires
                ) {
                    self.rebuild_overlays();
                }
            }
            PaletteAction::OpenMapSettings => {
                self.panel_open = true;
                self.show_alert_panel = false;
                self.sidebar_focus_search = false;
                self.layers_query.clear();
                self.panel_section = PanelSection::Tools;
                self.drawer.show_search();
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("panel_settings_page"), Some("Map settings"));
                    d.insert_temp(egui::Id::new("context_all_controls"), false);
                });
            }
            PaletteAction::OpenSpotterSettings => {
                self.show_spotters = true;
                self.panel_open = true;
                self.show_alert_panel = false;
                self.sidebar_focus_search = false;
                self.layers_query.clear();
                self.panel_section = PanelSection::Tools;
                self.drawer.show_search();
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("panel_settings_page"), Some("Spotters"));
                    d.insert_temp(egui::Id::new("context_all_controls"), false);
                });
            }
            PaletteAction::OpenOutlooks => {
                self.panel_open = true;
                self.show_alert_panel = false;
                self.sidebar_focus_search = false;
                self.layers_query.clear();
                self.panel_section = PanelSection::Tools;
                self.drawer.show_search();
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("panel_settings_page"), Some("Outlooks"));
                    d.insert_temp(egui::Id::new("context_all_controls"), false);
                });
            }
            PaletteAction::ToggleOutlook => {
                self.filters.outlook_day = if self.filters.outlook_day == 0 { 1 } else { 0 };
                if self.filters.outlook_day == 1 && self.displayed_outlook().is_none() {
                    self.spawn_overlay(ctx, OverlaySource::Outlook(1, self.outlook_kind_for_day()));
                }
                self.rebuild_overlays();
            }
            PaletteAction::SetOutlookDay(day) if day <= 3 => {
                self.filters.outlook_day = day;
                if day > 0 && self.displayed_outlook().is_none() {
                    self.spawn_overlay(ctx, OverlaySource::Outlook(day, self.outlook_kind_for_day()));
                }
                self.rebuild_overlays();
            }
            PaletteAction::SetOutlookKind(index) => {
                use wxdata::spc::OutlookKind;
                let kind = if index == 4 { OutlookKind::Severe } else {
                    let Some(&kind) = OutlookKind::ALL.get(index as usize) else { return };
                    kind
                };
                let mut day = self.filters.outlook_day.max(1);
                if !outlook::map_kinds(day).contains(&kind) {
                    day = if kind == OutlookKind::Severe { 3 } else { 1 };
                }
                self.filters.outlook_day = day;
                self.filters.outlook_kind = kind;
                if self.displayed_outlook().is_none() {
                    self.spawn_overlay(ctx, OverlaySource::Outlook(day, kind));
                }
                self.rebuild_overlays();
            }
            PaletteAction::SetOutlookDay(_) => {}
            PaletteAction::SetContours(k) => self.contour_kind = k,
            // Tapping the armed tool disarms it. Interrogate is the resting state, so "off" means
            // back to it — without this the row read ON with no way to turn it off.
            PaletteAction::Tool(t) => {
                self.tool = if self.tool == t {
                    MapTool::Interrogate
                } else {
                    t
                };
                if chrome::compact(ctx) {
                    self.panel_open = false;
                    self.sidebar_focus_search = false;
                }
            }
            PaletteAction::ExportRegionStats => self.export_region_stats(),
            PaletteAction::ExportDetectorHistory => self.export_detector_history(),
            PaletteAction::SetPanes(n) => {
                if n > 1 { self.compare_radar_products(n, ctx); }
                else { self.set_pane_count(n); }
                if n > 1 {
                    self.hint(
                        "panes",
                        "Each pane keeps its own radar, product and tilt \u{2014} turn \
                         off Link map positions or Link timelines to explore independently",
                    );
                }
            }
            PaletteAction::ApplyAnalystPreset(preset) => self.apply_analyst_preset(preset, ctx),
            PaletteAction::AllTilts => self.apply_all_tilts(ctx),
            PaletteAction::CompareVelocity => self.compare_velocity(ctx),
            PaletteAction::CycleBasemap => {
                let (mb, mt) = (
                    !self.settings.mapbox_key.is_empty(),
                    !self.settings.maptiler_key.is_empty(),
                );
                let next = self.views[self.active].basemap.next(
                    mb,
                    mt,
                    crate::tiles::valid_xyz_template(&self.settings.custom_tile_url),
                );
                self.set_basemap(next);
            }
            PaletteAction::ToggleMute => self.apply_action(BindableAction::ToggleMute, ctx),
            PaletteAction::Explain(i) => self.help_hub.explain(i),
            PaletteAction::TogglePanel => self.panel_open = !self.panel_open,
            PaletteAction::Reload => self.trigger_reload(ctx),
            PaletteAction::InstantReplay => self.instant_replay(),
            PaletteAction::GoLive => {
                for (idx, view) in self.views.iter_mut().enumerate() {
                    if idx == self.active || (LIGHTWEIGHT_VIEWER && self.link_times) {
                        view.timeline.go_head();
                        view.pin_low_cut();
                        if LIGHTWEIGHT_VIEWER {
                            view.recovery_cut = None;
                            view.last_poll = None;
                        }
                    }
                }
                ctx.request_repaint();
            }
            PaletteAction::CopyViewLink => {
                self.share_scene_link(self.current_scene_time_mode(), ctx);
            }
            PaletteAction::CopyLiveSceneLink => self.share_scene_link(crate::workspace::SceneTimeMode::Live, ctx),
            PaletteAction::CopyExactSceneLink => self.share_scene_link(crate::workspace::SceneTimeMode::Exact, ctx),
            PaletteAction::UndoWorkspaceAction => self.undo_workspace_action(ctx),
            PaletteAction::SaveDiagnostics => self.export_diagnostics(),
            PaletteAction::SaveWorkspace => {
                let ws = self.capture_workspace();
                let name = ws.name.clone();
                self.settings.workspaces.push(ws);
                self.request_settings_save();
                // ponytail: auto-named, renamed in Settings. A naming dialog mid-storm is the
                // last thing anyone wants.
                self.toast(
                    ToastKind::Success,
                    format!("Saved \u{2014} rename \"{name}\" in Settings"),
                );
            }
            PaletteAction::ExportCase => self.export_case(),
            PaletteAction::ExportCaseReport => self.export_case_report(),
            PaletteAction::ImportCase => {
                crate::dialog::request_open(crate::dialog::ImportKind::CaseManifest, "")
            }
            PaletteAction::ApplyWorkspace(i) => {
                if let Some(ws) = self.settings.workspaces.get(i).cloned() {
                    if ws.adopt_site && self.views[self.active].site.is_none() {
                        let camera = self.views[self.active].camera;
                        let (lon, lat) = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
                        let local = crate::geo::nearest_site_id(lon, lat);
                        if local.is_none() {
                            self.toast(ToastKind::Info, "No nearby supported radar provides native scans here. Worldwide imagery remains available.");
                            return;
                        }
                        self.views[self.active].site = local;
                    }
                    self.apply_workspace(&ws, ctx);
                    self.toast(ToastKind::Info, format!("Workspace: {}", ws.name));
                }
            }
            PaletteAction::OpenInWindy => {
                let v = &self.views[self.active];
                let c = v.camera.center;
                let (lon, lat) = crate::render::mercator::world_to_lonlat(c.0, c.1);
                // Pick the layer the user deliberately turned on, not the one that is always
                // there: radar is the default state, so leading with it would make every other
                // branch dead code and always land people on the same Windy page.
                let overlay = if self.show_wind {
                    "wind"
                } else if self.field_wanted(crate::render::FieldLayer::Cape) {
                    "cape"
                } else if v.basemap.slug().starts_with("goes") {
                    "satellite"
                } else if v.show_radar && v.volume.is_some() {
                    "radar"
                } else {
                    "wind"
                };
                let url = windy_url(overlay, lon, lat, v.camera.zoom);
                if let Err(e) = crate::platform::open_url(&url) {
                    log::warn!("could not open {url}: {e}");
                }
            }
            PaletteAction::OpenWindow(w) => match w {
                W::Site => {
                    if self.site_dialog.is_none() {
                        self.site_dialog = Some(Default::default());
                    }
                }
                W::Settings => self.settings_window.open = true,
                W::Markers if LIGHTWEIGHT_VIEWER => self.open_lean_location(None),
                W::Markers => self.marker_window.open = true,
                W::Placefiles => self.placefile_window.open = true,
                W::Palettes => self.palette_editor.open = true,
                W::Events => self.event_window.open = true,
                W::ChaseReplay => self.chase_replay.open = true,
                W::StormChasers => {
                    self.show_chaser_dashboard = true;
                    self.show_spotters = true;
                }
                W::PublicStreams => {
                    self.show_stream_dashboard = true;
                    self.dotcam_last_fetch = None;
                }
                W::CameraReplay => self.camera_replay.open = true,
                W::Digest => {
                    self.digest_window.open = true;
                    self.generate_digest();
                }
                W::Afd => {
                    self.afd_open = true;
                    self.fetch_afd();
                }
                W::Cappi => {
                    self.show_cappi = true;
                    self.cappi_key = None; // force a re-slice on open
                }
                W::StormTable => self.cells_window.toggle(),
                W::Help => self.help_hub.toggle(),
                W::AlertRules => self.rules_window.toggle(),
                W::Verify => self.open_verify(),
                W::Volume3d => self.build_volume3d(),
                W::Climatology => {
                    self.climo_open = true;
                    self.load_climatology();
                }
                W::LayerManager => self.layer_window_open = true,
                W::Setup => self.firstrun.start(),
                W::Tour => self.tour.start(),
                W::About => {
                    self.about_open = true;
                    self.check_for_update(ctx);
                }
            },
        }
    }

    pub(super) fn apply_action(&mut self, action: BindableAction, ctx: &egui::Context) {
        use BindableAction as A;
        match action {
            // Everything the registry already knows how to do runs through the one executor.
            A::Palette(p) => self.apply_palette(p, ctx),
            A::TiltUp => {
                let v = &mut self.views[self.active];
                v.follow_low_cut = false;
                if let Some(vol) = &v.volume {
                    if v.tilt + 1 < vol.elevations.len() {
                        v.tilt += 1;
                    }
                }
            }
            A::TiltDown => {
                let v = &mut self.views[self.active];
                v.follow_low_cut = false;
                v.tilt = v.tilt.saturating_sub(1);
            }
            A::OpenSiteDialog => {
                if self.site_dialog.is_none() {
                    self.site_dialog = Some(Default::default());
                }
            }
            A::ToggleAlertPanel => {
                // The bell tab and the panel are one surface now: the key opens the panel on
                // Alerts, and closes it if that's already what's showing.
                let showing = self.panel_open && self.show_alert_panel;
                self.panel_open = !showing;
                self.show_alert_panel = true;
                self.panel_section = PanelSection::Alerts;
            }
            A::ToggleObs => {
                self.obs_mode = !self.obs_mode;
                if !self.obs_mode {
                    self.obs_tour = false;
                }
            }
            A::ToggleObsTour => {
                self.obs_tour = !self.obs_tour;
                self.obs_tour_last = None; // step immediately on enable
                if self.obs_tour {
                    self.obs_mode = true;
                }
            }
            A::ToggleDrawer => {
                // Hidden: bring it back and land in the search box. Visible: focus the search,
                // which is what the key always did.
                self.panel_open = true;
                self.panel_section = PanelSection::Tools;
                self.show_alert_panel = false;
                self.sidebar_focus_search = true;
            }
            A::StepBack => self.views[self.active].timeline.step_cut(-1),
            A::StepForward => self.views[self.active].timeline.step_cut(1),
            A::Fullscreen => {
                // Desktop only; mobile is already fullscreen.
                if !cfg!(target_os = "android") {
                    let cur = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!cur));
                }
            }
            A::CommandSearch => {
                self.layers_query.clear();
                self.obs_mode = false;
                self.mobile_chrome_hidden = false;
                self.drawer.show_search();
                self.panel_open = true;
                self.panel_section = PanelSection::Tools;
                self.show_alert_panel = false;
                self.sidebar_focus_search = true;
            }
            A::CheatSheet => self.show_cheatsheet = !self.show_cheatsheet,
            A::ToggleMute => {
                self.settings.mute_alerts = !self.settings.mute_alerts;
                let msg = if self.settings.mute_alerts {
                    "Audio alerts muted"
                } else {
                    "Audio alerts unmuted"
                };
                self.toast(ToastKind::Info, msg);
            }
        }
    }

    /// Streamer/OBS auto-tour: every ~12 s, fly the active camera to the next active-warning
    /// centroid (highest-severity first), cycling. No-op with no warnings in the feed.
    pub(super) fn drive_obs_tour(&mut self) {
        if !self.obs_tour {
            return;
        }
        if self
            .obs_tour_last
            .is_some_and(|t| t.elapsed().as_secs() < 12)
        {
            return;
        }
        // Centroids of active warning polygons, tornado/severe first.
        let mut targets: Vec<(u8, f64, f64)> = self
            .alert_features
            .iter()
            .filter(|f| f.kind == overlay::FeatureKind::Warning)
            .filter_map(|f| {
                let (w, s, e, n) = f.bbox()?;
                let sev = if f.title.to_lowercase().contains("tornado") {
                    0
                } else {
                    1
                };
                Some((sev, (w + e) / 2.0, (s + n) / 2.0))
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        targets.sort_by_key(|t| t.0);
        self.obs_tour_last = Some(Instant::now());
        self.obs_tour_idx = (self.obs_tour_idx + 1) % targets.len();
        let (_, lon, lat) = targets[self.obs_tour_idx];
        let cam = &mut self.views[self.active].camera;
        cam.center = crate::render::mercator::lonlat_to_world(lon, lat);
        cam.zoom = cam.zoom.max(8.5);
    }

    /// Force-refresh the active view: re-list the day's volumes, and refetch the head volume
    /// when following live.
    pub(super) fn retry_radar(&mut self, ctx: &egui::Context) {
        let view = &mut self.views[self.active];
        view.head_request.cancel();
        view.frame_request.cancel();
        view.list_request.cancel();
        view.timeline.listing = false;
        view.last_list_failure = None;
        view.loading = false;
        view.last_poll = None;
        self.trigger_reload(ctx);
        ctx.request_repaint();
    }

    pub(super) fn trigger_reload(&mut self, ctx: &egui::Context) {
        let idx = self.active;
        self.views[idx].timeline.frames_key = None; // force a fresh listing
        let site = self.views[idx].site.clone();
        if self.views[idx].timeline.following {
            if let Some(s) = site {
                self.views[idx].loading = true;
                self.views[idx].last_poll = Some(Instant::now());
                self.spawn_fetch(idx, s, None, ctx.clone());
            }
        }
    }
}
