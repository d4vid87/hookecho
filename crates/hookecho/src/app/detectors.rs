use super::*;

impl HookEchoApp {
    /// Optical-flow nowcast: advect every strong reflectivity gate of the active pane forward by
    /// the mean SCIT storm motion to the configured lead time. Returns advected `(lon, lat, color)`
    /// points for the painter. Coarse (subsampled gates) — a first-order extrapolation, not a model.
    /// Cached wrapper: these three detectors each bin (and clone) a full sweep and then walk it,
    /// but their inputs only change when a new volume arrives — running them every frame while
    /// their layer was toggled on burned that cost 4-60 times a second for an identical answer.
    pub(super) fn compute_nowcast(&mut self, idx: usize) -> Vec<(f64, f64, egui::Color32)> {
        let key = (
            self.volume_key(idx),
            self.views[idx].tilt,
            self.filters.nowcast_lead_min,
            self.scit_mean_motion()
                .map(|(d, k)| (d.to_bits(), k.to_bits())),
            self.palettes.gen,
        );
        if let Some((k, v)) = &self.nowcast_cache {
            if *k == key {
                return v.clone();
            }
        }
        let out = self.compute_nowcast_uncached(idx);
        self.nowcast_cache = Some((key, out.clone()));
        out
    }

    /// The volume identity a detector's result depends on: pane, volume name, and how many sweeps
    /// have merged into it (a live volume keeps the same name as it fills out).
    pub(super) fn volume_key(&self, idx: usize) -> (usize, String, usize) {
        let v = self.views[idx].volume.as_ref();
        (
            idx,
            v.map(|v| v.name.clone()).unwrap_or_default(),
            v.map(|v| v.scan.sweeps().len()).unwrap_or(0),
        )
    }

    /// [`Self::volume_key`] plus a fingerprint of the detector thresholds, for the caches whose
    /// answer changes when the user moves a slider.
    fn tuned_key(&self, idx: usize) -> TunedKey {
        use std::hash::{Hash, Hasher};
        let d = &self.settings.detectors;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        d.tbss_core_dbz.to_bits().hash(&mut h);
        d.zdr_min_db.to_bits().hash(&mut h);
        d.zdr_min_depth_km.to_bits().hash(&mut h);
        (self.volume_key(idx), h.finish())
    }

    fn compute_nowcast_uncached(&mut self, idx: usize) -> Vec<(f64, f64, egui::Color32)> {
        let Some((dir, kt)) = self.scit_mean_motion() else {
            return Vec::new();
        };
        if kt <= 1.0 {
            return Vec::new();
        }
        let lead_km = kt as f64 * 1.852 * (self.filters.nowcast_lead_min as f64 / 60.0);
        let tilt = self.views[idx].tilt;
        let sweep = match self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::Reflectivity, tilt, false).ok())
        {
            Some(s) => s.clone(),
            None => return Vec::new(),
        };
        // Confidence in a pure advection falls off with lead: it moves the echo that exists and
        // cannot grow, decay or turn it. Fading the points says so without a disclaimer nobody
        // reads.
        let alpha = (150.0 * nowcast_confidence(self.filters.nowcast_lead_min)) as u8;
        let table = self.palettes.table(Moment::Reflectivity);
        let span = (sweep.value_max - sweep.value_min).max(1e-3);
        let radar = [sweep.radar_lon as f64, sweep.radar_lat as f64];
        let mut out = Vec::new();
        for az in (0..sweep.az_bins).step_by(4) {
            let az_deg = az as f64 * 360.0 / sweep.az_bins as f64;
            for gate in (0..sweep.gate_count).step_by(6) {
                let vidx = sweep.data[az * sweep.gate_count + gate];
                if vidx < 2 {
                    continue;
                }
                let dbz = sweep.value_min + (vidx as f32 - 2.0) / 253.0 * span;
                if dbz < 30.0 {
                    continue; // only advect meaningful echo
                }
                let range_km = (sweep.first_gate_km + gate as f32 * sweep.gate_interval_km) as f64;
                let gate_ll = crate::geo::destination_point(radar, az_deg, range_km);
                let adv = crate::geo::destination_point(gate_ll, dir as f64, lead_km);
                let c = table.sample(dbz).unwrap_or([120, 120, 120, 255]);
                out.push((
                    adv[0],
                    adv[1],
                    egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha),
                ));
            }
        }
        out
    }

    /// Hail spikes (TBSS) for the active pane's lowest tilt, cached per volume like the TDS
    /// detector. Display-only: a spike is context about hail, not a reason to make noise.
    pub(super) fn compute_tbss(&mut self, idx: usize) -> Vec<wxdata::dualpol::TbssHit> {
        let key = self.tuned_key(idx);
        let core_dbz = self.settings.detectors.tbss_core_dbz;
        if let Some((k, v)) = &self.tbss_cache {
            if *k == key {
                return v.clone();
            }
        }
        let z = self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::Reflectivity, 0, false).ok())
            .cloned();
        let cc = self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::CorrelationCoefficient, 0, false).ok())
            .cloned();
        let out = match (z, cc) {
            (Some(z), Some(cc)) => wxdata::dualpol::tbss(&z, &cc, core_dbz, 20.0, 0.8, 4.0, 150.0),
            _ => Vec::new(),
        };
        self.tbss_cache = Some((key, out.clone()));
        out
    }

    /// ZDR columns and the bright band, both from a full pass over the active pane's tilts.
    ///
    /// The freezing level comes from the same model analysis the hail grids use, so this needs a
    /// live pane with that fetch already done; without it there is nothing to be "above" and the
    /// answer is empty.
    pub(super) fn compute_zdr_columns(
        &mut self,
        idx: usize,
        ctx: &egui::Context,
    ) -> Vec<wxdata::dualpol::ZdrColumnHit> {
        let levels = self.fetch_freezing_levels(idx, ctx);
        let key = self.tuned_key(idx);
        retain_zdr_cache(&mut self.zdr_cache, &key, levels.is_some());
        let Some(levels) = levels else { return Vec::new(); };
        let (min_zdr, min_depth) = (
            self.settings.detectors.zdr_min_db,
            self.settings.detectors.zdr_min_depth_km,
        );
        if let Some((_, v, _)) = &self.zdr_cache {
            return v.clone();
        }
        // Model heights are above sea level; beam heights are above the radar.
        let site = self.views[idx].site.clone();
        let radar_km = site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)
            .map_or(0.0, |s| s.elevation_meters as f64 / 1000.0);
        let h0_km = levels.h0 / 1000.0 - radar_km;
        let Some(vol) = self.views[idx].volume.as_mut() else {
            return Vec::new();
        };
        let zdr = vol.moment_tilts(Moment::DifferentialReflectivity);
        let z = vol.moment_tilts(Moment::Reflectivity);
        let cc = vol.moment_tilts(Moment::CorrelationCoefficient);
        let hits = wxdata::dualpol::zdr_columns(&zdr, &z, h0_km, min_zdr, min_depth, 40.0, 100.0);
        // The mid tilts are the ones that cut the melting layer at a range where the beam is
        // still narrow enough to mean something.
        let mid = |v: &[wxdata::level2::BinnedSweep]| -> Vec<wxdata::level2::BinnedSweep> {
            v.iter()
                .filter(|s| (2.0..=10.0).contains(&s.elevation_deg))
                .cloned()
                .collect()
        };
        let bb = wxdata::dualpol::bright_band(&mid(&cc), &mid(&z), 6.0);
        self.zdr_cache = Some((key, hits.clone(), bb));
        hits
    }

    /// Auto TDS detection for the active pane's lowest tilt: bin reflectivity + CC and flag debris
    /// signatures (low CC in high Z). Fires a chime + banner on the rising edge of a new detection.
    pub(super) fn compute_tds(&mut self, idx: usize, announce: bool) -> Vec<wxdata::tds::TdsHit> {
        let key = self.volume_key(idx);
        if let Some((k, v)) = &self.tds_cache {
            if *k == key {
                return v.clone();
            }
        }
        let out = self.compute_tds_uncached(idx, announce);
        self.tds_cache = Some((key, out.clone()));
        out
    }

    fn compute_tds_uncached(&mut self, idx: usize, announce: bool) -> Vec<wxdata::tds::TdsHit> {
        // Lowest tilt carries the near-ground debris; dual-pol CC must be present.
        let z = match self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::Reflectivity, 0, false).ok())
        {
            Some(s) => s.clone(),
            None => return Vec::new(),
        };
        let Some(cc) = self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::CorrelationCoefficient, 0, false).ok())
            .cloned()
        else {
            return Vec::new();
        };
        let Some(vel) = self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::Velocity, 0, true).ok())
            .cloned()
        else {
            return Vec::new();
        };
        let hits = wxdata::tds::detect(&z, &cc, &vel, 0.80, 40.0, 150.0, 4);
        // Partial live updates can momentarily lose a signature and bring it back.
        let new_hits = if announce && self.views[idx].timeline.following {
            new_tds_locations(&hits, &mut self.tds_alerted, Instant::now())
        } else {
            0
        };
        if new_hits > 0 {
            print!("\x07");
            use std::io::Write;
            let _ = std::io::stdout().flush();
            self.banner(
                "⚠ TDS detected".to_string(),
                format!("{new_hits} debris signature(s) — possible tornado"),
            );
            self.notify_alert(
                "⚠ Tornado Debris Signature",
                "Low CC + high reflectivity detected on radar",
                true,
            );
            if self.settings.alert_sound {
                self.play_alert_urgent(&self.settings.tds_sound.clone());
            }
        }
        hits
    }

    /// Client-side rotation detection for the active pane's lowest tilt: bin the dealiased
    /// velocity sweep and flag gate-to-gate couplets. Fires a chime + banner on the rising edge,
    /// like the TDS detector (they're complementary: rotation aloft precedes debris at the ground).
    pub(super) fn compute_couplets(&mut self, idx: usize) -> Vec<wxdata::rotation::CoupletHit> {
        let key = self.volume_key(idx);
        if let Some((k, v)) = &self.couplet_cache {
            if *k == key {
                return v.clone();
            }
        }
        let out = self.compute_couplets_uncached(idx);
        self.couplet_cache = Some((key, out.clone()));
        out
    }

    pub(super) fn record_detector_history(
        &mut self,
        idx: usize,
        tds: &[wxdata::tds::TdsHit],
        tbss: &[wxdata::dualpol::TbssHit],
        zdr: &[wxdata::dualpol::ZdrColumnHit],
        rotation: &[wxdata::rotation::CoupletHit],
    ) {
        let key = self.volume_key(idx);
        if self.detector_history_key.as_ref() == Some(&key) {
            return;
        }
        let Some(volume) = self.views[idx].volume.as_ref() else {
            return;
        };
        self.detector_history.push_back(crate::detector_history::Snapshot {
            algorithm_version: crate::detector_history::ALGORITHM_VERSION,
            source_object: volume.name.clone(),
            valid_time: volume.time,
            sweep_count: volume.scan.sweeps().len(),
            thresholds: crate::detector_history::Thresholds::from_settings(
                &self.settings.detectors,
            ),
            tds: tds.to_vec(),
            tbss: tbss.to_vec(),
            zdr_columns: zdr.to_vec(),
            rotation: rotation.to_vec(),
            reason_codes: [
                "LOW_CC_HIGH_Z",
                "HAIL_CORE_SPIKE",
                "ZDR_ABOVE_FREEZING",
                "OPPOSITE_SIGN_SHEAR",
            ],
        });
        while self.detector_history.len() > 512 {
            self.detector_history.pop_front();
        }
        self.detector_history_key = Some(key);
    }

    /// Cell tracks for the active pane, computed here from reflectivity rather than read from a
    /// Level 3 storm-cell table — the point of the layer is the sites that have no such table.
    ///
    /// Built by folding [`wxdata::celltrack::associate`] over the timeline frames still in the
    /// decode cache, so it needs no extra downloads and silently produces nothing on a fresh boot
    /// with one volume in hand.
    pub(super) fn compute_local_tracks(&mut self) -> Vec<wxdata::celltrack::Track> {
        let key = self.volume_key(self.active);
        let frames: Vec<_> = self.views[self.active]
            .timeline
            .frames
            .iter()
            .take(self.views[self.active].timeline.playhead + 1)
            .filter_map(|id| id.date_time().map(|t| (id.name().to_string(), t)))
            .filter(|(name, _)| self.scan_cache.contains(name))
            .collect();
        let frame_names: Vec<_> = frames.iter().map(|(name, _)| name.clone()).collect();
        // Earlier frames can finish decoding while the displayed volume is unchanged.
        // A volume-only key otherwise freezes a partial motion estimate indefinitely.
        if let Some((k, names, tracks)) = &self.tracks_cache {
            if *k == key && *names == frame_names {
                return tracks.clone();
            }
        }
        let mut tracks: Vec<wxdata::celltrack::Track> = Vec::new();
        for (name, at) in frames {
            let cells = match self.celltrack_cache.get(&name) {
                Some(c) => c.clone(),
                None => {
                    let Some(scan) = self.scan_cache.get(&name).map(Arc::clone) else {
                        continue;
                    };
                    // Lowest tilt: the cell a chaser is driving toward is the one at the ground.
                    let cells = match level2::bin_scan(&scan, Moment::Reflectivity, 0) {
                        Ok(sweep) => wxdata::celltrack::find_cells(&sweep, 45.0),
                        Err(e) => {
                            log::debug!("celltrack: skipping {name}: {e}");
                            Vec::new()
                        }
                    };
                    self.celltrack_cache.put(name.clone(), cells.clone());
                    cells
                }
            };
            tracks = wxdata::celltrack::associate(&tracks, &cells, at, 30.0);
        }
        // A track whose last point is older than the newest frame stopped being seen; drop it
        // rather than leave a stale arrow pointing at empty sky.
        if let Some(newest) = tracks
            .iter()
            .filter_map(|t| t.points.last())
            .map(|p| p.2)
            .max()
        {
            tracks
                .retain(|t| t.points.last().is_some_and(|p| p.2 == newest) && t.points.len() >= 2);
        }
        self.tracks_cache = Some((key, frame_names, tracks.clone()));
        tracks
    }

    fn compute_couplets_uncached(&mut self, idx: usize) -> Vec<wxdata::rotation::CoupletHit> {
        // Lowest tilt = closest to the ground; dealiased so folded gates don't fake huge shear.
        let vel = match self.views[idx]
            .volume
            .as_mut()
            .and_then(|v| v.binned(Moment::Velocity, 0, true).ok())
        {
            Some(s) => s.clone(),
            None => return Vec::new(),
        };
        // 25 m/s gate-to-gate is the legacy weak-TVS criterion; 15-150 km is the usable range band
        // (nearer, clutter fakes couplets; farther, the beam is too high and too coarsely sampled).
        let hits = wxdata::rotation::detect(&vel, 25.0, 15.0, 150.0, 3);
        let now_active = !hits.is_empty();
        if now_active && !self.rot_active {
            let h = hits[0]; // sorted strongest-first
            let site = self.views[idx].site.clone().unwrap_or_default();
            let kt = h.vrot_ms * 1.943_844;
            let (km, bearing) = crate::geo::great_circle(
                [vel.radar_lon as f64, vel.radar_lat as f64],
                [h.lon, h.lat],
            );
            let where_ = format!("{:.0} km {} of {site}", km, cardinal(bearing));
            self.banner(
                "⟳ Rotation detected".to_string(),
                format!("{kt:.0} kt couplet — {where_}"),
            );
            self.notify_alert(
                "⟳ Rotation couplet",
                &format!("{kt:.0} kt rotational velocity — {where_}"),
                true,
            );
            if self.settings.alert_sound {
                self.play_alert_urgent(&self.settings.rotation_sound.clone());
            }
        }
        self.rot_active = now_active;
        self.rotation_near_you(&hits);
        hits
    }

    /// "There is rotation near a place you care about" — the detection above fires once for the
    /// whole radar, which tells you a couplet exists somewhere in a 150 km circle. This one names
    /// the place and the distance, and it re-fires as a storm works down a line, so it is the
    /// alert worth pushing to a phone.
    ///
    /// Same shape as the lightning alarm: a per-location cooldown, so a couplet that persists over
    /// six volumes is one alert, not six.
    fn rotation_near_you(&mut self, hits: &[wxdata::rotation::CoupletHit]) {
        let metric = self.metric();
        const COOLDOWN: std::time::Duration = std::time::Duration::from_secs(600);
        if hits.is_empty() {
            return;
        }
        // Strongest couplet within each watched radius, if any.
        let near: Vec<(String, String, f64, f32)> = self
            .watched_points()
            .into_iter()
            .filter_map(|p| {
                let radius_km = p.radius_mi * crate::geo::KM_PER_MILE;
                hits.iter()
                    .filter_map(|h| {
                        let (km, _) = crate::geo::great_circle([p.lon, p.lat], [h.lon, h.lat]);
                        (km <= radius_km).then_some((km, h.vrot_ms))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(km, vrot)| (p.id, p.name, km, vrot))
            })
            .collect();
        let mut fired = false;
        for (id, name, km, vrot_ms) in near {
            if self
                .rotation_alerted
                .get(&id)
                .is_some_and(|t| t.elapsed() < COOLDOWN)
            {
                continue;
            }
            self.rotation_alerted.insert(id, Instant::now());
            let kt = vrot_ms as f64 * 1.943_844;
            let away = crate::geo::fmt_distance(km, metric, 0);
            self.banner(
                format!("\u{21bb} Rotation near {name}"),
                format!("{kt:.0} kt couplet, {away} away"),
            );
            self.notify_alert(
                &format!("\u{21bb} Rotation near {name}"),
                &format!("{kt:.0} kt rotational velocity, {away} from {name}"),
                true,
            );
            fired = true;
        }
        if fired && self.settings.alert_sound {
            self.play_alert_urgent(&self.settings.rotation_sound.clone());
        }
    }
}
