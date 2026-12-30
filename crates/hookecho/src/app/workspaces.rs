use super::*;

impl HookEchoApp {
    /// Snapshot the current arrangement. Auto-named: naming things is a peacetime activity.
    pub(super) fn capture_workspace(&mut self) -> crate::workspace::Workspace {
        let overlays_on: Vec<String> = OverlayToggle::ALL
            .into_iter()
            .filter(|t| !t.session_only() && *self.overlay_flag(*t))
            .map(|t| t.slug())
            .collect();
        crate::workspace::Workspace {
            name: format!("Workspace {}", self.settings.workspaces.len() + 1),
            panes: self
                .views
                .iter()
                .map(crate::workspace::PaneSnap::capture)
                .collect(),
            active: self.active,
            link_cameras: self.link_cameras,
            link_times: self.link_times,
            overlays_on,
            // A workspace you saved records the sites you had open; only the shipped starters
            // adopt whatever is on screen.
            adopt_site: false,
            // The workspace-wide list stays as the union across panes: it is what an older build
            // reads, and what a pane snapshot written before per-pane layers falls back to.
            fields_on: crate::render::FieldLayer::draw_order()
                .filter(|l| self.field_wanted(*l))
                .map(|l| l.stable_id().to_string())
                .collect(),
            chrome: Some(self.capture_chrome()),
        }
    }

    fn current_case(&mut self) -> anyhow::Result<crate::casefile::CaseManifest> {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%MZ");
        let name = format!("HookEcho case {stamp}");
        let mut workspace = self.capture_workspace();
        workspace.name = name.clone();
        let panes = self
            .views
            .iter()
            .map(crate::casefile::CasePane::capture)
            .collect();
        let annotations = self
            .strokes
            .iter()
            .map(|stroke| crate::casefile::CaseStroke {
                points: stroke.points.clone(),
                rgba: stroke.color.to_srgba_unmultiplied(),
                width: stroke.width,
            })
            .collect();
        crate::casefile::CaseManifest::new(
            name,
            workspace,
            panes,
            annotations,
            self.settings.bookmarks.clone(),
        )
    }

    pub(super) fn export_case(&mut self) {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%MZ");
        let result = self.current_case().and_then(|manifest| manifest.to_json());
        match result {
            Ok(json) => match crate::dialog::save_bytes(
                &format!("hookecho-case-{stamp}.json"),
                "json",
                json.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => {
                    self.toast(ToastKind::Success, format!("Case saved to {where_}"))
                }
                crate::dialog::Saved::Failed(error) => {
                    self.toast(ToastKind::Error, format!("Case export failed: {error}"))
                }
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, format!("Case export failed: {error}")),
        }
    }

    pub(super) fn export_annotations(&mut self) {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%MZ");
        match annotations_geojson(&self.strokes) {
            Ok(json) => match crate::dialog::save_bytes(
                &format!("hookecho-annotations-{stamp}.geojson"),
                "geojson",
                json.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => self.toast(
                    ToastKind::Success,
                    format!("Annotations exported to {where_}"),
                ),
                crate::dialog::Saved::Failed(error) => self.toast(ToastKind::Error, error),
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, error.to_string()),
        }
    }

    pub(super) fn export_routes(&mut self) {
        match routes_geojson(&self.routes) {
            Ok(json) => match crate::dialog::save_bytes(
                "hookecho-routes.geojson",
                "geojson",
                json.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => {
                    self.toast(ToastKind::Success, format!("Routes exported to {where_}"))
                }
                crate::dialog::Saved::Failed(error) => self.toast(ToastKind::Error, error),
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, error.to_string()),
        }
    }

    pub(super) fn export_alerts_in_view(&mut self, bounds: (f64, f64, f64, f64)) {
        match alerts_geojson(self.active_alert_features(), bounds) {
            Ok(json) => match crate::dialog::save_bytes(
                "hookecho-alerts.geojson",
                "geojson",
                json.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => {
                    self.toast(ToastKind::Success, format!("Alerts exported to {where_}"))
                }
                crate::dialog::Saved::Failed(error) => self.toast(ToastKind::Error, error),
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, error.to_string()),
        }
    }

    pub(super) fn export_case_report(&mut self) {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%MZ");
        let result = self.current_case().and_then(|manifest| manifest.to_markdown());
        match result {
            Ok(report) => match crate::dialog::save_bytes(
                &format!("hookecho-case-report-{stamp}.md"),
                "md",
                report.as_bytes(),
            ) {
                crate::dialog::Saved::Where(where_) => {
                    self.toast(ToastKind::Success, format!("Case report saved to {where_}"))
                }
                crate::dialog::Saved::Failed(error) => {
                    self.toast(ToastKind::Error, format!("Case report failed: {error}"))
                }
                crate::dialog::Saved::Cancelled => {}
            },
            Err(error) => self.toast(ToastKind::Error, format!("Case report failed: {error}")),
        }
    }

    pub(super) fn capture_recovery_snapshot(&mut self) -> RecoverySnapshot {
        RecoverySnapshot {
            version: 1,
            session: ModeSession {
                workspace: self.capture_workspace(),
                panes: self.views.iter().map(PaneSession::capture).collect(),
                inspector: self.analyst_inspector_open,
            },
            analyst: self.analyst_open,
            playing: self.views.iter().map(|v| v.timeline.playing).collect(),
            speed: self.views.iter().map(|v| v.timeline.speed).collect(),
            loop_enabled: self.views.iter().map(|v| v.timeline.loop_enabled).collect(),
            scene: Some(Box::new(self.capture_scene_state())),
        }
    }

    pub(super) fn record_interaction(&mut self, kind: &'static str) {
        let view = &self.views[self.active];
        let station = view.site.as_deref().filter(|site| wxdata::sites::site_by_id(site).is_some());
        if self.interaction_history.len() == 64 { self.interaction_history.pop_front(); }
        self.interaction_history.push_back(serde_json::json!({
            "at": Utc::now(), "action": kind, "pane": self.active,
            "pane_count": self.views.len(), "station": station,
            "moment": view.moment, "playing": view.timeline.playing,
            "requested_time": view.timeline.selected_time(),
        }));
    }

    pub(super) fn push_undo(&mut self, entry: UndoEntry) -> bool {
        if self.undo_suspended { return false; }
        let size = serde_json::to_vec(&entry).map_or(usize::MAX, |bytes| bytes.len());
        const CAP: usize = 2 * 1024 * 1024;
        if size > CAP { return false; }
        while self.undo_history.len() >= 16 || self.undo_history.iter().map(|(_, size)| size).sum::<usize>() + size > CAP {
            self.undo_history.pop_front();
        }
        self.undo_history.push_back((entry, size));
        true
    }

    pub(super) fn remember_layout(&mut self) {
        if self.undo_suspended { return; }
        let entry = UndoEntry::Layout {
            snapshot: self.capture_recovery_snapshot(),
            active_workspace: self.active_workspace.clone(),
            case: None,
        };
        if !self.push_undo(entry) {
            self.toast(ToastKind::Info, "This layout is too large for Undo");
        }
    }

    pub(super) fn undo_workspace_action(&mut self, ctx: &egui::Context) {
        let Some((entry, _)) = self.undo_history.pop_back() else {
            self.toast(ToastKind::Info, "No workspace action to undo"); return;
        };
        self.undo_suspended = true;
        match entry {
            UndoEntry::Layout { snapshot, active_workspace, case } => {
                self.restore_mode_session(snapshot.session, ctx);
                if let Some(scene) = snapshot.scene {
                    self.restore_scene_state(*scene);
                    self.fetch_overlays(ctx);
                }
                self.analyst_open = snapshot.analyst;
                self.active_workspace = active_workspace;
                for (i, view) in self.views.iter_mut().enumerate() {
                    view.timeline.playing = snapshot.playing[i];
                    view.timeline.speed = snapshot.speed[i];
                    view.timeline.loop_enabled = snapshot.loop_enabled[i];
                }
                if let Some(case) = case {
                    self.strokes = case.strokes;
                    self.draw_undo = case.draw_undo;
                    self.draw_redo = case.draw_redo;
                    self.draw_gesture_active = false;
                    self.settings.bookmarks.retain(|bookmark| !case.added_bookmarks.contains(bookmark));
                    self.radar_session = case.radar_session;
                    self.analyst_session = case.analyst_session;
                    self.workspace_return_session = case.return_workspace;
                    for (view, archive) in self.views.iter_mut().zip(case.archives) {
                        if let Some(archive) = archive {
                            archive.restore(&mut view.timeline);
                        }
                    }
                }
            }
            UndoEntry::Marker { marker, index } => {
                crate::settings::restore_deleted_marker(&mut self.settings.markers, index, marker);
            }
        }
        self.undo_suspended = false;
        self.record_interaction("undo_workspace_action");
        self.toast(ToastKind::Success, "Workspace action undone");
    }

    /// Explicit edits enqueue immediately on native; browser writes stay on the one-second tick.
    pub(super) fn request_settings_save(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let previous = self.queued_settings.as_deref().unwrap_or(&self.saved);
            if &self.settings == previous { return; }
            if self.settings.palettes != previous.palettes || self.settings.web_files != previous.web_files {
                self.palettes.reload(&self.settings.palette_paths());
            }
            let snapshot = Arc::new(self.settings.clone());
            self.persistence.submit(crate::persistence::Snapshot::Settings(snapshot.clone()));
            self.queued_settings = Some(snapshot);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn save_browser_settings(&mut self, ctx: &egui::Context) -> Result<bool, String> {
        if let Some(pending) = self.browser_gis_pending.take() {
            match pending.try_recv() {
                Ok(result) => self.settings.install_browser_gis(result?),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.browser_gis_pending = Some(pending);
                    return Ok(false);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err("Browser GIS save was interrupted".into());
                }
            }
        }
        let sources: std::collections::BTreeMap<_, _> = self.settings.pending_browser_gis()
            .map(|(name, content)| (name.clone(), content.clone())).collect();
        if !sources.is_empty() {
            let (send, pending) = std::sync::mpsc::sync_channel(1);
            self.browser_gis_pending = Some(pending);
            let ctx = ctx.clone();
            self.spawner.spawn(async move {
                let result = crate::webcache::write_gis_sources(sources).await
                    .map_err(|error| error.to_string());
                let _ = send.send(result);
                ctx.request_repaint();
            });
            return Ok(false);
        }
        self.settings.save_checked()?;
        Ok(true)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn drain_persistence(&mut self) {
        while let Some((snapshot, result)) = self.persistence.completed() {
            match snapshot {
                crate::persistence::Snapshot::Settings(settings) => {
                    if self.queued_settings.as_ref().is_some_and(|queued| Arc::ptr_eq(queued, &settings)) {
                        self.queued_settings = None;
                    }
                    match result {
                        Ok(()) => {
                            // The service reads the committed file. Refresh only after the
                            // new places are durable, including edits outside the Places sheet.
                            #[cfg(target_os = "android")]
                            if settings.markers != self.saved.markers
                                || settings.alert_polygons != self.saved.alert_polygons
                            {
                                crate::platform::refresh_watch_areas();
                            }
                            self.saved = (*settings).clone();
                            self.settings_save_error = None;
                        }
                        Err(error) => {
                            if self.settings_save_error.as_ref() != Some(&error) {
                                self.toast(ToastKind::Error, format!("Settings were not saved — {error}"));
                                self.settings_save_error = Some(error);
                            }
                        }
                    }
                }
                crate::persistence::Snapshot::Recovery(json) => {
                    if self.queued_recovery.as_ref().is_some_and(|queued| Arc::ptr_eq(queued, &json)) {
                        self.queued_recovery = None;
                    }
                    if result.is_ok() { self.recovery_json = Some((*json).clone()); }
                }
            }
        }
    }

    pub(super) fn checkpoint_recovery(&mut self) {
        if self.comparing_forecast() { return; }
        if self.embed || (!LIGHTWEIGHT_VIEWER && !self.settings.setup_done) { return; }
        let snapshot = self.capture_recovery_snapshot();
        if let Ok(json) = serde_json::to_string(&snapshot) {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let previous = self.queued_recovery.as_deref().or(self.recovery_json.as_ref());
                if previous != Some(&json) {
                    let snapshot = Arc::new(json);
                    self.persistence.submit(crate::persistence::Snapshot::Recovery(snapshot.clone()));
                    self.queued_recovery = Some(snapshot);
                }
            }
            #[cfg(target_arch = "wasm32")]
            if self.recovery_json.as_ref() != Some(&json) {
                match crate::recovery::save(&json) {
                    Ok(()) => self.recovery_json = Some(json),
                    Err(error) => log::warn!("recovery checkpoint: {error}"),
                }
            }
        }
    }

    /// Restore a saved arrangement. Panes come back empty of data and fill through the normal
    /// poll, exactly as a freshly split pane does.
    pub(super) fn capture_mode_session(&mut self) -> ModeSession {
        let mut workspace = self.capture_workspace();
        workspace.chrome = None;
        ModeSession {
            workspace,
            panes: self.views.iter().map(PaneSession::capture).collect(),
            inspector: self.analyst_inspector_open,
        }
    }

    pub(super) fn restore_mode_session(&mut self, session: ModeSession, ctx: &egui::Context) {
        self.apply_workspace_raw(&session.workspace, ctx);
        for (i, view) in self.views.iter_mut().enumerate() {
            if let Some(&pane) = session.panes.get(i) {
                pane.restore(view);
            }
        }
        self.analyst_inspector_open = session.inspector;
    }

    pub(super) fn switch_mode(&mut self, target: ViewMode, ctx: &egui::Context) {
        let current = ViewMode::for_layout(self.analyst_open, self.views.len());
        if current == target { return; }
        let outgoing = self.capture_mode_session();
        match current {
            ViewMode::Radar => self.radar_session = Some(outgoing),
            ViewMode::Analyst => self.analyst_session = Some(outgoing),
        }
        let incoming = match target {
            ViewMode::Radar => self.radar_session.take(),
            ViewMode::Analyst => self.analyst_session.take(),
        };
        if let Some(session) = incoming {
            self.restore_mode_session(session, ctx);
        }
        // Radar is always a single map, including sessions captured by older comparison paths.
        if target == ViewMode::Radar { self.set_pane_count(1); }
        self.analyst_open = target == ViewMode::Analyst;
        self.panel_section = PanelSection::Radar;
        self.show_alert_panel = false;
        self.panel_open = false;
        ctx.data_mut(|data| data.remove::<Option<&'static str>>(egui::Id::new("panel_settings_page")));
    }

    pub(super) fn worldwide_view(&self) -> bool {
        let view = &self.views[self.active];
        !view.show_radar && (view.basemap.worldwide_radar()
            || view.basemap == crate::tiles::BasemapStyle::ImergRate)
    }

    pub(super) fn discover_worldwide_providers(&self, ctx: &egui::Context) {
        let http = self.http.clone();
        let ctx = ctx.clone();
        self.spawner.spawn(async move {
            crate::world_tiles::discover_providers(&http).await;
            ctx.request_repaint();
        });
    }

    pub(super) fn open_worldwide_radar(&mut self, ctx: &egui::Context) {
        self.discover_worldwide_providers(ctx);
        let camera = self.views[self.active].camera;
        let (lon, lat) = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
        if self.workspace_return_session.is_none() {
            self.workspace_return_session = Some(self.capture_mode_session());
        }
        self.switch_mode(ViewMode::Radar, ctx);
        self.views[self.active].camera = camera;
        self.select_worldwide_source(crate::tiles::BasemapStyle::worldwide_for_location(lon, lat));
        self.active_workspace = Some("Worldwide radar".into());
        ctx.data_mut(|data| data.insert_temp(egui::Id::new(("worldwide_auto_source", self.active)), true));
        self.panel_open = false;
        self.drawer.show_search();
    }

    pub(super) fn select_worldwide_source(&mut self, style: crate::tiles::BasemapStyle) {
        configure_composite_view(&mut self.views[self.active], style);
        self.tool = MapTool::Interrogate;
        self.set_basemap(style);
    }

    pub(super) fn return_to_radar(&mut self, ctx: &egui::Context) {
        if self.worldwide_view() && self.workspace_return_session.is_none() {
            let camera = self.views[self.active].camera;
            let (lon, lat) = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
            let Some(site) = crate::geo::nearest_site_id(lon, lat) else {
                self.toast(ToastKind::Info, "No nearby native radar. Choose a station from the site selector, or keep worldwide imagery.");
                return;
            };
            self.set_basemap(self.settings.colorway.basemap());
            let view = &mut self.views[self.active];
            view.site = Some(site);
            view.show_radar = true;
            view.camera_placed = true;
        }
        clear_worldwide_auto_source(ctx, self.active);
        self.switch_mode(ViewMode::Radar, ctx);
        if let Some(session) = self.workspace_return_session.take() {
            self.restore_mode_session(session, ctx);
            self.set_pane_count(1);
            self.analyst_open = false;
        }
        self.active_workspace = None;
        self.panel_open = false;
        // Returning from imagery must not leave it as the next launch's saved basemap.
        let style = self.views[self.active].basemap;
        self.set_basemap(style);
    }

    pub(super) fn apply_workspace(&mut self, ws: &crate::workspace::Workspace, ctx: &egui::Context) {
        if ws.panes.is_empty() { return; }
        let regional = (ws.name == "National overview").then(|| {
            let mut ws = ws.clone();
            ws.regionalize_overview(self.views[self.active].camera);
            ws
        });
        let ws = regional.as_ref().unwrap_or(ws);
        self.remember_layout();
        self.record_interaction("apply_workspace");
        let suspended = self.undo_suspended;
        self.undo_suspended = true;
        if self.workspace_return_session.is_none() {
            self.workspace_return_session = Some(self.capture_mode_session());
        }
        let mode = if ws.panes.len() > 1 || ws.chrome.as_ref().is_some_and(|c| c.analyst_open) {
            ViewMode::Analyst
        } else { ViewMode::Radar };
        self.switch_mode(mode, ctx);
        self.apply_workspace_raw(ws, ctx);
        // Workspaces and scene links name their sources explicitly, including in other panes.
        for pane in 0..self.views.len() {
            clear_worldwide_auto_source(ctx, pane);
        }
        self.analyst_open = mode == ViewMode::Analyst;
        self.active_workspace = Some(ws.name.clone());
        self.undo_suspended = suspended;
        if self.views[self.active].basemap.weather_product_kind().is_some() {
            self.set_basemap(self.views[self.active].basemap);
        }
    }

    pub(super) fn apply_workspace_raw(&mut self, ws: &crate::workspace::Workspace, ctx: &egui::Context) {
        if ws.panes.is_empty() {
            return;
        }
        self.analysis_focus = false;
        self.analysis_pin = None;
        self.analysis_pick = false;
        let current_site = self.views[self.active]
            .site
            .as_deref()
            .filter(|site| wxdata::sites::site_by_id(site).is_some());
        let default_site = if wxdata::sites::site_by_id(&self.settings.default_site).is_some() {
            &self.settings.default_site
        } else {
            "KTLX"
        };
        let adopted = ws.adopted_site(current_site, default_site);
        let suspended = self.undo_suspended;
        self.undo_suspended = true;
        self.set_pane_count(ws.panes.len());
        self.undo_suspended = suspended;
        for (v, snap) in self.views.iter_mut().zip(&ws.panes) {
            snap.apply(v);
            if v.site.is_none() {
                if let Some(site) = &adopted {
                    v.site = Some(site.clone());
                    // The starter's camera is a placeholder over the plains; let the site
                    // recenter this pane the way a fresh one does.
                    v.camera_placed = false;
                }
            }
        }
        self.active = ws.active.min(self.views.len() - 1);
        self.link_cameras = ws.link_cameras;
        self.link_times = ws.link_times;
        // Overlay names this build doesn't know are skipped, same as the settings restore.
        for t in OverlayToggle::ALL {
            // Layers owns tropical requests and cancellation in the lightweight viewer.
            if t.session_only() || (LIGHTWEIGHT_VIEWER && t == OverlayToggle::Tropical) {
                continue;
            }
            *self.overlay_flag(t) = if LIGHTWEIGHT_VIEWER {
                t.visible_in_lightweight()
            } else {
                t.enabled(ws.overlays_on.iter().any(|s| *s == t.slug()))
            };
        }
        // A site-less layout needs the site picker visible or there is no way to attach radar.
        // This also repairs starter workspaces saved before RadarSites was part of their overlays.
        if ws.panes.iter().any(|pane| pane.site.is_none()) {
            self.show_radar_sites = true;
        }
        // Same rule for the national field layers: an unknown slug is a layer this build
        // doesn't have, which is a thing to skip rather than an error.
        for (v, snap) in self.views.iter_mut().zip(&ws.panes) {
            // A pane snapshot written before per-pane layers existed carries `None`, and falls
            // back to the workspace-wide list so an old file still restores what it meant. An
            // empty list is a pane that had its layers off, which is a decision, not a gap.
            let list = snap.fields_on.as_ref().unwrap_or(&ws.fields_on);
            v.fields_on = list
                .iter()
                .filter_map(|id| crate::render::FieldLayer::from_stable_id(id))
                .collect();
        }
        if let Some(c) = &ws.chrome {
            self.apply_chrome(c, ctx);
        }
        self.rebuild_overlays();
        self.pane_shown.clear();
    }
}
