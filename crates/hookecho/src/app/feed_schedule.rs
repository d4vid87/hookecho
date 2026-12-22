use super::*;

/// Refresh cadence (seconds) for a national field layer's product.
pub(super) fn field_refresh_secs(layer: crate::render::FieldLayer) -> u64 {
    use crate::render::FieldLayer as FL;
    match layer {
        FL::GoesC13
        | FL::GoesWaterVapor
        | FL::GoesMidWaterVapor
        | FL::GoesLongwaveIr
        | FL::GoesVisible
        | FL::GoesTrueColor
        | FL::GoesCatalog(_) => 60,
        FL::Lightning | FL::AzShear => 60,
        FL::Mrms
        | FL::MrmsReflectivityTrail
        | FL::MrmsLowLevel
        | FL::Mesh
        | FL::Posh
        | FL::MrmsEchoTop18
        | FL::MrmsVil
        | FL::MrmsCatalog(_)
        | FL::Rotation
        | FL::AzShearMid
        | FL::Hrrr
        | FL::Mosaic => 120,
        // QPE accumulations update on a ~2-minute MRMS cadence.
        // The rate product lands every 2 minutes; the accumulations move far more slowly.
        FL::PrecipRate => 120,
        FL::Qpe1h | FL::Qpe3h | FL::Qpe6h | FL::Qpe12h | FL::Qpe24h => 120,
        // MRMS precip type / flash-flood ARI on the ~2-min cadence; L3 grids on the 120 s L3 cadence.
        FL::PrecipType | FL::FlashFlood | FL::Vil | FL::EchoTops | FL::StormRelativeVelocity | FL::Hca | FL::Daa | FL::Oha | FL::Dsa => 120,
        // Bands are cut from the ~2-min mosaic, so they are as fresh as it is.
        FL::SnowBands => 120,
        FL::UpdraftHelicity => 600,
        // Snowfall accumulates over a whole model run; it moves as slowly as the run does.
        FL::Snowfall => 600,
        // The analysis is reissued four times a day; half an hour is plenty.
        FL::SnowAnalysis => 1800,
        // Global cycles are six hours apart and take hours to post. Half an hour is generous.
        FL::GlobalMslp
        | FL::GlobalHeight500
        | FL::GlobalTemp2m
        | FL::GlobalDewpoint2m
        | FL::GlobalWind10m
        | FL::GlobalPrecip
        // Two global cycles behind it, so the same half hour.
        | FL::ModelDiff => 1800,
        // RTMA is hourly; poll often enough to notice a newly published analysis.
        FL::RtmaTemp2m | FL::RtmaDewpoint2m | FL::RtmaPressure | FL::RtmaWindU10m | FL::RtmaWindV10m | FL::RtmaGust10m | FL::RtmaVisibility | FL::RtmaPrecip1h => 300,
        FL::Smoke => 900,
        // NBM posts hourly; the blend moves no faster than that.
        FL::ThunderProb | FL::RefsReflectivityProb => 900,
        // An accumulation moves slower than the grid it accumulates, whatever the window.
        FL::HailSwath => 300,
        // Environment (HRRR CAPE/SRH) refreshes slowly — 15 min.
        FL::Cape | FL::Srh => 900,
        // Derived products cost no network: they recompute when the volume does, not on a clock.
        FL::CompositeLocal
        | FL::VilLocal
        | FL::VilDensity
        | FL::EtopLocal
        | FL::HailMehs
        | FL::HailPosh => 60,
        // Gridded from the GLM feed the app already polls every 20 s; regridding is local work.
        FL::GlmFed => 60,
        FL::CompareHrrr | FL::CompareMrms | FL::SatelliteBlend | FL::ModelForecast => u64::MAX,
    }
}

pub(super) fn field_time_tolerance(layer: crate::render::FieldLayer) -> chrono::Duration {
    match layer {
        // NOHRSC analyses are issued at 00/06/12/18Z; allow one cadence plus posting delay.
        crate::render::FieldLayer::SnowAnalysis => chrono::Duration::hours(7),
        // A rolling maximum remains useful across a short MRMS posting delay. Its source time
        // must still be shown, and a genuinely stale frame will be hidden after half an hour.
        crate::render::FieldLayer::HailSwath => chrono::Duration::minutes(30),
        _ => chrono::Duration::seconds((field_refresh_secs(layer) * 2) as i64),
    }
}

pub(super) fn mrms_refresh_due(
    layer: crate::render::FieldLayer,
    elapsed_secs: u64,
    valid: Option<chrono::DateTime<Utc>>,
    now: chrono::DateTime<Utc>,
) -> bool {
    // The first mosaic can already be several minutes old. Check again before
    // the four-minute display cutoff, keeping at least a minute between polls.
    elapsed_secs >= field_refresh_secs(layer)
        || (layer == crate::render::FieldLayer::Mrms
            && elapsed_secs >= 60
            && valid.is_none_or(|time| now - time >= chrono::Duration::minutes(3)))
}

pub(super) fn mrms_reference_time(
    following: bool,
    selected: Option<chrono::DateTime<Utc>>,
    now: chrono::DateTime<Utc>,
) -> Option<chrono::DateTime<Utc>> {
    if following { Some(now) } else { selected }
}

pub(super) fn accept_near_future_mrms_time(
    reference: chrono::DateTime<Utc>,
    valid: chrono::DateTime<Utc>,
    tolerance: chrono::Duration,
) -> chrono::DateTime<Utc> {
    if valid > reference && valid - reference <= tolerance { valid } else { reference }
}

impl HookEchoApp {
    // Station-only views have no national grids to refresh. Keep the two implicit
    // dependencies (trail and precipitation tint) when checking which grids to fetch.
    fn refresh_mrms_fields(&mut self, ctx: &egui::Context) {
        use crate::render::FieldLayer as FL;
        if !self.settings.precip_tint && self.views.iter().all(|v| v.fields_on.is_empty()) {
            return;
        }
        let field_now = Utc::now();
        for layer in FL::draw_order() {
            let wanted = self.field_wanted(layer)
                || (layer == FL::Mrms && self.field_wanted(FL::MrmsReflectivityTrail))
                || (layer == FL::PrecipType && self.settings.precip_tint);
            if !wanted { continue; }
            let archive_at = self.mrms_loops.iter().find(|state| state.layer == layer)
                .and_then(|state| state.requested_at);
            let stale = self.fields.get(&layer).is_none_or(|s| {
                s.last_fetch.is_none_or(|t| archive_at.is_none() && mrms_refresh_due(
                    layer, t.elapsed().as_secs(), s.metadata.as_ref().map(|(_, stamp)| stamp.valid_time), field_now,
                ))
            });
            if stale {
                // Resolve the catalog path only when a request is actually due.
                let Some(product) = self.mrms_product(layer) else { continue };
                self.fields.entry(layer).or_default().last_fetch = Some(Instant::now());
                let regional_loop = self.views.iter().any(|view|
                    !view.show_radar && view.fields_on.contains(&layer))
                    && matches!(product.split_once('/').map(|(region, _)| region),
                        Some("ALASKA" | "HAWAII" | "GUAM" | "CARIB"));
                if regional_loop {
                    self.spawn_overlay(ctx, OverlaySource::MrmsHistory(layer, product, archive_at));
                } else {
                    self.spawn_overlay(ctx, OverlaySource::Field(layer, product));
                }
            }
        }
    }

    pub(super) fn refresh_feeds(&mut self, ctx: &egui::Context) {
        // Surface obs (METAR station plots).
        self.sync_metar(ctx);
        self.sync_webcams(ctx);
        self.sync_fires(ctx);
        self.sync_aqi(ctx);
        self.sync_stations(ctx);
        self.sync_dotcams(ctx);
        self.sync_dat(ctx);
        self.sync_mosaic(ctx);
        // River flood gauges (NWPS).
        self.sync_gauges(ctx);
        // HRRR model contours.
        self.sync_contours(ctx);
        // Hurricane-hunter observations: a mission transmits every 30 s, so 10 min is plenty.
        if self.show_recon
            && self
                .recon_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 600)
        {
            self.recon_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Recon);
        }
        // County outages: ODIN's upstream updates about every 15 min; 5 min keeps a fast-moving
        // event current without asking much of a free, keyless API.
        if self.show_outages
            && self
                .outages_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 300)
        {
            self.outages_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Outages);
        }
        // NHC tropical suite: refresh every 15 min while enabled.
        if self.show_tropical
            && self
                .tropical_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 900)
        {
            self.tropical_last_fetch = Some(Instant::now());
            self.spawn_overlay(
                ctx,
                OverlaySource::Tropical(self.tropical_wind_kt, self.tropical_surge),
            );
        }
        // Periodic overlay refresh (~2 min), honoring live weather cadence. Skipped entirely
        // while backgrounded — see `platform::activity`.
        let overlay_secs = if crate::platform::is_metered() {
            240
        } else {
            120
        };
        // On the web the first pass through here *is* the boot fetch (App::new skips it), so hold
        // it until there is radar on screen — or five seconds have gone by and the radar is
        // evidently not coming, in which case the overlays are the only thing left to draw.
        let overlays_may_start = LIGHTWEIGHT_VIEWER || !cfg!(target_arch = "wasm32")
            || self.views[self.active].volume.is_some()
            || self.boot_at.elapsed().as_secs() >= 5;
        if overlays_may_start && crate::platform::activity::is_active() {
            if self.overlay_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= overlay_secs) {
                self.fetch_overlays(ctx);
            } else if let Some(retry_at) = self.alert_retry_at {
                // Let the provider cooldown pass, then retry only the affected feed.
                let delay = retry_at.saturating_duration_since(Instant::now());
                if delay.is_zero() {
                    self.fetch_alerts(ctx);
                } else {
                    ctx.request_repaint_after(delay);
                }
            }
        }
        use crate::render::FieldLayer as FL;
        self.refresh_mrms_fields(ctx);
        // Each pane owns ABI scene, requested instant and request generations.
        for pane in 0..self.views.len() {
            let scene = self.views[pane].abi_scene.unwrap_or(self.settings.abi_scene);
            let selection = if self.settings.link_satellite_times { &self.views[self.active] } else { &self.views[pane] };
            let satellite_time = if selection.satellite.follow_radar {
                (!selection.timeline.following).then(|| selection.displayed_time().or(selection.timeline.selected_time())).flatten()
            } else { selection.satellite.time };
            if !selection.satellite.follow_radar && satellite_time.is_none() { continue; }
            let layers: Vec<_> = self.views[pane].fields_on.iter().copied().filter(|layer| layer.is_native_abi()).collect();
            for layer in layers {
                let state = self.pane_fields.entry((pane, layer)).or_default();
                let stale = state.requested_time != Some(satellite_time) || state.requested_scene != Some(scene)
                    || state.last_fetch.is_none_or(|time| time.elapsed().as_secs() >= field_refresh_secs(layer));
                if !stale { continue; }
                if state.requested_time != Some(satellite_time) || state.requested_scene != Some(scene) {
                    state.frame = None;
                    state.metadata = None;
                    state.pending = None;
                }
                state.last_fetch = Some(Instant::now());
                state.requested_time = Some(satellite_time);
                state.requested_scene = Some(scene);
                let source = if layer == FL::GoesTrueColor { OverlaySource::GoesRgb(pane, scene, satellite_time) } else {
                    let band = match layer {
                        FL::GoesC13 => 13, FL::GoesWaterVapor => 8, FL::GoesMidWaterVapor => 9,
                        FL::GoesLongwaveIr => 14, FL::GoesVisible => 2,
                        FL::GoesCatalog(index) => wxdata::abi::CATALOG[index as usize].band,
                        _ => unreachable!(),
                    };
                    OverlaySource::GoesAbi(pane, layer, band, scene, satellite_time)
                };
                self.spawn_overlay(ctx, source);
            }
        }
        // Snow bands: the mosaic and the precipitation-type grid, cut to the banded snow.
        {
            let layer = FL::SnowBands;
            let stale = self.field_wanted(layer)
                && self.fields.get(&layer).is_none_or(|s| {
                    s.last_fetch
                        .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            if stale {
                if let Some(s) = self.fields.get_mut(&layer) {
                    s.last_fetch = Some(Instant::now());
                }
                self.spawn_overlay(ctx, OverlaySource::SnowBands);
            }
        }
        // Environment suite (HRRR CAPE/SRH): fetch each enabled layer at f00, refresh ~15 min.
        for layer in [FL::Cape, FL::Srh] {
            let stale = self.field_wanted(layer)
                && self.fields.get(&layer).is_none_or(|s| {
                    s.last_fetch
                        .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            if stale {
                if let Some(s) = self.fields.get_mut(&layer) {
                    s.last_fetch = Some(Instant::now());
                }
                self.spawn_overlay(
                    ctx,
                    OverlaySource::Env(layer, self.env_model, self.env_cape_ml, self.env_srh_km),
                );
            }
        }
        // Global models: whichever source and forecast hour the user picked.
        for (layer, gfield) in [
            (FL::GlobalMslp, wxdata::global::GlobalField::Mslp),
            (FL::GlobalHeight500, wxdata::global::GlobalField::Height500),
            (FL::GlobalTemp2m, wxdata::global::GlobalField::Temp2m),
            (
                FL::GlobalDewpoint2m,
                wxdata::global::GlobalField::Dewpoint2m,
            ),
            (FL::GlobalWind10m, wxdata::global::GlobalField::Wind10m),
            (FL::GlobalPrecip, wxdata::global::GlobalField::Precip),
        ] {
            let fh = self.global_fcst_hour;
            let model = self.global_model;
            let on = self.field_wanted(layer);
            let stale = on
                && self.fields.get(&layer).is_some_and(|s| {
                    s.last_fetch
                        .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            // Changing the source or the hour has to refetch now, not on the next slow cadence.
            let changed = on && self.global_layer_key.get(&layer) != Some(&(model, fh));
            if stale || changed {
                if let Some(s) = self.fields.get_mut(&layer) {
                    s.last_fetch = Some(Instant::now());
                }
                self.global_layer_key.insert(layer, (model, fh));
                self.spawn_overlay(ctx, OverlaySource::Global(layer, model, gfield, fh));
            }
        }
        for (layer, field) in [
            (FL::RtmaTemp2m, wxdata::rtma::SurfaceField::Temperature2m),
            (FL::RtmaDewpoint2m, wxdata::rtma::SurfaceField::Dewpoint2m),
            (FL::RtmaPressure, wxdata::rtma::SurfaceField::Pressure),
            (FL::RtmaWindU10m, wxdata::rtma::SurfaceField::WindU10m),
            (FL::RtmaWindV10m, wxdata::rtma::SurfaceField::WindV10m),
            (FL::RtmaGust10m, wxdata::rtma::SurfaceField::Gust10m),
            (FL::RtmaVisibility, wxdata::rtma::SurfaceField::Visibility),
            (FL::RtmaPrecip1h, wxdata::rtma::SurfaceField::Precip1h),
        ] {
            let stale = self.field_wanted(layer)
                && self.fields.get(&layer).is_some_and(|state| {
                    state
                        .last_fetch
                        .is_none_or(|time| time.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            if stale {
                if let Some(state) = self.fields.get_mut(&layer) {
                    state.last_fetch = Some(Instant::now());
                }
                self.spawn_overlay(ctx, OverlaySource::Rtma(layer, self.analysis_source, field));
            }
        }
        // Model difference: same cadence as a global layer, and the same refetch-on-change rule.
        {
            let layer = FL::ModelDiff;
            let fh = self.global_fcst_hour;
            let on = self.field_wanted(layer);
            let stale = on
                && self.fields.get(&layer).is_some_and(|s| {
                    s.last_fetch
                        .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            let changed = on && self.diff_key != Some((self.diff_field, fh));
            if stale || changed {
                if let Some(s) = self.fields.get_mut(&layer) {
                    s.last_fetch = Some(Instant::now());
                }
                self.diff_key = Some((self.diff_field, fh));
                self.spawn_overlay(ctx, OverlaySource::ModelDiff(self.diff_field, fh));
            }
        }
        // HRRR rotation tracks + smoke: same forecast-hour scrub as future radar, own cadences.
        for layer in [
            FL::UpdraftHelicity,
            FL::Smoke,
            FL::Snowfall,
            FL::ThunderProb,
        ] {
            let fh = self.hrrr_fcst_hour;
            let stale = self.field_wanted(layer)
                && self.fields.get(&layer).is_none_or(|s| {
                    s.last_fetch
                        .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            // Scrubbing the forecast tail must refetch immediately, not wait out the cadence.
            let hour_changed =
                self.field_wanted(layer) && self.hrrr_layer_hour.get(&layer) != Some(&fh);
            if stale || hour_changed {
                if let Some(s) = self.fields.get_mut(&layer) {
                    s.last_fetch = Some(Instant::now());
                }
                self.hrrr_layer_hour.insert(layer, fh);
                self.spawn_overlay(ctx, OverlaySource::HrrrLayer(layer, fh));
            }
        }
        {
            let layer = FL::RefsReflectivityProb;
            let fh = self.refs_fcst_hour;
            let threshold = self.refs_dbz_threshold;
            let stale = self.field_wanted(layer)
                && self.fields.get(&layer).is_none_or(|state| {
                    state
                        .last_fetch
                        .is_none_or(|time| time.elapsed().as_secs() >= field_refresh_secs(layer))
                });
            let selection_changed = self.field_wanted(layer) && self.refs_key != Some((fh, threshold));
            if stale || selection_changed {
                self.fields.entry(layer).or_default().last_fetch = Some(Instant::now());
                self.refs_key = Some((fh, threshold));
                self.spawn_overlay(ctx, OverlaySource::RefsProbability(fh, threshold));
            }
        }
        // Quiet hours just ended: replay what it held back as one push, so waking up to a silent
        // night does not mean waking up to no idea what happened during it.
        let now_quiet = self.in_quiet_hours();
        if self.was_quiet && !now_quiet {
            let held = match self.quiet_queue.lock() {
                Ok(mut q) => std::mem::take(&mut *q),
                Err(_) => Vec::new(),
            };
            if !held.is_empty() {
                let (title, body) = quiet_summary(&held);
                self.notify_alert(&title, &body, false);
            }
        }
        self.was_quiet = now_quiet;
        // Enqueue held alerts immediately, before Android can stop producing frames.
        let quiet_changed = if let Ok(q) = self.quiet_queue.lock() {
            if *q != self.settings.quiet_pending {
                self.settings.quiet_pending = q.clone();
                true
            } else { false }
        } else { false };
        if quiet_changed { self.request_settings_save(); }

        // GOES lightning: granules land every 20 s, so poll about that often. One in flight at a
        // time — a slow fetch must not queue up behind itself.
        let glm_fed_on = self.field_wanted(FL::GlmFed);
        // A lightning-density rule needs the flashes polled and the grid built even with the
        // layer off, exactly like the scan signatures.
        let glm_rule_armed = self.settings.alert_rules.iter().any(|r| {
            r.enabled
                && matches!(
                    r.trigger,
                    crate::settings::RuleTrigger::GlmFed | crate::settings::RuleTrigger::GlmJump
                )
        });
        let storm_glm = self.storm_inspector.has_selected_cell()
            && DisplayedOverlayFrame::warnings(&self.views[self.active]) == DisplayedOverlayFrame::Live;
        if storm_glm { ctx.request_repaint_after(Duration::from_secs(20)); }
        if (self.show_glm || glm_fed_on || glm_rule_armed || storm_glm)
            && self
                .glm_last_poll
                .is_none_or(|t| t.elapsed().as_secs() >= 20)
            && !self.glm_polling.load(std::sync::atomic::Ordering::Relaxed)
        {
            self.glm_last_poll = Some(Instant::now());
            self.glm_polling
                .store(true, std::sync::atomic::Ordering::Relaxed);
            let feed = self.glm.clone();
            let west = self.settings.glm_goes_west || (storm_glm && self.view_bounds().0 < -106.0);
            let busy = self.glm_polling.clone();
            let http = self.http.clone();
            let ctx2 = ctx.clone();
            self.spawner.spawn(async move {
                // Decode outside the lock: holding it across an await would stall the painter.
                let mut local = wxdata::glm::GlmFeed::new(15);
                local.set_west(west);
                if let Ok(f) = feed.lock() {
                    local.set_last_keys(f.last_keys().clone());
                }
                let updated = local.poll(&http).await.is_ok();
                if let Ok(mut f) = feed.lock() {
                    f.absorb(local);
                }
                if updated {
                    ctx2.request_repaint();
                }
                busy.store(false, std::sync::atomic::Ordering::Relaxed);
            });
        }

        // GLM flash-extent density: the same flashes the dots come from, gridded. Cheap enough
        // (one pass over a few thousand points) to do inline on the field-layer cadence rather
        // than spawning for it.
        if (glm_fed_on || glm_rule_armed)
            && self
                .glm_fed_last
                .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(FL::GlmFed))
        {
            self.glm_fed_last = Some(Instant::now());
            if let Some(s) = self.fields.get_mut(&FL::GlmFed) {
                s.last_fetch = Some(Instant::now());
            }
            let now = Utc::now();
            let frame = self.glm.lock().ok().and_then(|f| {
                wxdata::glm::flash_density_frame(
                    f.flashes(),
                    self.settings.detectors.glm_fed_cell_deg,
                    chrono::Duration::minutes(self.settings.detectors.glm_fed_window_min),
                    now,
                    f.last_keys().values().cloned().collect::<Vec<_>>().join(" + "),
                )
            });
            if let Some(frame) = &frame {
                let field = frame.field();
                self.evaluate_grid_rules(crate::settings::RuleTrigger::GlmFed, field);
                // The jump is the difference between this grid and the one before it, so it can
                // only be asked for once there is a previous one — the first grid after launch
                // has no rate.
                if let Some(prev) = &self.glm_fed_prev {
                    if let Some(jump) = wxdata::glm::flash_jump(prev, field) {
                        self.evaluate_grid_rules(crate::settings::RuleTrigger::GlmJump, &jump);
                    }
                }
                self.glm_fed_prev = Some(field.clone());
            }
            if let (Some(frame), true) = (frame, glm_fed_on) {
                let cap = self.field_texture_cap();
                let display = registered_display_field(&frame, cap);
                let _ = self
                    .overlay_tx
                    .send(OverlayDelivery::Immediate(OverlayMsg::RegisteredField(
                        FL::GlmFed,
                        frame,
                        display,
                    )));
            }
        }

        // Wind particles. HRRR posts hourly, so this gets its own 15-minute clock rather than
        // riding the 120 s overlay block — that would re-download 4.5 MB about thirty times per
        // useful update. Doubled on a metered connection.
        if self.show_wind {
            // Advection timestep, shared by every pane so they stay in step. Clamped because a
            // stalled frame or a resume from background would otherwise teleport the whole field.
            let now = Instant::now();
            self.wind_dt = self
                .wind_last_frame
                .map_or(0.0, |t| now.duration_since(t).as_secs_f32())
                // Headroom above the 100 ms Android cadence, so a normal phone frame is never
                // itself treated as a hitch and quietly slowed down.
                .clamp(0.0, 0.15);
            self.wind_last_frame = Some(now);
            // The app is otherwise idle-driven; this is its first always-on animation, and the
            // cost is not the particle mesh — it is re-rendering the whole map (radar warp,
            // vector basemap) every frame instead of sitting idle. Measured on an S24 Ultra:
            // 7% CPU idle, 78% animating at 20 fps, so the cadence is the battery knob. 10 fps on
            // a phone reads fine because the trail is itself the motion blur.
            // An unfocused window animating particles nobody is looking at is the whole cost
            // for none of the value; the idle heartbeat carries it until focus returns, and the
            // `wind_dt` clamp above absorbs the jump.
            if crate::platform::activity::is_active() && ctx.input(|i| i.focused) {
                let ms = if cfg!(target_os = "android") || ui::motion::degraded() {
                    100
                } else {
                    33
                };
                ctx.request_repaint_after(std::time::Duration::from_millis(ms));
            }

            // Panes come and go with the layout; their particle sets should not outlive them.
            self.wind_particles.retain(|k, _| *k < self.views.len());

            let want = (self.wind_level, self.hrrr_fcst_hour);
            let interval = if crate::platform::is_metered() {
                1800
            } else {
                900
            };
            let stale = self
                .wind_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= interval);
            // A level or forecast-hour change refetches at once — but the ~200 ms floor keeps a
            // fast drag across the forecast tail from firing a request per frame.
            let changed = self.wind_fetched != Some(want)
                && self
                    .wind_last_fetch
                    .is_none_or(|t| t.elapsed().as_millis() >= 200);
            // A dropped fetch (spawn_overlay only logs errors) expires rather than wedging.
            let free = self
                .wind_inflight
                .is_none_or(|t| t.elapsed().as_secs() >= 60);
            if (stale || changed) && free {
                self.wind_last_fetch = Some(Instant::now());
                self.wind_inflight = Some(Instant::now());
                self.wind_fetched = Some(want);
                self.spawn_overlay(ctx, OverlaySource::Wind(want.0, want.1));
            }
        }

        // Observed snowfall analysis: its own block because the accumulation window is a knob,
        // and changing it must refetch at once rather than wait out the cadence.
        {
            let on = self.field_wanted(FL::SnowAnalysis);
            let stale = self.fields.get(&FL::SnowAnalysis).is_some_and(|s| {
                s.last_fetch
                    .is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(FL::SnowAnalysis))
            });
            let window_changed = self.snow_fetched != Some(self.snow_hours);
            if on && (stale || window_changed) {
                if let Some(s) = self.fields.get_mut(&FL::SnowAnalysis) {
                    s.last_fetch = Some(Instant::now());
                }
                self.snow_fetched = Some(self.snow_hours);
                self.spawn_overlay(ctx, OverlaySource::Snow(self.snow_hours));
            }
        }
        // Crowd precip-type reports. Skipped entirely without a key — the layer is opt-in twice
        // over: you turn it on, and you supply your own mPING key.
        if self.show_mping
            && !self.settings.mping_key.trim().is_empty()
            && self
                .mping_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 300)
        {
            self.mping_last_fetch = Some(Instant::now());
            let key = self.settings.mping_key.trim().to_string();
            self.spawn_overlay(ctx, OverlaySource::Mping(key));
        }
        // Surface analysis: WPC reissues it a few times an hour.
        if self.national_fronts_visible()
            && self
                .fronts_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 1800)
        {
            self.fronts_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Fronts);
        }
        if self.national_jet_visible() {
            let refresh = if self.jet_stream.as_ref().is_some_and(|j| j.current()) { 1800 } else { 300 };
            if self.jet_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= refresh) {
                self.jet_last_fetch = Some(Instant::now());
                self.spawn_overlay(ctx, OverlaySource::JetStream);
            }
        }
        // Locally derived products: no fetch, just a recompute when the volume or threshold moves.
        self.recompute_derived(ctx);
        // Beam-blockage raster: rebuilt when the camera, site, or tilt moves (DEM tiles are cached).
        self.update_blockage(ctx);
        // Each pane's Level III grid belongs to its own station. A station change clears the
        // old frame before fetching so one pane cannot show another pane's precipitation.
        for pane in 0..self.views.len() {
            let site = self.views[pane].site.clone();
            for layer in [FL::Vil, FL::EchoTops, FL::StormRelativeVelocity, FL::Hca, FL::Daa, FL::Oha, FL::Dsa] {
                if !self.views[pane].fields_on.contains(&layer) { continue; }
                let state = self.pane_fields.entry((pane, layer)).or_default();
                state.select_site(site.as_deref());
                let Some(site) = &site else {
                    self.overlay_requests.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
                        .cancel(&RequestLane::PaneField(pane, layer));
                    continue;
                };
                if state.last_fetch.is_none_or(|t| t.elapsed().as_secs() >= field_refresh_secs(layer)) {
                    state.last_fetch = Some(Instant::now());
                    self.spawn_overlay(ctx, OverlaySource::L3Grid(pane, layer, site.clone()));
                }
            }
        }
        // HRRR future radar: fetch when enabled and the forecast hour changed or the run refreshed
        // (~10-min throttle; a new run posts hourly).
        self.update_national_timeline(ctx);
        let hrrr_on = self.field_wanted(FL::Hrrr);
        self.advance_national_loop(ctx);
        if hrrr_on && !self.national_loop.active() {
            let hour_changed = self.hrrr_fetched_hour != Some(self.hrrr_fcst_hour);
            let stale = self
                .hrrr_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 600);
            if hour_changed || stale {
                self.hrrr_fetched_hour = Some(self.hrrr_fcst_hour);
                self.hrrr_last_fetch = Some(Instant::now());
                let run = self.national_forecast().then_some(self.national_timeline.pinned_run).flatten();
                self.spawn_overlay(ctx, OverlaySource::Hrrr(self.hrrr_fcst_hour, run));
            }
        }
        // Live LSR refresh (~2-min cadence; the IEM feed is minutes-fresh).
        if (self.show_storm_reports || self.warning_evidence_open() || self.storm_inspector.needs_live_reports())
            && self
                .reports_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 120)
        {
            self.reports_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::StormReports(None));
        }
        // Aviation SIGMET/AIRMET refresh (10-min cadence).
        if self.show_aviation
            && self
                .aviation_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 600)
        {
            self.aviation_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Aviation);
        }
        // TFR refresh. Slow, because a restriction's shape never changes once issued — the
        // cadence is really about noticing new ones. While the first load is still filling in,
        // the next batch is asked for promptly instead.
        if self.show_tfr {
            let due = if self.tfr_pending > 0 { 5 } else { 900 };
            if self
                .tfr_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= due)
            {
                self.tfr_last_fetch = Some(Instant::now());
                let have: Vec<String> = self.tfr_features.keys().cloned().collect();
                self.spawn_overlay(ctx, OverlaySource::Tfr(have));
            }
        }
        // Spotter Network refresh (feed's own 1-min cadence).
        if self.show_spotters
            && self
                .spotters_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 60)
        {
            self.spotters_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::Spotters);
        }
        // NOAA publishes RDA state and last Level II receipt for the national network.
        // A single cache-friendly request keeps map pins honest without polling per station.
        if self.show_radar_sites
            && self.radar_site_status_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 120)
        {
            self.radar_site_status_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::RadarSiteStatus);
        }
        // ProbSevere refresh (~2-min product cadence).
        if self.show_probsevere
            && self
                .probsevere_last_fetch
                .is_none_or(|t| t.elapsed().as_secs() >= 120)
        {
            self.probsevere_last_fetch = Some(Instant::now());
            self.spawn_overlay(ctx, OverlaySource::ProbSevere);
        }
        // Sensors: fetch when the window is open and the site changed or the 10-min clock elapsed.
        if self.show_sensors {
            if let Some(site) = self.views[self.active].site.clone() {
                let retry_after = ui::sensor_window::retry_after_secs(self.sensor_data.as_ref());
                let stale = self.sensor_last_fetch
                    .is_none_or(|t| t.elapsed().as_secs() >= retry_after);
                let site_changed = self.sensor_site.as_deref() != Some(site.as_str());
                if stale || site_changed {
                    if let Some(s) = wxdata::sites::site_by_id(&site) {
                        if site_changed {
                            self.sensor_data = None; // show "loading" until the new site returns
                        }
                        // Record the requested site now, not only when its response arrives.
                        // Otherwise every frame queues another request during a station switch.
                        self.sensor_site = Some(site.clone());
                        self.sensor_last_fetch = Some(Instant::now());
                        self.spawn_overlay(
                            ctx,
                            OverlaySource::Obs {
                                site: site.clone(),
                                lat: s.latitude as f64,
                                lon: s.longitude as f64,
                            },
                        );
                    }
                }
            }
        }
        if self.show_sensors
            && self.sensor_site.as_deref() == self.views[self.active].site.as_deref()
        {
            if let Some((station, (lon, lat))) = self.sensor_data.as_ref()
                .and_then(|data| data.as_ref().ok())
                .and_then(|station| station.location.map(|point| (station.station_id.clone(), point))) {
                if self.sensor_hrrr_station.as_deref() != Some(station.as_str())
                    || self.sensor_hrrr_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 600) {
                    self.sensor_hrrr_station = Some(station.clone());
                    self.sensor_hrrr_last_fetch = Some(Instant::now());
                    self.spawn_overlay(ctx, OverlaySource::SensorHrrr { station: station.clone(), lon, lat });
                }
                if self.sensor_rtma_station.as_deref() != Some(station.as_str())
                    || self.sensor_rtma_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 3600) {
                    self.sensor_rtma_station = Some(station.clone());
                    self.sensor_rtma_last_fetch = Some(Instant::now());
                    self.spawn_overlay(ctx, OverlaySource::SensorRtma { station: station.clone(), lon, lat });
                }
                if self.sensor_gfs_station.as_deref() != Some(station.as_str())
                    || self.sensor_gfs_last_fetch.is_none_or(|t| t.elapsed().as_secs() >= 3600) {
                    self.sensor_gfs_station = Some(station.clone());
                    self.sensor_gfs_last_fetch = Some(Instant::now());
                    self.spawn_overlay(ctx, OverlaySource::SensorGfs { station, lon, lat });
                }
            }
        }
        // VAD hodograph: fetch when open and the site changed or the 5-min clock elapsed.
        if self.show_hodo {
            if let Some(site) = self.views[self.active].site.clone() {
                let stale = self
                    .hodo_last_fetch
                    .is_none_or(|t| t.elapsed().as_secs() >= 300);
                let site_changed = self.hodo_site.as_deref() != Some(site.as_str());
                if stale || site_changed {
                    if site_changed {
                        self.hodo_data.clear();
                    }
                    self.hodo_last_fetch = Some(Instant::now());
                    self.spawn_overlay(ctx, OverlaySource::Vwp(site));
                }
            }
        }
        self.sync_placefiles(ctx);
        self.sync_pf_icons(ctx);
        self.refresh_open_webcam(ctx);
        self.refresh_open_dotcam(ctx);
    }
}
