use super::*;

impl HookEchoApp {
    /// Save the active timeline's archived frames into an offline pack.
    ///
    /// A transient live-chunk slot is not a completed downloadable archive object.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn save_offline_pack(&mut self, ctx: &egui::Context) {
        let tl = &self.views[self.active].timeline;
        let ids = tl.frames.iter().take(tl.playhead + 1)
            .filter(|id| !id.name().ends_with("_LIVE")).cloned().collect();
        self.save_selected_scans(ctx, ids);
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn save_selected_scans(&mut self, ctx: &egui::Context, ids: Vec<Identifier>) {
        let Some(guard) = crate::webcache::begin_save() else { return };
        self.sync_replay_placefiles();
        let view = &self.views[self.active];
        let site = view.site.clone().unwrap_or_default();
        let date = ids.last().and_then(Identifier::date_time)
            .map_or(view.timeline.date, |t| t.date_naive()).format("%Y-%m-%d").to_string();
        let current_satellite: Vec<String> = self.views[self.active]
            .fields_on
            .iter()
            .filter_map(|layer| self.fields.get(layer))
            .filter_map(|state| state.metadata.as_ref())
            .flat_map(|(_, stamp)| stamp.source_identity.split(" + "))
            .filter(|key| key.contains("ABI-L2-"))
            .map(str::to_string)
            .collect();
        let current_mrms: Vec<String> = self.views[self.active]
            .fields_on
            .iter()
            .filter(|layer| layer.descriptor().is_some_and(|d| d.family == wxdata::field::FieldFamily::Mrms))
            .filter_map(|layer| self.fields.get(layer)?.metadata.as_ref())
            .map(|(_, stamp)| stamp.source_identity.clone())
            .collect();
        let mut placefiles: Vec<_> = self
            .settings
            .placefiles
            .iter()
            .filter(|config| self.settings.stored_web_file(&config.url).is_some())
            .cloned()
            .collect();
        let mut overlays: std::collections::BTreeMap<_, _> = placefiles
            .iter()
            .filter_map(|config| {
                self.settings
                    .stored_web_file(&config.url)
                    .map(|text| (config.url.clone(), text.to_owned()))
            })
            .collect();
        if let Some(replay) = &self.replay_placefiles {
            for layer in &replay.layers {
                let config = &layer.config;
                if let Some(text) = replay.pack.overlays.get(&config.url) {
                    overlays.insert(config.url.clone(), text.clone());
                    placefiles.retain(|live| live.url != config.url);
                    placefiles.push(config.clone());
                }
            }
        }
        let mut satellite_bands = std::collections::BTreeSet::new();
        for layer in &self.views[self.active].fields_on {
            match layer {
                crate::render::FieldLayer::GoesVisible => {
                    satellite_bands.insert(2);
                }
                crate::render::FieldLayer::GoesWaterVapor => {
                    satellite_bands.insert(8);
                }
                crate::render::FieldLayer::GoesMidWaterVapor => {
                    satellite_bands.insert(9);
                }
                crate::render::FieldLayer::GoesLongwaveIr => {
                    satellite_bands.insert(14);
                }
                crate::render::FieldLayer::GoesC13 => {
                    satellite_bands.insert(13);
                }
                crate::render::FieldLayer::GoesTrueColor => {
                    satellite_bands.extend(wxdata::abi::TRUE_COLOR.bands);
                }
                crate::render::FieldLayer::GoesCatalog(index) => {
                    if let Some(entry) = wxdata::abi::CATALOG.get(*index as usize) {
                        satellite_bands.insert(entry.band);
                    }
                }
                _ => {}
            }
        }
        let http = self.http.clone();
        let ctx = ctx.clone();
        let abi_scene = self.settings.abi_scene;
        self.spawner.spawn(async move {
            let _guard = guard;
            let mut satellite: std::collections::BTreeSet<String> =
                current_satellite.into_iter().collect();
            for time in ids.iter().filter_map(|id| id.date_time()) {
                for &band in &satellite_bands {
                    if crate::webcache::save_cancelled() { return; }
                    if let Ok(image) = wxdata::abi::fetch_at(
                        &http,
                        wxdata::abi::Satellite::East,
                        abi_scene,
                        band,
                        time,
                    )
                    .await
                    {
                        satellite.insert(image.source_identity);
                    }
                }
            }
            crate::webcache::save_timeline(
                &http,
                site,
                date,
                ids,
                satellite.into_iter().collect(),
                current_mrms,
                overlays,
                placefiles,
            )
            .await;
            ctx.request_repaint();
        });
    }

    /// Point the active pane at a saved pack: its site and day, and its frames, without listing
    /// anything over the network. Playback then reads each volume back out of IndexedDB.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn load_offline_pack(&mut self, pack: Arc<crate::webcache::Pack>) {
        if !pack.available {
            self.toast(ToastKind::Error, "Saved weather is incomplete; save this replay again while connected");
            return;
        }
        let Ok(date) = chrono::NaiveDate::parse_from_str(&pack.date, "%Y-%m-%d") else {
            return;
        };
        let frames: Vec<_> = pack.volumes.iter().cloned().map(Identifier::new).collect();
        if let Some(frame) = frames.iter().find(|frame| frame.date_time().is_none()) {
            self.toast(ToastKind::Error, format!("Saved radar frame {} has no valid timestamp", frame.name()));
            return;
        }
        let view = &mut self.views[self.active];
        if view.site.as_deref() != Some(&pack.site) {
            ui::site_dialog::center_on_site(&mut view.camera, &pack.site);
            self.storm_cells.clear();
            self.cells_site = None;
            self.cell_trends.clear();
            self.cell_popup = None;
        }
        view.restore_replay_frames(pack.site.clone(), date, frames);
        self.settings.remember_radar_site(&pack.site);
        let tl = &mut self.views[self.active].timeline;
        tl.offline_replay = Some(pack);
        tl.playing = true;
        tl.loop_enabled = true;
    }

    /// Fixed chase-pack zoom span for the current view: `z_lo = floor(zoom)`, two levels deeper,
    /// both capped to the active basemap's max (zooming past the style's deepest level packs that
    /// deepest level instead of an empty range).
    fn chasepack_zoom(&self) -> (u8, u8) {
        let style = self.views[self.active].basemap.resolve(true);
        let z_lo = (self.views[self.active].camera.zoom.floor() as i64).clamp(2, 18) as u8;
        let max_z = if style.is_raster() {
            self.tiles.max_pack_z(style)
        } else if style.vector_palette().is_some() {
            self.vtiles.max_pack_z()
        } else {
            z_lo
        };
        let z_lo = z_lo.min(max_z);
        (z_lo, (z_lo + 2).min(max_z))
    }

    /// Per-frame chase-pack estimate + progress [`map_rows`](Self::map_rows) renders.
    pub(super) fn chasepack_ui(&self) -> ui::layer_options::ChasePackUi {
        use crate::tiles::BasemapStyle;
        // The downloaded vector tiles are palette-agnostic.
        let style = self.views[self.active].basemap.resolve(true);
        let packable = if style.is_raster() {
            self.tiles.packable(style)
        } else if style.vector_palette().is_some() {
            self.vtiles.packable()
        } else {
            false
        };
        let (z_lo, z_hi) = self.chasepack_zoom();
        let tiles = if packable {
            let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
            let mut n =
                crate::tiles::pack_tile_count(min_lon, min_lat, max_lon, max_lat, z_lo, z_hi);
            // The extras the pack quietly adds, so the estimate matches what downloads: terrain
            // at whichever DEM zoom is set, and streets beside raster imagery.
            let dem_z = if self.settings.pack_hires_dem {
                crate::elevation::DEM_ZOOM_HIRES
            } else {
                crate::elevation::DEM_ZOOM
            };
            n += crate::tiles::pack_tile_count(min_lon, min_lat, max_lon, max_lat, dem_z, dem_z);
            if style.is_raster() && self.settings.pack_include_vector {
                let vz_hi = z_hi.min(self.vtiles.max_pack_z());
                n += crate::tiles::pack_tile_count(
                    min_lon,
                    min_lat,
                    max_lon,
                    max_lat,
                    z_lo.min(vz_hi),
                    vz_hi,
                );
            }
            if !style.is_raster() && self.settings.pack_include_satellite {
                let sz_hi = z_hi.min(self.tiles.max_pack_z(BasemapStyle::Satellite));
                n += crate::tiles::pack_tile_count(
                    min_lon,
                    min_lat,
                    max_lon,
                    max_lat,
                    z_lo.min(sz_hi),
                    sz_hi,
                );
            }
            n
        } else {
            0
        };
        // ponytail: 25 KB/tile average across raster + vector; only used for the "≈ MB" hint.
        let mb = tiles as f64 * 25_000.0 / 1e6;
        let progress = self
            .chasepack
            .as_ref()
            .map(|p| (p.done, p.total, p.errors, p.bytes as f64 / 1e6));
        ui::layer_options::ChasePackUi {
            tiles,
            mb,
            packable,
            z_lo,
            z_hi,
            progress,
        }
    }

    /// Kick off an offline chase-pack download of the current view's basemap tiles (4 workers).
    pub(super) fn start_chasepack(&mut self) {
        use crate::tiles::BasemapStyle;
        if self.chasepack.is_some() {
            return;
        }
        let style = self.views[self.active].basemap.resolve(true);
        let (z_lo, z_hi) = self.chasepack_zoom();
        let (min_lon, min_lat, max_lon, max_lat) = self.view_bounds();
        // The DEM resolution is a per-session choice; make sure the pack fetches what the sampler
        // will later read.
        crate::elevation::set_hires(self.settings.pack_hires_dem);
        let mut jobs = if style.is_raster() {
            self.tiles
                .pack_jobs(style, min_lon, min_lat, max_lon, max_lat, z_lo, z_hi)
        } else if style.vector_palette().is_some() {
            self.vtiles
                .pack_jobs(min_lon, min_lat, max_lon, max_lat, z_lo, z_hi)
        } else {
            Vec::new()
        };
        // Streets alongside the imagery: a raster pack used to be either/or, which left an
        // offline chaser with satellite pictures and no road names. Vector tiles cap at their own
        // max zoom, so this asks for what exists rather than the raster range.
        if style.is_raster() && self.settings.pack_include_vector {
            let vz_hi = z_hi.min(self.vtiles.max_pack_z());
            let vz_lo = z_lo.min(vz_hi);
            jobs.extend(
                self.vtiles
                    .pack_jobs(min_lon, min_lat, max_lon, max_lat, vz_lo, vz_hi),
            );
        }
        // And imagery alongside the streets, for the packs that went the other way round.
        if !style.is_raster() && self.settings.pack_include_satellite {
            let sat = BasemapStyle::Satellite;
            let sz_hi = z_hi.min(self.tiles.max_pack_z(sat));
            jobs.extend(self.tiles.pack_jobs(
                sat,
                min_lon,
                min_lat,
                max_lon,
                max_lat,
                z_lo.min(sz_hi),
                sz_hi,
            ));
        }
        // The DEM rides along with every pack, whatever the basemap: offline chase mode wants the
        // blockage overlay as much as it wants the map under it.
        jobs.extend(self.tiles.dem_pack_jobs(min_lon, min_lat, max_lon, max_lat));
        let total = jobs.len() as u64;
        if !crate::offline::within_budget(total, total.saturating_mul(25_000)) {
            self.toast(ToastKind::Error, "Offline area is too large; zoom in before downloading");
            return;
        }
        let manifest = crate::offline::MapPack {
            label: style.label().into(), bounds: (min_lon, min_lat, max_lon, max_lat),
            zoom: (z_lo, z_hi), files: jobs.iter().map(|(url, path)| (url.clone(), path.to_string_lossy().into_owned())).collect(),
            completed: 0, bytes: 0, finished: false, error: None,
            saved_at: chrono::Utc::now().timestamp(), verified: false,
            vector_template: self.vtiles.offline_template(),
            #[cfg(target_arch = "wasm32")]
            cache_name: Some(crate::offline::new_cache()),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        crate::tiles::start_pack_download(
            &self.spawner, jobs, cancel.clone(), tx,
            #[cfg(target_arch = "wasm32")]
            manifest.cache_name.clone().unwrap(),
        );
        self.chasepack = Some(ChasePack {
            rx,
            manifest,
            cancel,
            total,
            done: 0,
            errors: 0,
            bytes: 0,
        });
    }
}
