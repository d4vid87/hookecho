use super::*;

impl HookEchoApp {
    // CC and ZDR never use precipitation tint. Their auxiliary texture holds
    // matched polar REF instead. Code 0 denotes a requested but unavailable mask.
    pub(super) fn dual_pol_minimum(&self, idx: usize) -> Option<Option<f32>> {
        use crate::settings::DualPolMask::*;
        let v = &self.views[idx];
        if !matches!(v.moment, Moment::CorrelationCoefficient | Moment::DifferentialReflectivity)
            || v.custom_product.is_some() { return None; }
        match self.settings.dual_pol_mask {
            Off => None,
            Valid => Some(None),
            MatchRain => {
                let rain = self.views.iter().find(|v| v.moment == Moment::Reflectivity).unwrap_or(v);
                let i = Moment::Reflectivity.index();
                Some(rain.thresholds[i].filter(|_| rain.threshold_enabled[i]))
            }
            Minimum(min) => Some(Some(min.clamp(-32,95) as f32)),
        }
    }

    pub(super) fn mask_caption(&self, idx: usize) -> Option<String> {
        let min = self.dual_pol_minimum(idx)?;
        if !self.station_measurement_is_painted(idx) { return Some("Checking REF".into()); }
        Some(match self.pane_shown.get(&idx)?.7 {
            Some(0) => "Raw · No matching REF".into(),
            None => "Checking REF".into(),
            _ => min.map_or_else(|| "Valid REF".into(), |m| format!("REF ≥{m}")),
        })
    }

    /// Radar upload for pane `idx`, binning the shared volume in `data` (usually the active pane)
    /// with pane `idx`'s product/tilt. Returns `(upload_when_changed, draw_radar)`; the pane's GPU
    /// buffer persists, so `None` means "reuse what's uploaded". Caches per pane via `pane_shown`.
    pub(super) fn pane_radar(&mut self, idx: usize, data: usize, ctx: &egui::Context) -> (Option<RadarUpload>, bool) {
        crate::prof_scope!("pane_radar");
        if !self.views[idx].alignment_acceptable(self.settings.linked_time_limit_seconds) {
            return (None, false);
        }
        let has_volume = self.views[data].volume.is_some();
        if LIGHTWEIGHT_VIEWER && self.views[idx].timeline.following {
            let time = self.views[data].displayed_time();
            let shown = self.views[idx].presented_time();
            if !self.lightweight_fresh_display(idx, time) {
                return (None, false);
            }
            if shown.is_some() && !self.lightweight_fresh_display(idx, shown) {
                self.pane_shown.remove(&idx);
            }
        }
        if !self.views[idx].show_radar || !has_volume {
            self.pane_shown.remove(&idx);
            self.pane_lut.remove(&idx);
            self.pane_custom_sweep.remove(&idx);
            self.pane_custom_recipe.remove(&idx);
            self.pane_custom_input.remove(&idx);
            return (None, false);
        }
        let count = self.views[data].elevation_count();
        self.views[idx].clamp_tilt_to(&count);
        if let Some(name) = self.views[idx].custom_product.clone() {
            return self.pane_custom_radar(idx, data, &name, ctx);
        }
        self.pane_custom_sweep.remove(&idx);
        self.pane_custom_recipe.remove(&idx);
        self.pane_custom_input.remove(&idx);
        let precision = self.views[idx].appearance.precision;
        let (moment, tilt, threshold, smooth, storm_uv, cut_end_ms) = {
            let v = &self.views[idx];
            (
                v.moment,
                v.tilt,
                v.active_threshold(),
                v.smooth,
                v.storm_motion_uv(),
                v.selected_cut_ms(),
            )
        };
        // A partial or older scan can lack a product offered by this station. Never draw a
        // different measurement underneath the selected product's legend.
        // Caller resolved `data` to a view that has a volume; a "wait" is the honest answer if
        // that stops being true rather than taking the frame down.
        let Some(have) = self.views[data].volume.as_ref().map(|v| v.moments) else {
            return (None, true);
        };
        let storm_uv = if moment == Moment::Velocity {
            storm_uv
        } else {
            None
        };
        let Some(name) = self.views[data].volume.as_ref().map(|v| v.name.clone()) else {
            return (None, true);
        };
        let uv_key = storm_uv.map(|(e, n)| (e.to_bits(), n.to_bits()));
        // Dealiasing only applies to Doppler velocity, and only where it is actually folded:
        // a TDWR's Level 3 velocity is already unfolded before it leaves the radar.
        let dealias = self.views[idx].effective_dealias(self.settings.dealias_velocity)
            && moment == Moment::Velocity
            && !self.views[idx].displayed_station().is_some_and(wxdata::tdwr::is_tdwr);
        let mask = self.dual_pol_minimum(idx);
        let mut key: ShownKey = (
            name,
            moment,
            tilt,
            threshold,
            smooth,
            uv_key,
            dealias,
            if moment == Moment::Reflectivity { self.settings.precip_tint.then_some(self.precip_flag_gen) }
            else { mask.map(|dbz| dbz.map_or(2, |v| uploads::ref_code(v, false) as u32)) },
            cut_end_ms,
            None,
            precision,
        );
        if !have[moment.index()] {
            if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
            return (None, self.pane_shown.get(&idx).is_some_and(|shown| same_radar_measurement(shown, &key)));
        }
        let lut_gen = self.palettes.gen.wrapping_add(self.views[idx].appearance.fingerprint(moment)).wrapping_add(u64::from(self.adaptive.reduced)).wrapping_add(u64::from(self.settings.full_coverage_radar)).wrapping_add(
            if crate::theme::is_high_contrast(self.settings.theme) {
                0x9e37_79b9_7f4a_7c15
            } else {
                0
            },
        );
        // Dragging the gate cutoff changes only the LUT. Keep the cutoff in the
        // presented key so readouts still match the image that's on screen.
        if mask.is_some() && self.pane_shown.get(&idx).is_some_and(|shown|
            shown.7 == Some(0) && shown.0 == key.0 && shown.1 == moment && shown.2 == tilt && shown.8 == cut_end_ms) {
            key.7 = Some(0);
        }
        let same_data = self.pane_shown.get(&idx) == Some(&key);
        let same_sweep = same_data || self.pane_shown.get(&idx).is_some_and(|shown| {
            let mut updated = shown.clone();
            updated.3 = threshold;
            updated == key
        });
        let token = self.pane_upload_tokens.get(&idx).copied().unwrap_or(0);
        let lut_only = same_sweep && crate::gpu_metrics::upload_acknowledged(idx, token);
        if same_data && lut_only && self.pane_lut.get(&idx) == Some(&lut_gen) {
            if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
            if self.views[idx].presented_time().is_none() { self.views[idx].stage_presentation(token); }
            return (None, true);
        }
        let table_owned = self.views[idx].appearance.table(&self.palettes, moment, self.settings.theme);
        let table = &table_owned;
        // Cheap handle taken before the volume is borrowed mutably below.
        let precip = self
            .settings
            .precip_tint
            .then(|| self.precip_flag_grid.clone())
            .flatten();
        let upload = {
            let Some(vol) = self.views[data].volume.as_mut() else {
                return (None, true);
            };
            // No tilts yet (a volume that has only just started arriving) is a "wait", not a
            // failure: erroring here put "tilt 0 out of range" on the map once per volume.
            if vol.elevations.is_empty() {
                return (None, true);
            }
            vol.prepare_display((moment, tilt, dealias, cut_end_ms, precision), &self.spawner, ctx).map(|ready| {
                let s = ready?;
                let mut up = to_shared_upload(s.clone(), table, threshold, smooth, storm_uv, precip.as_deref(), lut_only);
                if let (Some(_), Some(code @ 2..)) = (mask, key.7) {
                    let companion = if level2::shares_reflectivity_cut(&vol.scan, moment, tilt, cut_end_ms) {
                        match vol.prepare_display((Moment::Reflectivity,tilt,false,cut_end_ms,false), &self.spawner, ctx) {
                            Ok(None) => return None,
                            Ok(Some(r)) if r.az_bins == s.az_bins && r.gate_interval_km > 0.
                                && r.data.len() == r.gate_count*r.az_bins => Some(r),
                            _ => None,
                        }
                    } else { None };
                    if let Some(r) = companion {
                        up.uniform[10..16].copy_from_slice(&[-1., r.gate_count as f32, r.az_bins as f32,
                            r.first_gate_km, r.gate_interval_km, code as f32]);
                        if !lut_only { up.precip_flag.clone_from(&r.data); }
                    } else {
                        key.7 = Some(0);
                    }
                }
                Some(up)
            })
        };
        match upload {
            Ok(None) => (None, self.pane_shown.get(&idx).is_some_and(|shown| same_radar_measurement(shown, &key))),
            Ok(Some(mut up)) => {
                up.cache_loop = self.views[idx].timeline.playing
                    && self.views[idx].timeline.frames.len() > 1;
                self.views[idx].appearance.apply_upload(&mut up, moment);
                apply_coverage_range(&mut up, self.settings.full_coverage_radar,
                    self.views[idx].displayed_station().is_some_and(wxdata::sites::is_nexrad)
                    || self.views[idx].site.as_deref().is_some_and(wxdata::sites::is_nexrad));
                let view = &self.views[idx];
                if view.appearance.fade_old_sectors && view.timeline.following && cut_end_ms.is_none() {
                    up.sector_opacity = self.views[data].volume.as_ref().and_then(|volume| {
                        let status = volume.live_status.as_ref().filter(|status| status.stream_active)?;
                        let ages = level2::azimuth_age(&volume.scan, moment, tilt, status.volume_start_ms?)?;
                        Some(ages.map(|age| match age {
                            level2::AzimuthAge::Current => 1.0,
                            level2::AzimuthAge::Older => 0.35,
                            level2::AzimuthAge::Missing => 0.0,
                        }))
                    });
                }

                if self.adaptive.reduced { up.uniform[19] = 0.0; }
                let token = if same_data && self.pane_lut.get(&idx) == Some(&lut_gen) && token != 0 { token } else { crate::gpu_metrics::next_upload_token() };
                up.upload_token = token;
                self.pane_upload_tokens.insert(idx, token);
                self.views[idx].stage_presentation(token);
                self.pane_shown.insert(idx, key);
                self.pane_lut.insert(idx, lut_gen);
                (Some(up), true)
            }
            Err(e) => {
                if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
                self.views[idx].error = Some(e.to_string());
                (None, false)
            }
        }
    }

    fn pane_custom_radar(
        &mut self,
        idx: usize,
        data: usize,
        product_name: &str,
        ctx: &egui::Context,
    ) -> (Option<RadarUpload>, bool) {
        use std::hash::{Hash, Hasher};
        let Some(definition) = self
            .settings
            .radar_products
            .iter()
            .find(|definition| definition.name == product_name)
            .cloned()
        else {
            self.pane_custom_sweep.remove(&idx);
            if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
            self.views[idx].error = Some(format!("radar product '{product_name}' was not found"));
            return (None, false);
        };
        let product = if let Some(product) = self
            .pane_custom_recipe
            .get(&idx)
            .filter(|product| product.definition() == &definition)
        {
            std::sync::Arc::clone(product)
        } else {
            match wxdata::product_dsl::Product::compile(definition.clone()) {
                Ok(product) => {
                    wxdata::stats::bump(wxdata::stats::Counter::CustomCompiles);
                    let product = std::sync::Arc::new(product);
                    self.pane_custom_recipe.insert(idx, product.clone());
                    product
                }
                Err(error) => {
                    self.pane_custom_sweep.remove(&idx);
                    if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
                    self.views[idx].error = Some(error.to_string());
                    return (None, false);
                }
            }
        };
        let tilt = self.views[idx].tilt;
        let smooth = self.views[idx].smooth;
        let precision = self.views[idx].appearance.precision;
        let cut_end_ms = self.views[idx].selected_cut_ms();
        let Some(volume_name) = self.views[data]
            .volume
            .as_ref()
            .map(|volume| volume.name.clone())
        else {
            return (None, true);
        };
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        // Hash the complete definition, including input/environment declarations and encoding.
        serde_json::to_vec(&definition)
            .expect("product definition serializes")
            .hash(&mut hash);
        let product_hash = hash.finish();
        let key: ShownKey = (
            volume_name,
            Moment::Reflectivity,
            tilt,
            None,
            smooth,
            None,
            false,
            None,
            cut_end_ms,
            Some(product_hash),
            precision,
        );
        let scan = self.views[data]
            .volume
            .as_ref()
            .map(|volume| volume.scan.clone())
            .unwrap();
        let reuse = self
            .pane_custom_input
            .get(&idx)
            .is_some_and(|input| input.matches(&scan, tilt, cut_end_ms, precision, product_hash))
            && self.pane_custom_sweep.contains_key(&idx);
        if !reuse {
            let sweeps_result = (|| -> anyhow::Result<Option<Vec<_>>> {
                let Some(volume) = self.views[data].volume.as_mut() else {
                    return Ok(None);
                };
                let mut sweeps = Vec::with_capacity(product.inputs().len());
                let mut pending = false;
                for moment in product.inputs() {
                    match volume.prepare_display((*moment, tilt, false, cut_end_ms, precision), &self.spawner, ctx)? {
                        Some(sweep) => sweeps.push((*moment, sweep)),
                        None => pending = true,
                    }
                }
                Ok((!pending).then_some(sweeps))
            })();
            let sweeps = match sweeps_result {
                Ok(Some(sweeps)) => sweeps,
                Ok(None) => return (None, self.pane_shown.get(&idx).is_some_and(|shown| same_radar_measurement(shown, &key))),
                Err(error) => {
                    self.pane_custom_sweep.remove(&idx);
                    if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
                    self.views[idx].error = Some(error.to_string());
                    return (None, false);
                }
            };
            let refs: Vec<_> = sweeps
                .iter()
                .map(|(moment, sweep)| (*moment, sweep.as_ref()))
                .collect();
            let sweep = match product.sweep(&refs, Default::default()) {
                Ok(sweep) => sweep,
                Err(error) => {
                    self.pane_custom_sweep.remove(&idx);
                    if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
                    self.views[idx].error = Some(error.to_string());
                    return (None, false);
                }
            };
            wxdata::stats::bump(wxdata::stats::Counter::CustomEvaluations);
            let bytes = sweep.data.len() + sweep.data16.as_ref().map_or(0, |data| data.len() * 2);
            const DERIVED_BUDGET: usize = 32 * 1024 * 1024;
            if bytes > DERIVED_BUDGET {
                self.pane_custom_sweep.remove(&idx);
                if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
                self.views[idx].error =
                    Some("Custom product exceeds the 32 MiB display buffer budget".into());
                return (None, false);
            }
            self.pane_custom_sweep.remove(&idx);
            while self
                .pane_custom_sweep
                .values()
                .map(|s| s.data.len() + s.data16.as_ref().map_or(0, |d| d.len() * 2))
                .sum::<usize>()
                + bytes
                > DERIVED_BUDGET
            {
                let oldest = *self.pane_custom_sweep.keys().min().unwrap();
                self.pane_custom_sweep.remove(&oldest);
                self.pane_custom_input.remove(&oldest);
            }
            self.pane_custom_sweep.insert(idx, sweep);
            self.pane_custom_input.insert(
                idx,
                crate::custom_cache::Input::new(&scan, tilt, cut_end_ms, precision, product_hash),
            );
        } else {
            if let Some(volume) = self.views[data].volume.as_mut() { volume.cancel_display_jobs(); }
            wxdata::stats::bump(wxdata::stats::Counter::CustomCacheHits);
        }
        let sweep = &self.pane_custom_sweep[&idx];
        let palette_moment = Moment::from_code(&definition.palette).unwrap_or(Moment::Reflectivity);
        let lut_gen = self
            .palettes
            .gen
            .wrapping_add(product_hash)
            .wrapping_add(self.views[idx].appearance.fingerprint(palette_moment))
            .wrapping_add(u64::from(self.adaptive.reduced))
            .wrapping_add(u64::from(self.settings.full_coverage_radar));
        let same_data = reuse && self.pane_shown.get(&idx) == Some(&key);
        let token = self.pane_upload_tokens.get(&idx).copied().unwrap_or(0);
        let lut_only = same_data && crate::gpu_metrics::upload_acknowledged(idx, token);
        if lut_only && self.pane_lut.get(&idx) == Some(&lut_gen) {
            self.views[idx].error = None;
            if self.views[idx].presented_time().is_none() { self.views[idx].stage_presentation(token); }
            return (None, true);
        }
        let table =
            self.views[idx]
                .appearance
                .table(&self.palettes, palette_moment, self.settings.theme);
        let mut upload = to_upload(sweep, &table, None, smooth, None, None, lut_only);
        self.views[idx].appearance.apply_upload(&mut upload, palette_moment);
        apply_coverage_range(&mut upload, self.settings.full_coverage_radar,
            self.views[idx].displayed_station().is_some_and(wxdata::sites::is_nexrad)
            || self.views[idx].site.as_deref().is_some_and(wxdata::sites::is_nexrad));
        if self.views[idx].appearance.fade_old_sectors && self.views[idx].timeline.following && cut_end_ms.is_none() {
            upload.sector_opacity = self.views[data].volume.as_ref().and_then(|volume| {
                let status = volume
                    .live_status
                    .as_ref()
                    .filter(|status| status.stream_active)?;
                let start = status.volume_start_ms?;
                let mut opacity = [1.0f32; 720];
                for moment in product.inputs() {
                    let ages = level2::azimuth_age(&volume.scan, *moment, tilt, start)?;
                    for (alpha, age) in opacity.iter_mut().zip(ages) {
                        *alpha = alpha.min(match age {
                            level2::AzimuthAge::Current => 1.0,
                            level2::AzimuthAge::Older => 0.35,
                            level2::AzimuthAge::Missing => 0.0,
                        });
                    }
                }
                Some(opacity)
            });
        }
        upload.uniform[17] = self.views[idx].appearance.blend_width;
        upload.uniform[19] =
            f32::from(self.views[idx].appearance.multipass && !self.adaptive.reduced);
        let token = if same_data && self.pane_lut.get(&idx) == Some(&lut_gen) && token != 0 { token } else { crate::gpu_metrics::next_upload_token() };
        upload.upload_token = token;
        self.pane_upload_tokens.insert(idx, token);
        self.views[idx].stage_presentation(token);
        self.pane_shown.insert(idx, key);
        self.pane_lut.insert(idx, lut_gen);
        self.views[idx].error = None;
        (Some(upload), true)
    }

    fn custom_radar_probe(&self, idx: usize, lon: f64, lat: f64) -> Option<String> {
        let name = self.views.get(idx)?.custom_product.as_deref()?;
        let definition = self
            .settings
            .radar_products
            .iter()
            .find(|definition| definition.name == name)?;
        let view = &self.views[idx];
        let volume = view.volume.as_ref()?;
        // A withheld pane or changed recipe must never expose a sweep from its prior inputs.
        self.pane_custom_recipe.get(&idx).filter(|product| product.definition() == definition)?;
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_vec(definition).ok()?.hash(&mut hash);
        let recipe = hash.finish();
        if !self.pane_custom_input.get(&idx)?.matches(&volume.scan, view.tilt, view.selected_cut_ms(), view.appearance.precision, recipe) { return None; }
        let sweep = self.pane_custom_sweep.get(&idx)?;
        let sample = sweep.sample_at(lon, lat)?;
        let value = sample.value.map_or_else(
            || "Missing".to_string(),
            |value| format!("{value:.2} {}", definition.units),
        );
        Some(format!(
            "{} · {}\n{value}\nElevation {:.2}° · azimuth {:.2}°\nRange {:.1} km · gate {}",
            definition.name,
            definition.description,
            sweep.elevation_deg,
            sample.azimuth_deg,
            sample.range_km,
            sample.gate,
        ))
    }

    pub(super) fn field_state(&self, pane: usize, layer: crate::render::FieldLayer) -> Option<&FieldState> {
        if layer.is_pane_field() { self.pane_fields.get(&(pane, layer)) } else { self.fields.get(&layer) }
    }

    pub(super) fn accept_pane_field(
        &mut self,
        pane: usize,
        layer: crate::render::FieldLayer,
        frame: wxdata::field::FieldFrame,
        display: Option<&wxdata::mrms::MrmsField>,
    ) -> bool {
        if pane >= self.views.len() || !self.views[pane].fields_on.contains(&layer) {
            return false;
        }
        let upload = self.field_upload(layer, display.unwrap_or_else(|| frame.field()));
        let state = self.pane_fields.entry((pane, layer)).or_default();
        state.pending = Some(upload);
        state.metadata = Some((frame.grid.clone(), frame.stamp.clone()));
        state.frame = Some(frame);
        true
    }

    pub(super) fn enabled_field_opacity(&self, idx: usize, layer: crate::render::FieldLayer) -> Option<f32> {
        if !self.views[idx].fields_on.contains(&layer) { return None; }
        let opacity = if idx == self.active && self.lean_national_active() {
            self.views[idx].appearance.opacity
        } else {
            self.settings.field_opacity.get(&layer).copied().unwrap_or(1.0)
        };
        (opacity > 0.0 && self.field_aligned(idx, layer))
            .then_some(opacity)
    }

    pub(super) fn top_measurement_field(&self, idx: usize) -> Option<(crate::render::FieldLayer, &FieldState)> {
        crate::render::FieldLayer::draw_order().rev().find_map(|layer| {
            self.enabled_field_opacity(idx, layer)?;
            let state = self.field_state(idx, layer)?;
            (state.frame.is_some() || state.measurement_status().is_some()).then_some((layer, state))
        })
    }

    pub(super) fn field_probe_at(&self, idx: usize, lon: f64, lat: f64) -> Option<String> {
        let view = self.views.get(idx)?;
        let (layer, state) = self.top_measurement_field(idx)?;
        if let Some(status) = state.measurement_status() {
            return Some(status.to_owned());
        }
        let frame = state.frame.as_ref()?;
        let sample = frame.sample(lon, lat);
        sample.value.map(|value| {
            let display = self.settings.field_display_value(frame.descriptor, value);
            let coverage_warning = self
                .beam_coverage(idx, [lon, lat])
                .and_then(|coverage| {
                    let site_msl_km = view
                        .site
                        .as_deref()
                        .and_then(wxdata::sites::site_by_id)
                        .map(|site| {
                            (site.elevation_meters as f64 + wxdata::towers::tower_m(site.id))
                                / 1000.0
                        })
                        .unwrap_or(0.0);
                    sampled_height_warning(sample.units, value, coverage, site_msl_km)
                })
                .map(|warning| format!("\n⚠ {warning}"))
                .unwrap_or_default();
            let profile = self.mrms_vertical_profile_at(idx, lon, lat);
            let provenance = (layer == crate::render::FieldLayer::Mosaic)
                .then(|| self.mosaic_provenance.as_ref()?.sample(lon, lat))
                .flatten()
                .map(|(site, confidence)| {
                    format!("\nContributor {site} · confidence {:.0}%", confidence * 100.0)
                })
                .unwrap_or_default();
            let hail_detail = if layer == crate::render::FieldLayer::HailSwath {
                format!(
                    "\nMESH maximum {:.2} in ({value:.1} mm) over {} min · filter {}",
                    value / 25.4,
                    self.hail_minutes,
                    if self.hail_threshold_inches == 0 {
                        "All".to_owned()
                    } else {
                        format!("{}+ in", self.hail_threshold_inches)
                    }
                )
            } else {
                String::new()
            };
            format!(
                "{}\n{:.1} {} · valid {}{coverage_warning}",
                frame.descriptor.short_name,
                display.value,
                display.units,
                sample.valid_time.format("%Y-%m-%d %H:%M UTC"),
            ) + &hail_detail + &provenance + &profile
        })
    }

    fn mrms_vertical_profile_at(&self, idx: usize, lon: f64, lat: f64) -> String {
        let Some(view) = self.views.get(idx) else {
            return String::new();
        };
        let mut points: Vec<_> = view
            .fields_on
            .iter()
            .filter_map(|layer| {
                self.enabled_field_opacity(idx, *layer)?;
                let crate::render::FieldLayer::MrmsCatalog(index) = *layer else {
                    return None;
                };
                let product = wxdata::mrms::CATALOG.get(index as usize)?;
                let height = product.height_msl_km()?;
                let sample = self.fields.get(layer)?.frame.as_ref()?.sample(lon, lat);
                Some((height, sample.value?, sample.valid_time))
            })
            .collect();
        if points.len() < 2 {
            return String::new();
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = points.iter().map(|point| point.2).min().unwrap();
        let last = points.iter().map(|point| point.2).max().unwrap();
        let values = points
            .iter()
            .map(|(height, value, _)| format!("{height} km {value:.1}"))
            .collect::<Vec<_>>()
            .join(" · ");
        let time = if first == last {
            first.format("%H:%M UTC").to_string()
        } else {
            format!("{}–{}", first.format("%H:%M"), last.format("%H:%M UTC"))
        };
        format!("\nVertical reflectivity (dBZ) · {time}\n{values}")
    }

    pub(super) fn station_measurement_is_painted(&self, idx: usize) -> bool {
        let view = &self.views[idx];
        let token = self.pane_upload_tokens.get(&idx).copied().unwrap_or(0);
        view.alignment_acceptable(self.settings.linked_time_limit_seconds)
            && view.painted_frame_details().is_some_and(|frame| frame["token"].as_u64() == Some(token))
            && current_radar_measurement_painted(view, self.pane_shown.get(&idx), token,
                crate::gpu_metrics::painted_tokens().get(idx).copied().unwrap_or(0))
    }

    pub(super) fn radar_probe_at(&mut self, idx: usize, lon: f64, lat: f64) -> Option<String> {
        if !self.views.get(idx)?.show_radar {
            return None;
        }
        if self.views[idx].timeline.forecast_hour().is_some() {
            return None;
        }
        self.views[idx].volume.as_ref()?;
        if !self.station_measurement_is_painted(idx) {
            return Some("Preparing measurement".into());
        }
        if let Some(name) = self.views.get(idx).and_then(|view| view.custom_product.as_deref()) {
            return self.custom_radar_probe(idx, lon, lat).or_else(|| Some(format!("{name}\nCustom sample unavailable")));
        }
        let (sample, site, vcp, moment, tilt) = {
            let view = &self.views[idx];
            let volume = view.volume.as_ref()?;
            (
                wxdata::level2::sample_native_at(
                    &volume.scan,
                    view.moment,
                    view.tilt,
                    lon,
                    lat,
                    view.selected_cut_ms(),
                )?,
                view.displayed_station().unwrap_or("Radar").to_owned(),
                volume.vcp.clone(),
                view.moment,
                view.tilt,
            )
        };
        let value = sample.value.map_or_else(
            || {
                if sample.folded {
                    "Range folded".to_string()
                } else if sample.below_threshold {
                    "Below threshold".to_string()
                } else {
                    "Missing".to_string()
                }
            },
            |value| format!("Raw: {value:.2} {}", moment.units()),
        );
        let dealiased = if moment == Moment::Velocity
            && self.views[idx].effective_dealias(self.settings.dealias_velocity)
            && !wxdata::tdwr::is_tdwr(&site)
        {
            let cut_end_ms = self.views[idx].selected_cut_ms();
            self.views[idx]
                .volume
                .as_mut()
                .and_then(|volume| volume.binned_at(moment, tilt, true, cut_end_ms).ok())
                .and_then(|sweep| sweep.sample_at(lon, lat))
                .and_then(|gate| gate.value)
                .map(|value| format!("\nDealiased: {value:.2} {}", moment.units()))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let nyquist = if moment == Moment::Velocity && wxdata::sites::is_nexrad(&site) {
            self.views[idx].volume.as_ref().and_then(|volume| level2::nyquist_velocity_at(
                &volume.scan, tilt, self.views[idx].selected_cut_ms()))
                .map_or_else(|| "\nCorrection unavailable: missing or mixed Nyquist limits".to_owned(),
                    |limit| format!("\nInstrument Nyquist: {limit:.2} m/s"))
        } else { String::new() };
        let clock = if wxdata::tdwr::is_tdwr(&site) { "Product generation · " } else { "" };
        let freshness = if self.views[idx].timeline.following {
            let age = (chrono::Utc::now() - sample.collected_at).num_seconds().max(0);
            format!(" · age {age}s")
        } else { String::new() };
        Some(format!(
            "{site} {vcp} · {}\n{value}{dealiased}{nyquist}\nElevation {:.2}° · azimuth {:.2}°\nGround {:.1} km · slant {:.1} km · beam {}\nGate {} · {:.3} km spacing\n{clock}{}{freshness}",
            moment.short_name(),
            sample.elevation_deg,
            sample.azimuth_deg,
            sample.ground_range_km,
            sample.slant_range_km,
            self.settings.beam_height_label(sample.beam_height_ft,
                wxdata::sites::site_by_id(&site).map(|site|
                    site.elevation_meters as f64 + wxdata::towers::tower_m(site.id))),
            sample.gate,
            sample.gate_spacing_km,
            sample.collected_at.format("%Y-%m-%d %H:%M:%S UTC")
        ))
    }

    /// The always-on-top mini loop: a small undecorated window showing the active pane, so the
    /// radar stays visible over whatever else is on screen.
    ///
    /// An *immediate* viewport, not a deferred one: deferred viewports run their closure on the
    /// egui side and demand `'static + Send + Sync`, which `HookEchoApp` is not (wgpu handles,
    /// `Rc`s in the tile caches). Immediate renders inline on this thread, which is exactly what
    /// reusing [`Self::render_pane`] needs.
    /// The loop keeps its own camera, cloned from the active pane when the window opens and
    /// swapped in for the duration of the render — panning the little window is how you look
    /// somewhere else while the main map stays where it was.
    // ponytail: not persisted; it is a window, not a layer (see `OverlayToggle::session_only`).
    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
    pub(super) fn mini_loop_viewport(&mut self, ctx: &egui::Context) {
        if !self.mini_loop {
            return;
        }
        let idx = self.active.min(self.views.len() - 1);
        let caption = {
            let v = &self.views[idx];
            let time = v.presented_time().map_or_else(
                || "—".to_string(),
                |time| time.format("%H:%MZ").to_string(),
            );
            format!(
                "{} {} {time}",
                v.site.as_deref().unwrap_or("—"),
                v.moment.short_name()
            )
        };
        let builder = egui::ViewportBuilder::default()
            .with_title("HookEcho — mini loop")
            .with_inner_size([340.0, 260.0])
            .with_decorations(false)
            // Honoured on X11 only. The comment here used to blame GNOME's policy and say KDE
            // was fine — it is not a policy question: winit's Wayland backend implements
            // `set_window_level` as an empty function (winit 0.30, `platform_impl/linux/wayland/
            // window/mod.rs`), so no Wayland compositor is ever asked. Nothing to fix here
            // without going around winit to `xdg-foreign`/layer-shell, which is not worth it for
            // one optional window. The tool's own description says so under Wayland rather than
            // leaving the user to wonder why their window keeps disappearing behind the browser.
            .with_always_on_top();
        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("mini-loop"),
            builder,
            |ctx, _class| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let full = ui.max_rect();
                        // Undecorated, so we draw our own caption strip: label, drag handle, close.
                        let (bar, prect) = (
                            egui::Rect::from_min_max(
                                full.min,
                                egui::pos2(full.max.x, full.min.y + 18.0),
                            ),
                            egui::Rect::from_min_max(
                                egui::pos2(full.min.x, full.min.y + 18.0),
                                full.max,
                            ),
                        );
                        ui.painter()
                            .rect_filled(bar, 0.0, egui::Color32::from_gray(24));
                        let handle = ui.interact(
                            bar,
                            egui::Id::new("mini-loop-bar"),
                            egui::Sense::click_and_drag(),
                        );
                        if handle.drag_started() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        ui.painter().text(
                            bar.left_center() + egui::vec2(6.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &caption,
                            egui::FontId::proportional(11.0),
                            egui::Color32::from_gray(190),
                        );
                        let x = egui::Rect::from_center_size(
                            bar.right_center() - egui::vec2(10.0, 0.0),
                            egui::vec2(16.0, 16.0),
                        );
                        if ui
                            .interact(x, egui::Id::new("mini-loop-close"), egui::Sense::click())
                            .clicked()
                        {
                            close = true;
                        }
                        ui.painter().text(
                            x.center(),
                            egui::Align2::CENTER_CENTER,
                            "✕",
                            egui::FontId::proportional(11.0),
                            egui::Color32::from_gray(190),
                        );
                        let vctx = ui.ctx().clone();
                        // Swap this window's camera in around the render, and take back whatever
                        // the pointer did to it. Nothing returns early in between, so the pane
                        // always gets its own camera back.
                        let mine = self.mini_cam.take().unwrap_or(self.views[idx].camera);
                        let pane_cam = std::mem::replace(&mut self.views[idx].camera, mine);
                        self.render_pane(
                            // `first`/`last` false: the mini-loop viewport is a passenger — the
                            // main window's pane loop owns draining and evicting the tile caches.
                            ui,
                            &vctx,
                            idx,
                            prect,
                            false,
                            false,
                            false,
                            false,
                            &[],
                        );
                        self.mini_cam =
                            Some(std::mem::replace(&mut self.views[idx].camera, pane_cam));
                    });
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            },
        );
        if close {
            self.mini_loop = false;
            // Reopening should frame what the main map is looking at now, not where the loop was
            // pointed an hour ago.
            self.mini_cam = None;
        }
    }
}
