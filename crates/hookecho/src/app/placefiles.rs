use super::*;

/// Blit one icon-sheet cell centered on its hot spot, rotated `angle_deg` clockwise.
/// A raw 4-vertex mesh because `Painter::image` can't rotate.
#[allow(clippy::too_many_arguments)] // a params struct for one call site buys nothing
pub(super) fn draw_sprite(
    painter: &egui::Painter,
    tex: egui::TextureId,
    uv: egui::Rect,
    at: egui::Pos2,
    size: egui::Vec2,
    hot: egui::Vec2,
    angle_deg: f32,
    tint: egui::Color32,
) {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    // Corner offsets relative to the hot spot, then rotated about it.
    let corner = |dx: f32, dy: f32| {
        let (x, y) = (dx - hot.x, dy - hot.y);
        at + egui::vec2(x * cos - y * sin, x * sin + y * cos)
    };
    let mut mesh = egui::Mesh::with_texture(tex);
    for (dx, dy, u, v) in [
        (0.0, 0.0, uv.left(), uv.top()),
        (size.x, 0.0, uv.right(), uv.top()),
        (size.x, size.y, uv.right(), uv.bottom()),
        (0.0, size.y, uv.left(), uv.bottom()),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: corner(dx, dy),
            uv: egui::pos2(u, v),
            color: tint,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Where a placefile's icon sheet is kept between runs, if this platform has a disk.
///
/// Named by a hash of the URL: sheets come from arbitrary hosts and their paths are not safe to
/// use as filenames.
pub(super) fn icon_sheet_cache_path(url: &str) -> Option<std::path::PathBuf> {
    Some(crate::paths::cache_dir()?.join("pficons").join(icon_sheet_cache_name(url)))
}

pub(super) fn icon_sheet_cache_name(url: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Download and decode a placefile icon sheet (PNG/GIF) into an egui image.
pub(super) async fn fetch_icon_sheet(http: &reqwest::Client, url: &str, max_side: usize, sprite: bool) -> anyhow::Result<egui::ColorImage> {
    let cached = icon_sheet_cache_path(url);
    let hit = cached.as_ref()
        .and_then(|path| crate::image_load::read(path).ok())
        .and_then(|bytes| crate::image_load::decode(&bytes).ok());
    let image = match hit {
        Some(image) => image,
        None => {
            let bytes = crate::image_load::fetch(http, url).await?;
            let image = crate::image_load::decode(&bytes)?;
            if let Some(path) = &cached {
                if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
                let _ = std::fs::write(path, &bytes);
            }
            image
        }
    };
    crate::image_load::color(image, max_side, sprite)
}

impl HookEchoApp {
    /// Reconcile loaded placefiles with `settings.placefiles`: fetch new/enabled URLs, drop
    /// removed ones, mirror the enabled flag, and refetch on each file's `RefreshSeconds`.
    pub(super) fn sync_placefiles(&mut self, ctx: &egui::Context) {
        // Plugins ride the same pipeline as placefiles — they produce the same format — keyed by
        // a synthetic `plugin:<name>` instead of a URL.
        let plugin_keys: Vec<(String, bool)> = self
            .settings
            .plugins
            .iter()
            .map(|p| (format!("plugin:{}", p.name), p.enabled))
            .collect();
        // Drop entries no longer configured.
        let before = self.placefiles.len();
        self.placefiles.retain(|lp| {
            self.settings.placefiles.iter().any(|c| c.url == lp.url)
                || plugin_keys.iter().any(|(k, _)| *k == lp.url)
        });
        let mut changed = self.placefiles.len() != before;
        for (key, enabled) in &plugin_keys {
            match self.placefiles.iter_mut().find(|lp| lp.url == *key) {
                Some(lp) => {
                    if lp.enabled != *enabled {
                        lp.enabled = *enabled;
                        changed = true;
                    }
                }
                None => {
                    changed = true;
                    self.placefiles.push(LoadedPlacefile {
                        url: key.clone(),
                        enabled: *enabled,
                        pf: Default::default(),
                        last_fetch: None,
                        loaded: false,
                        error: None,
                        attributes: Vec::new(),
                    });
                }
            }
        }
        for cfg in &self.settings.placefiles {
            match self.placefiles.iter_mut().find(|lp| lp.url == cfg.url) {
                Some(lp) => {
                    if lp.enabled != cfg.enabled {
                        lp.enabled = cfg.enabled;
                        changed = true;
                    }
                }
                None => {
                    changed = true;
                    let imported = cfg
                        .url
                        .strip_prefix("gis:")
                        .map(|name| {
                            let text = self.settings.stored_web_file(&cfg.url)
                                .ok_or_else(|| anyhow::anyhow!("GIS source unavailable; import the file again"))?;
                            stored_gis(name, text, Some(cfg))
                        });
                    self.placefiles.push(LoadedPlacefile {
                        url: cfg.url.clone(),
                        enabled: cfg.enabled,
                        pf: imported
                            .as_ref()
                            .and_then(|result| result.as_ref().ok())
                            .map(|(file, _)| file.clone())
                            .unwrap_or_default(),
                        last_fetch: imported.as_ref().map(|_| Instant::now()),
                        loaded: imported.as_ref().is_some_and(Result::is_ok),
                        attributes: imported
                            .as_ref()
                            .and_then(|result| result.as_ref().ok())
                            .map_or_else(Vec::new, |(_, fields)| fields.clone()),
                        error: imported.and_then(Result::err).map(|error| error.to_string()),
                    });
                }
            }
        }
        // Fetch never-loaded and refresh stale (min 15s cadence).
        let mut to_fetch = Vec::new();
        for lp in &self.placefiles {
            if !lp.enabled || lp.url.starts_with("gis:") {
                continue;
            }
            // A plugin's cadence is the user's setting, not the placefile's own RefreshSeconds:
            // a plugin sampling something live should be asked again on a schedule they control.
            let plugin_secs = self
                .settings
                .plugins
                .iter()
                .find(|p| lp.url == format!("plugin:{}", p.name))
                .map(|p| p.refresh_secs);
            let stale = match (lp.last_fetch, plugin_secs) {
                (None, _) => true,
                // A failed plugin retries on its cadence rather than every frame.
                (Some(t), Some(secs)) => t.elapsed().as_secs() >= secs.max(5) as u64,
                (Some(t), None) => {
                    lp.loaded
                        && lp.pf.refresh_secs > 0
                        && t.elapsed().as_secs() >= lp.pf.refresh_secs.max(15) as u64
                }
            };
            if stale {
                to_fetch.push(lp.url.clone());
            }
        }
        for url in to_fetch {
            if let Some(lp) = self.placefiles.iter_mut().find(|lp| lp.url == url) {
                lp.last_fetch = Some(Instant::now());
            }
            let source = match self
                .settings
                .plugins
                .iter()
                .find(|p| url == format!("plugin:{}", p.name))
            {
                #[cfg(not(target_arch = "wasm32"))]
                Some(p) => OverlaySource::Plugin(
                    url.clone(),
                    p.command.clone(),
                    p.args.clone(),
                    p.manifest.clone(),
                    self.plugin_context(),
                ),
                #[cfg(target_arch = "wasm32")]
                Some(_) => OverlaySource::Placefile(url),
                None => OverlaySource::Placefile(url),
            };
            self.spawn_overlay(ctx, source);
        }
        if changed { self.invalidate_placefiles(); }
    }

    /// What the active pane is showing, for a plugin to answer about. Archive-aware: scrubbing
    /// back gives the plugin the historic instant, not now.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_context(&self) -> crate::plugins::Context {
        let v = &self.views[self.active];
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        crate::plugins::Context {
            site: v.site.clone().unwrap_or_default(),
            bbox: (min_lon, min_lat, max_lon, max_lat),
            time: v
                .timeline
                .current()
                .and_then(|id| id.date_time())
                .unwrap_or_else(chrono::Utc::now),
            product: v.moment.short_name().to_string(),
        }
    }

    /// Approximate map view range in nautical miles (viewport height), for placefile thresholds.
    /// `// ponytail: coarse mercator estimate; fine for zoom-gating, not for measuring.`
    fn view_range_nmi(&self) -> f32 {
        let cam = &self.views[self.active].camera;
        let world_h = self.last_viewport.1 as f64 * cam.world_per_pixel();
        let s = (cam.center.1 * 2.0 - 1.0) * std::f64::consts::PI;
        let coslat = (1.0 / s.cosh()).max(0.05); // cos(lat) = sech(mercator y)
        (world_h * 40075.017 * coslat / 1.852) as f32
    }

    /// Saved GIS layers shadow the corresponding live layers while the saved replay is selected.
    fn placefile_sources(&self) -> impl Iterator<Item = (&wxdata::placefile::Placefile, f32)> {
        let replay: &[ReplayPlacefile] = &[];
        #[cfg(target_arch = "wasm32")]
        let replay = self.replay_placefiles.as_ref().map_or(replay, |set| set.layers.as_slice());

        let configured = configured_placefiles(&self.settings.placefiles, &self.placefiles, replay);
        let plugins = self.settings.plugins.iter().filter_map(|plugin| {
            let key = format!("plugin:{}", plugin.name);
            let loaded = self.placefiles.iter().find(|layer| layer.url == key && layer.enabled)?;
            Some((&loaded.pf, 1.0))
        });
        configured.chain(plugins)
    }

    pub(super) fn visible_placefile_iter(
        &self, view: PlacefileView,
    ) -> impl Iterator<Item = (&wxdata::placefile::PlaceItem, f32, &wxdata::placefile::Placefile)> {
        self.placefile_sources().flat_map(move |(file, opacity)| {
            file.items.iter().filter(move |item| view.shows(item))
                .map(move |item| (item, opacity, file))
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn sync_replay_placefiles(&mut self) {
        let view = &self.views[self.active];
        let replay = view.timeline.offline_replay.as_ref().filter(|pack| {
            !view.timeline.following
                && view.site.as_deref() == Some(pack.site.as_str())
                && view.timeline.frames_key.as_ref().is_some_and(|(site, day)| {
                    *site == pack.site && *day == view.timeline.date
                })
                && view.timeline.seek_target.is_none()
        });
        let previous = self.replay_placefiles.as_ref().map(|set| &set.pack);
        let unchanged = match (replay, previous) {
            (Some(replay), Some(previous)) => Arc::ptr_eq(replay, previous),
            (None, None) => true,
            _ => false,
        };
        if unchanged { return; }
        self.replay_placefiles = replay.map(|pack| {
            let layers = pack.placefiles.iter().filter_map(|config| {
                let name = config.url.strip_prefix("gis:")?;
                let text = pack.overlays.get(&config.url)?;
                match stored_gis(name, text, Some(config)) {
                    Ok((file, _)) => Some(ReplayPlacefile { config: config.clone(), file }),
                    Err(error) => {
                        log::warn!("Saved GIS overlay {name} could not be opened: {error}");
                        None
                    }
                }
            }).collect();
            ReplayPlacefiles { pack: Arc::clone(pack), layers }
        });
        self.invalidate_placefiles();
    }

    fn placefile_clock(&self) -> Option<DateTime<Utc>> {
        let view = &self.views[self.active];
        view.timeline.selected_time().or_else(|| view.displayed_time())
    }

    pub(super) fn invalidate_placefiles(&mut self) {
        self.placefile_gates = None;
        self.placefile_label_cache = None;
        self.overlay_gen = self.overlay_gen.wrapping_add(1);
    }

    pub(super) fn placefile_view(&mut self, ctx: &egui::Context) -> PlacefileView {
        let clock = self.placefile_clock();
        let range = self.view_range_nmi();
        #[cfg(target_arch = "wasm32")]
        self.sync_replay_placefiles();
        if self.placefile_gates.is_none() {
            self.placefile_gates = Some(PlacefileGates::new(
                self.placefile_sources().flat_map(|(file, _)| &file.items),
            ));
        }
        let gates = self.placefile_gates.as_ref().unwrap();
        let view = gates.view(clock.unwrap_or_else(Utc::now), range);
        if clock.is_none() {
            if let Some(next) = gates.times.get(view.bucket[0]) {
                if let Ok(wait) = (*next - view.now).to_std() { ctx.request_repaint_after(wait); }
            }
        }
        view
    }

    pub(super) fn placefile_labels_cached(&mut self, view: PlacefileView) -> std::sync::Arc<[PlaceLabel]> {
        let key = view.bucket;
        if self
            .placefile_label_cache
            .as_ref()
            .is_none_or(|(k, _)| *k != key)
        {
            let labels: std::sync::Arc<[PlaceLabel]> = self.placefile_labels(view).into();
            self.placefile_label_cache = Some((key, labels));
        }
        self.placefile_label_cache
            .as_ref()
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| Vec::new().into())
    }

    /// Owned labels/markers for the visible placefile items (drawn by the egui painter).
    /// Icons resolve their sheet cell here, so the painter just blits a quad.
    pub(super) fn placefile_labels(&self, view: PlacefileView) -> Vec<PlaceLabel> {
        crate::prof_scope!("placefile_labels");
        use wxdata::placefile::PlaceKind;
        self.visible_placefile_iter(view)
            .filter_map(|(it, opacity, placefile)| {
                let fade = |c: [u8; 4]| rgba32(c).gamma_multiply(opacity);
                Some(match &it.kind {
                    PlaceKind::Text {
                        color,
                        pos,
                        text,
                        hover,
                    } => PlaceLabel {
                        color: fade(*color),
                        pos: *pos,
                        anchor: it.anchor,
                        hover: hover.clone(),
                        kind: PlaceLabelKind::Text(text.clone()),
                    },
                    PlaceKind::Icon {
                        color,
                        pos,
                        angle,
                        sheet,
                        hover,
                    } => PlaceLabel {
                        color: fade(*color),
                        pos: *pos,
                        anchor: it.anchor,
                        hover: hover.clone(),
                        kind: self
                            .sprite_for(placefile, *sheet, *angle)
                            .unwrap_or(PlaceLabelKind::Marker),
                    },
                    _ => return None,
                })
            })
            .collect()
    }

    /// Resolve an icon's `(file, index)` against the placefile's sheets and the loaded textures.
    /// `None` whenever anything is missing — the caller falls back to a plain marker.
    fn sprite_for(
        &self,
        placefile: &wxdata::placefile::Placefile,
        sheet: Option<(u32, u32)>,
        angle: f32,
    ) -> Option<PlaceLabelKind> {
        let (file, index) = sheet?;
        let sh = placefile.icon_files.get(&file)?;
        let tex = self.pf_icon_tex.get(&sh.url)?.as_ref()?;
        let [tw, th] = tex.size();
        let (cols, rows) = (
            (tw as u32 / sh.icon_w).max(1),
            (th as u32 / sh.icon_h).max(1),
        );
        // Icon numbering is 1-based, left to right then top to bottom.
        let i = index.saturating_sub(1);
        if i >= cols * rows {
            return None;
        }
        let (cx, cy) = (i % cols, i / cols);
        let (u0, v0) = (cx * sh.icon_w, cy * sh.icon_h);
        let uv = egui::Rect::from_min_max(
            egui::pos2(u0 as f32 / tw as f32, v0 as f32 / th as f32),
            egui::pos2(
                (u0 + sh.icon_w) as f32 / tw as f32,
                (v0 + sh.icon_h) as f32 / th as f32,
            ),
        );
        Some(PlaceLabelKind::Sprite {
            tex: tex.id(),
            uv,
            size: egui::vec2(sh.icon_w as f32, sh.icon_h as f32),
            hot: egui::vec2(sh.hot_x as f32, sh.hot_y as f32),
            angle,
        })
    }

    /// Upload decoded images and fetch missing icon sheets referenced by enabled placefiles.
    pub(super) fn sync_pf_icons(&mut self, ctx: &egui::Context) {
        while let Ok((target, image)) = self.pf_icon_rx.try_recv() {
            match target {
                ImageTarget::Placefile(url) => {
                    let tex = ctx.load_texture(format!("pficon:{url}"), image, egui::TextureOptions::LINEAR);
                    self.pf_icon_tex.insert(url, Some(tex));
                    self.placefile_label_cache = None;
                }
                ImageTarget::Detail(request) => {
                    if let Some(photo) = self.detail.as_mut().and_then(|detail| detail.image.as_mut()) {
                        photo.receive(ctx, request, image);
                    }
                }
                ImageTarget::Webcam(request, captured_at) => {
                    if let Some(photo) = self.detail.as_mut().and_then(|detail| detail.image.as_mut()) {
                        if photo.request == request && !photo.captured_at.zip(captured_at).is_some_and(|(old, new)| new < old) {
                            photo.captured_at = captured_at;
                            photo.receive(ctx, request, image);
                        }
                    }
                }
            }
        }
        let wanted: Vec<String> = self
            .placefiles
            .iter()
            .filter(|lp| lp.enabled)
            .flat_map(|lp| lp.pf.icon_files.values().map(|s| s.url.clone()))
            .filter(|u| !self.pf_icon_tex.contains_key(u))
            .collect();
        for url in wanted {
            // Insert the negative entry first: it doubles as the in-flight guard.
            self.pf_icon_tex.insert(url.clone(), None);
            let http = self.http.clone();
            let tx = self.pf_icon_tx.clone();
            let ctx2 = ctx.clone();
            self.spawner.spawn(async move {
                match fetch_icon_sheet(&http, &url, ctx2.input(|i| i.max_texture_side), true).await {
                    Ok(image) => {
                        let _ = tx.send((ImageTarget::Placefile(url), image));
                        ctx2.request_repaint();
                    }
                    Err(e) => note_feed_error("Placefile icons", format!("{url}: {e}")),
                }
            });
        }
    }
}
