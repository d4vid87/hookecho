use super::*;

impl HookEchoApp {
    /// Keep the beam-blockage raster in step with the camera, the site, and the displayed tilt.
    ///
    /// Building one fetches DEM tiles, so it runs as a task and lands on `blockage_rx`. The old
    /// raster keeps painting (stretched to its own world rect) until the new one arrives, which is
    /// what makes a pan look continuous instead of blinking.
    pub(super) fn update_blockage(&mut self, ctx: &egui::Context) {
        while let Ok((key, world, image)) = self.blockage_rx.try_recv() {
            let tex = ctx.load_texture("blockage", image, egui::TextureOptions::LINEAR);
            self.blockage_tex = Some((key, tex, world));
            self.blockage_pending = None;
        }
        if !self.show_blockage {
            self.blockage_tex = None;
            self.blockage_pending = None;
            return;
        }
        let view = &self.views[self.active];
        let (Some(site), Some(vol)) = (
            view.site.as_deref().and_then(wxdata::sites::site_by_id),
            view.volume.as_ref(),
        ) else {
            return;
        };
        let Some(tilt_deg) = vol.elevations.get(view.tilt).copied() else {
            return;
        };
        let cam = &view.camera;
        let vp = self.last_viewport;
        let ((wx0, wy0), (wx1, wy1)) = cam.visible_bounds(vp);
        let world = [wx0, wy0, wx1, wy1];
        let key = BlockageKey {
            site: site.id.to_string(),
            tilt_mdeg: (tilt_deg * 1000.0) as i32,
            world: world.map(|w| (w * 1e7) as i64),
        };
        if self.blockage_tex.as_ref().is_some_and(|(k, ..)| *k == key)
            || self.blockage_pending.as_ref().is_some_and(|(k, at)| {
                *k == key || at.elapsed() < std::time::Duration::from_millis(600)
            })
        {
            return;
        }
        let beam = crate::elevation::BeamSite {
            lon: site.longitude as f64,
            lat: site.latitude as f64,
            // The site registry is the elevation source; the tower table adds the antenna.
            ground_m: site.elevation_meters as f64,
            tower_m: wxdata::towers::tower_m(site.id),
            tilt_deg: tilt_deg as f64,
        };
        self.blockage_pending = Some((key.clone(), Instant::now()));
        let http = self.http.clone();
        let tx = self.blockage_tx.clone();
        let ctx = ctx.clone();
        self.spawner.spawn(async move {
            let image = crate::elevation::blockage_image(&http, beam, world).await;
            let _ = tx.send((key, world, image));
            ctx.request_repaint();
        });
    }

    /// Recompute the locally derived products (VIL, VIL density, echo tops) when the active pane's
    /// volume, the echo-top threshold, or the set of enabled derived layers changed.
    ///
    /// Unlike every other field layer this costs no network — the volume is already decoded here —
    /// so it has no cadence: it recomputes exactly when its inputs move, which is what makes it
    /// work in archive replay and on each live tilt.
    pub(super) fn recompute_derived(&mut self, ctx: &egui::Context) {
        use crate::render::FieldLayer as FL;
        let mask = DERIVED_LAYERS
            .iter()
            .enumerate()
            .fold(0u8, |m, (i, l)| m | u8::from(self.field_wanted(*l)) << i);
        let site = self.views[self.active].site.clone();
        // The hail algorithm needs the melting level, and the only source for it is the current
        // model analysis — so, like the live mosaic, the hail grids are live-only rather than
        // quietly applying today's freezing level to a storm from 2021.
        let live = self.views[self.active].timeline.following;
        let mask = ready_derived_mask(mask, live);
        // Freezing levels are only worth a request when a hail grid is actually on.
        let levels = if mask & DERIVED_HAIL_BITS != 0 {
            self.fetch_freezing_levels(self.active, ctx)
        } else { None };
        let mask = ready_derived_mask(mask, levels.is_some());
        if mask == 0 {
            self.derived_key = None;
            self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                .cancel(&RequestLane::Feed("Derived radar fields"));
            return;
        }
        // Beam heights are above the radar; the model heights are above sea level.
        let radar_m = site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)
            .map_or(0.0, |s| s.elevation_meters as f64);
        let Some(vol) = self.views[self.active].volume.as_mut() else {
            return;
        };
        let key = (
            vol.name.clone(),
            self.settings.etop_dbz.to_bits(),
            mask,
            levels.map(|levels| (levels.valid_time.timestamp(), levels.h0.to_bits(), levels.hm20.to_bits())),
        );
        if self.derived_key.as_ref() == Some(&key) {
            return;
        }
        let derived_identity = {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut hash);
            hash.finish()
        };
        // Binning is cached on the volume; the integral is the expensive half and runs off-thread.
        if vol.elevations.len() < 2 {
            return;
        }
        let sweeps = vol.reflectivity_tilts();
        if sweeps.len() < 2 {
            return;
        }
        let opts = wxdata::derived::DerivedOpts {
            etop_dbz: self.settings.etop_dbz,
            time: vol.time,
            ..Default::default()
        };
        self.derived_key = Some(key);
        let tx = self.overlay_tx.clone();
        let lane = RequestLane::Feed("Derived radar fields");
        // Unlike a network future, a running CPU job can't be dropped. Let it
        // observe cancellation when the selection changes or the layer closes.
        let (job, _) = futures_util::future::AbortHandle::new_pair();
        let generation = {
            let mut requests = self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(generation) = requests.start(lane.clone(), derived_identity) else { return; };
            requests.attach_abort(&lane, generation, job.clone());
            generation
        };
        let cap = self.field_texture_cap();
        let ctx = ctx.clone();
        self.spawner.spawn_blocking(move || {
            let mut out: Vec<(FL, wxdata::mrms::MrmsField)> = Vec::new();
            if mask & !DERIVED_HAIL_BITS != 0 {
                if let Some(d) = wxdata::derived::derive_cancellable(&sweeps, &opts, Some(&job)) {
                    out.extend([
                        (FL::CompositeLocal, d.composite),
                        (FL::VilLocal, d.vil),
                        (FL::VilDensity, d.vild),
                        (FL::EtopLocal, d.etop),
                    ]);
                }
            }
            if let Some(levels) = levels.filter(|_| mask & DERIVED_HAIL_BITS != 0) {
                if let Some(h) = wxdata::derived::hail_cancellable(
                    &sweeps, levels.h0 - radar_m, levels.hm20 - radar_m, &opts, Some(&job),
                )
                {
                    out.extend([(FL::HailMehs, h.mehs), (FL::HailPosh, h.posh)]);
                }
            }
            if job.is_aborted() { return; }
            if out.is_empty() {
                let _ = tx.send(OverlayDelivery::Fetched {
                    lane: lane.clone(), generation,
                    result: Err("No usable sweeps for derived radar fields".into()),
                });
            }
            for (layer, f) in out {
                let bit = DERIVED_LAYERS.iter().position(|l| *l == layer).unwrap_or(0);
                if mask & (1 << bit) != 0 {
                    let _ = tx.send(OverlayDelivery::Fetched {
                        lane: lane.clone(),
                        generation,
                        result: Ok(OverlayMsg::Field(layer, f.decimated(cap))),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    /// Refresh the melting-level heights the hail grids need, on the environment cadence.
    pub(super) fn fetch_freezing_levels(&mut self, pane: usize, ctx: &egui::Context) -> Option<FreezingLevels> {
        let site = self.views[pane]
            .site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)?;
        // Closed/switched panes must not retain requests or cached station data indefinitely.
        self.freezing.0.retain(|station, _| {
            let keep = self.views.iter().any(|view| view.site.as_deref() == Some(station));
            if !keep {
                self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                    .cancel(&RequestLane::FreezingLevels(station.clone()));
            }
            keep
        });
        let (levels, due) = self.freezing.request(site.id, Instant::now());
        if due {
            self.spawn_overlay(ctx, OverlaySource::FreezingLevels(
                site.id.into(), site.longitude as f64, site.latitude as f64,
            ));
        }
        levels
    }

    pub(super) fn build_volume3d(&mut self) {
        if !self.volume3d_supported {
            self.toast(
                ToastKind::Error,
                "3D needs WebGPU — this browser fell back to WebGL, which has no 3D textures",
            );
            return;
        }
        if self.vol3d_finished.as_ref().is_some_and(|(_, ready)| !ready) {
            self.vol3d_finished = None;
        }
        self.show_3d = true;
    }

    pub(super) fn sync_volume3d(&mut self, ctx: &egui::Context) -> Result<(), &'static str> {
        let view = &self.views[self.active];
        let moment = self.vol3d.moment;
        let target = view.volume.as_ref()
            .filter(|_| view.retained_station.is_none() && view.loaded_site == view.site)
            .map(|volume| (&volume.scan, Volume3dKey {
                scan: Arc::downgrade(&volume.scan),
                site: view.displayed_station().map(str::to_owned),
                moment,
            }));
        let wanted = target.as_ref().map(|(_, key)| key);
        let result = poll_volume3d(&mut self.vol3d_job, wanted);
        let Some((scan, key)) = target else {
            if self.vol3d_pending.take().is_some() {
                self.vol3d_finished = None;
            }
            return Err("Waiting for the selected radar volume…");
        };
        if let Some(result) = result {
            let success = match result {
                Ok(volume) => {
                    let range = (volume.value_min, volume.value_max);
                    let table = crate::colormap::effective_table(&self.palettes, moment, self.settings.theme);
                    self.vol3d_pending = Some(crate::render3d::Volume3dUpload {
                        data: volume.data,
                        n: volume.n as u32,
                        nz: volume.nz as u32,
                        lut: crate::colormap::bake_lut(&table, range, None).to_vec(),
                    });
                    self.vol3d_range = range;
                    true
                }
                Err(error) => {
                    log::warn!("3D radar build failed: {error:#}");
                    false
                }
            };
            self.vol3d_finished = Some((key, success));
            return if success { Ok(()) } else { Err("3D radar is unavailable for this scan or product") };
        }
        if let Some((_, ready)) = self.vol3d_finished.as_ref().filter(|(finished, _)| *finished == key) {
            return if *ready { Ok(()) } else { Err("3D radar is unavailable for this scan or product") };
        }
        // Clear an upload awaiting a sized viewport if it has since been superseded.
        // Its key must also be cleared because that texture was never sent to the renderer.
        if self.vol3d_pending.take().is_some() {
            self.vol3d_finished = None;
        }
        if self.vol3d_job.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let scan = Arc::clone(scan);
            let ctx = ctx.clone();
            self.vol3d_job = Some(Volume3dJob { key, rx });
            self.spawner.spawn(async move {
                let built = wxdata::volume3d::prepare(scan, moment, VOL3D_N, VOL3D_NZ).await;
                let _ = tx.send(built);
                ctx.request_repaint();
            });
        }
        Err("Preparing 3D radar volume…")
    }

    /// Re-slice the active pane's cached volume into a CAPPI at `cappi_alt_km` when the key
    /// (volume name + altitude) changed, and refresh the window texture (feature AA).
    pub(super) fn update_cappi(&mut self, ctx: &egui::Context) {
        const HALF_KM: f32 = 150.0;
        const N: usize = 256;
        let Some(name) = self.views[self.active]
            .volume
            .as_ref()
            .map(|v| v.name.clone())
        else {
            self.cappi_tex = None;
            self.cappi_key = None;
            return;
        };
        let key = (name, self.cappi_alt_km.to_bits());
        if self.cappi_key.as_ref() == Some(&key) {
            return;
        }
        // A failed slice must not leave the previous pane or altitude on screen.
        self.cappi_key = None;
        self.cappi_tex = None;
        let Some(vol) = self.views[self.active].volume.as_mut() else {
            return;
        };
        let sweeps = vol.reflectivity_tilts();
        if sweeps.is_empty() {
            return;
        }
        let Some(c) = wxdata::volume3d::cappi(&sweeps, self.cappi_alt_km, N, HALF_KM) else {
            return;
        };
        let hc_table = crate::colormap::effective_table(
            &self.palettes,
            Moment::Reflectivity,
            self.settings.theme,
        );
        let img = ui::cappi_window::to_image(&c, &hc_table);
        self.cappi_tex = Some(ctx.load_texture("cappi", img, egui::TextureOptions::NEAREST));
        self.cappi_key = Some(key);
    }

    pub(super) fn build_xsection(&mut self, idx: usize, ctx: &egui::Context) {
        let moment = self.xsection_moment;
        self.xsection = build_xsection_for_points(
            self.views[idx].volume.as_mut(), &self.xsection_pts, moment,
        );
        self.xsection_tex = self.xsection.as_ref().map(|xs| {
            let hc_table = crate::colormap::effective_table(&self.palettes, moment, self.settings.theme);
            let img = ui::xsection_window::to_image(xs, &hc_table);
            ctx.load_texture("xsection", img, egui::TextureOptions::NEAREST)
        });
    }
}
