//! The one action registry every surface searches: palette entries and their build.

use super::*;

impl HookEchoApp {
    pub(in crate::app) fn request_health(&self, lane: RequestLane) -> SourceHealth {
        self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .health(&lane)
    }

    pub(in crate::app) fn radar_health(&self) -> SourceHealth {
        let v = &self.views[self.active];
        radar_health_for(v, chrono::Utc::now())
    }

    pub(crate) fn palette_health(&self, action: PaletteAction) -> Option<SourceHealth> {
        use crate::render::FieldLayer as FL;
        use OverlayToggle as T;
        if let PaletteAction::ToggleField(layer) = action {
            if layer.is_pane_field() { return Some(self.request_health(RequestLane::PaneField(self.active, layer))); }
        }
        let lane = match action {
            PaletteAction::SetMoment(..) => return Some(self.radar_health()),
            PaletteAction::SetContours(k) if k != ContourKind::Off => {
                RequestLane::Feed("Model contours")
            }
            PaletteAction::ToggleField(layer)
                if matches!(
                    layer,
                    FL::GoesC13
                        | FL::GoesWaterVapor
                        | FL::GoesMidWaterVapor
                        | FL::GoesLongwaveIr
                        | FL::GoesVisible
                        | FL::GoesTrueColor
                        | FL::GoesCatalog(_)
                        | FL::Mrms
                        | FL::MrmsLowLevel
                        | FL::Mosaic
                        | FL::Rotation
                        | FL::Mesh
                        | FL::Lightning
                        | FL::AzShear
                        | FL::AzShearMid
                        | FL::Posh
                        | FL::MrmsEchoTop18
                        | FL::MrmsVil
                        | FL::MrmsCatalog(_)
                        | FL::PrecipRate
                        | FL::Qpe1h
                        | FL::Qpe3h
                        | FL::Qpe6h
                        | FL::Qpe12h
                        | FL::Qpe24h
                        | FL::Daa
                        | FL::Oha
                        | FL::Dsa
                        | FL::PrecipType
                        | FL::FlashFlood
                        | FL::SnowBands
                        | FL::Vil
                        | FL::EchoTops
                        | FL::HailSwath
                        | FL::Hca
                        | FL::Hrrr
                        | FL::UpdraftHelicity
                        | FL::SnowAnalysis
                        | FL::Snowfall
                        | FL::Smoke
                        | FL::Cape
                        | FL::Srh
                        | FL::GlobalMslp
                        | FL::GlobalHeight500
                        | FL::GlobalTemp2m
                        | FL::GlobalDewpoint2m
                        | FL::GlobalWind10m
                        | FL::GlobalPrecip
                        | FL::RtmaTemp2m
                        | FL::RtmaDewpoint2m
                        | FL::RtmaPressure
                        | FL::RtmaWindU10m
                        | FL::RtmaWindV10m
                        | FL::MrmsReflectivityTrail
                        | FL::ThunderProb
                        | FL::RefsReflectivityProb
                        | FL::GlmFed
                        | FL::ModelDiff
                ) =>
            {
                RequestLane::Field(layer)
            }
            PaletteAction::ToggleOverlay(toggle) => match toggle {
                T::AlertPanel | T::Alerts => RequestLane::Feed("Weather alerts"),
                T::StormReports if self.storm_report_frame() != DisplayedOverlayFrame::Live => {
                    let bucket = self.storm_report_frame().report_bucket()?;
                    if self.arch_lsr.contains(&bucket) { return None; }
                    let retry_at = self.arch_lsr_retry.filter(|(failed, _)| *failed == bucket)
                        .map(|(_, deadline)| deadline);
                    if self.arch_lsr_inflight != Some(bucket) && retry_at.is_none() { return None; }
                    let mut health = self.request_health(RequestLane::Feed("Archived storm reports"));
                    // This bucket has no usable data. The lane's previous success may belong to a different day.
                    health.last_success = None;
                    if let Some(deadline) = retry_at {
                        if let Some(age) = health.last_attempt {
                            health.cadence = age + deadline.saturating_duration_since(Instant::now());
                        }
                    } else {
                        health.last_failure = None;
                        health.error = None;
                    }
                    return Some(health);
                }
                T::StormReports => RequestLane::Feed("Storm reports"),
                T::Spotters => RequestLane::Feed("Spotter Network"),
                T::Metar => RequestLane::Feed("Surface observations"),
                T::Webcams => RequestLane::Feed("Webcams"),
                T::Fires => {
                    let now = Instant::now();
                    return FireLayer::BOTH.into_iter().map(|part| {
                        let mut health = self.request_health(part.lane());
                        let feed = &self.fire_refresh[part as usize];
                        health.last_success = feed.last_success.map(|t| now.saturating_duration_since(t));
                        if let (Some(next), Some(age)) = (feed.next, health.last_attempt) {
                            health.cadence = age + next.saturating_duration_since(now);
                        }
                        health
                    }).max_by_key(|h| match h.state() {
                        HealthState::Failed => 4, HealthState::Stale => 3, HealthState::Fetching => 2,
                        HealthState::Waiting => 1, HealthState::Fresh => 0,
                    });
                }
                T::Aqi => RequestLane::Feed("Air quality"),
                T::Stations => RequestLane::Feed("Live stations"),
                T::Dat => RequestLane::Feed("Damage surveys"),
                T::Gauges => RequestLane::Feed("River gauges"),
                T::Tropical => RequestLane::Feed("Tropical cyclones"),
                T::Outages => RequestLane::Feed("Power outages"),
                T::ProbSevere => RequestLane::Feed("ProbSevere"),
                T::Aviation => RequestLane::Feed("Aviation advisories"),
                T::Tfr => RequestLane::Feed("Temporary flight restrictions"),
                T::Sensors => RequestLane::Feed("Nearest station observations"),
                T::Hodo => RequestLane::Feed("VAD profile"),
                T::Cells | T::Tracks | T::ArrivalCones => RequestLane::Feed("Storm cells"),
                T::Mds => RequestLane::Feed("Mesoscale discussions"),
                T::Mping => RequestLane::Feed("mPING reports"),
                T::Pireps => RequestLane::Feed("Pilot reports"),
                T::Recon => RequestLane::Feed("Hurricane reconnaissance"),
                T::Fronts => RequestLane::Feed("Surface analysis"),
                T::Watches => RequestLane::Feed("Watch boxes"),
                T::Wind => RequestLane::Feed("Wind particles"),
                _ => return None,
            },
            PaletteAction::ToggleOutlook => RequestLane::Feed("SPC outlook"),
            _ => return None,
        };
        Some(self.request_health(lane))
    }

    /// Every layer/product/tool/window as a searchable, categorized row. Consumed by the layers
    /// panel (desktop slide-in + mobile sheet) and the Ctrl+K command palette.
    /// The action registry, rebuilt at most once a frame.
    ///
    /// Building it allocates ~150 owned strings, and up to five places render from it in the same
    /// frame (drawer, mobile sheets, legend, palette). Nothing can change it mid-frame — an
    /// action dispatched from one of those lists takes effect on the next one — so a per-frame
    /// memo is both free and honest.
    /// The command-palette action registry for this frame. Shared, not copied: the built list is
    /// a few hundred owned Strings, and several call sites want it in the same frame.
    pub(crate) fn palette_entries(&mut self) -> std::sync::Arc<[PaletteEntry]> {
        if let Some((frame, entries)) = &self.palette_cache {
            if *frame == self.frame_nr {
                return std::sync::Arc::clone(entries);
            }
        }
        let entries: std::sync::Arc<[PaletteEntry]> = self.palette_entries_build().into();
        self.palette_cache = Some((self.frame_nr, std::sync::Arc::clone(&entries)));
        entries
    }

    pub(crate) fn palette_entries_build(&mut self) -> Vec<PaletteEntry> {
        crate::prof_scope!("palette_entries");
        use crate::render::FieldLayer as FL;
        use AppWindow as W;
        use OverlayToggle as T;
        let mut out = Vec::new();
        let favorite_fields: std::collections::HashSet<String> =
            self.settings.favorite_fields.iter().cloned().collect();
        let recent_fields = self.settings.recent_fields.clone();
        // Reverse index from the live bindings, so a rebind relabels every row that shows a chip.
        let keys: Vec<(PaletteAction, String)> = crate::hotkeys::active(&self.settings)
            .iter()
            .filter_map(|b| match b.action {
                crate::hotkeys::BindableAction::Palette(p) => {
                    Some((p, crate::hotkeys::pretty(&b.shortcut)))
                }
                _ => None,
            })
            .collect();
        let mut push = |label: &str, category, desc, common, action, on| {
            // The panel groups rows by category, one collapsible per name in `CATEGORIES`. A row
            // with a category that isn't in that list draws nowhere: reachable from Ctrl+K, gone
            // from the panel. Cheaper to catch here than to notice a missing layer months later.
            debug_assert!(
                crate::ui::layers_panel::CATEGORIES.contains(&category),
                "registry row {label:?} has category {category:?}, which the panel does not draw"
            );
            out.push(PaletteEntry {
                label: label.to_string(),
                category,
                action,
                on,
                desc,
                common,
                key: keys
                    .iter()
                    .find(|(a, _)| *a == action)
                    .map(|(_, k)| k.clone()),
                health: None,
                favorite: match action {
                    PaletteAction::SetMoment(moment, relative) => favorite_fields.contains(&radar_favorite_id(moment, relative)),
                    PaletteAction::ToggleField(layer) => {
                        favorite_fields.contains(layer.stable_id())
                    }
                    _ => false,
                },
                recent: match action {
                    PaletteAction::ToggleField(layer) => recent_fields
                        .iter()
                        .position(|saved| saved == layer.stable_id()),
                    _ => None,
                },
            })
        };

        // --- Radar products (the active pane's moment). ---
        let (cur_moment, cur_srv) = {
            let v = &self.views[self.active];
            (v.moment, v.srv)
        };
        // Every product, plus the storm-relative variant of velocity.
        let rows = crate::products::PRODUCTS
            .iter()
            .map(|p| (p.moment, false, p.name, p.blurb))
            .chain([(
                Moment::Velocity,
                true,
                "Storm rotation (SRV)",
                "Velocity with the storm's own motion subtracted out",
            )]);
        let have = self.available_moments();
        for (m, srv, label, desc) in rows {
            // A product this radar doesn't send is absent, not a row that paints nothing.
            if !have[m.index()] {
                continue;
            }
            let on = cur_moment == m && (m != Moment::Velocity || cur_srv == srv);
            push(
                label,
                "Radar",
                desc,
                true,
                PaletteAction::SetMoment(m, srv),
                Some(on),
            );
        }

        // --- National / model grids. ---
        for (index, entry) in wxdata::abi::CATALOG.iter().enumerate() {
            let layer = FL::GoesCatalog(index as u8);
            push(
                entry.descriptor.display_name,
                "National",
                "Native GOES ABI channel imagery",
                false,
                PaletteAction::ToggleField(layer),
                Some(self.views[self.active].fields_on.contains(&layer)),
            );
        }
        for (index, entry) in wxdata::mrms::CATALOG.iter().enumerate() {
            let layer = FL::MrmsCatalog(index as u8);
            push(
                entry.descriptor.display_name,
                "MRMS",
                entry.description,
                false,
                PaletteAction::ToggleField(layer),
                Some(self.views[self.active].fields_on.contains(&layer)),
            );
        }
        for (layer, category, label, desc, common) in [
            (
                FL::GoesC13,
                "National",
                "GOES clean infrared (C13)",
                "Native satellite cloud-top temperatures from GOES ABI",
                true,
            ),
            (
                FL::GoesWaterVapor,
                "National",
                "GOES upper-level water vapor (C08)",
                "Native satellite moisture imagery from GOES ABI",
                true,
            ),
            (
                FL::GoesMidWaterVapor,
                "National",
                "GOES mid-level water vapor (C09)",
                "Native mid-level moisture imagery from GOES ABI",
                false,
            ),
            (
                FL::GoesLongwaveIr,
                "National",
                "GOES longwave infrared (C14)",
                "Native longwave cloud-top temperatures from GOES ABI",
                false,
            ),
            (
                FL::GoesVisible,
                "National",
                "GOES red visible (C02)",
                "Native high-resolution daytime reflectance from GOES ABI",
                true,
            ),
            (
                FL::GoesTrueColor,
                "National",
                "GOES true color",
                "Daytime natural-color satellite imagery composed from native ABI channels",
                true,
            ),
            (
                FL::Mrms,
                "MRMS",
                "National mosaic (MRMS)",
                "Every radar in the country stitched into one picture",
                true,
            ),
            (
                FL::MrmsLowLevel,
                "MRMS",
                "Low-level reflectivity (MRMS)",
                "Composite of the lowest available radar observations",
                false,
            ),
            (
                FL::Mosaic,
                "National",
                "Seamless mosaic (single-radar)",
                "Every nearby radar's own base reflectivity, stitched seamlessly",
                true,
            ),
            (
                FL::Rotation,
                "National",
                "Rotation tracks",
                "Where rotation has passed over the last hour — the tornado-track map",
                true,
            ),
            (
                FL::Mesh,
                "National",
                "Hail size (MESH)",
                "Estimated largest hail size each storm is producing",
                true,
            ),
            (
                FL::Lightning,
                "National",
                "Lightning density (CG)",
                "Ground strikes only: NLDN cloud-to-ground density, averaged over a window you \
                 pick. Pair it with satellite lightning (GLM) to see total vs cloud-to-ground.",
                true,
            ),
            (
                FL::AzShear,
                "National",
                "Rotation strength (AzShear, 0–2 km)",
                "Low-level rotation strength, right now",
                false,
            ),
            (
                FL::AzShearMid,
                "National",
                "Mid-level rotation strength (AzShear, 3–6 km)",
                "Rotation strength in the mid-levels of a storm",
                false,
            ),
            (
                FL::Posh,
                "National",
                "Severe hail probability (POSH)",
                "MRMS probability that a storm is producing severe hail",
                false,
            ),
            (
                FL::MrmsEchoTop18,
                "National",
                "Storm-top height (MRMS 18 dBZ)",
                "Height of the 18 dBZ echo top above ground",
                false,
            ),
            (
                FL::MrmsVil,
                "National",
                "Water aloft (MRMS VIL)",
                "Vertically integrated liquid from the national radar mosaic",
                false,
            ),
            (
                FL::PrecipRate,
                "National",
                "Rain rate",
                "How hard it is coming down right now, rather than how much has fallen",
                false,
            ),
            (
                FL::Qpe1h,
                "National",
                "Rain so far, 1 hour (QPE)",
                "How much rain has fallen in the last hour",
                false,
            ),
            (
                FL::Qpe3h,
                "National",
                "Rain so far, 3 hours (QPE)",
                "How much rain has fallen in the last three hours",
                false,
            ),
            (
                FL::Qpe6h,
                "National",
                "Rain so far, 6 hours (QPE)",
                "How much rain has fallen in the last six hours",
                false,
            ),
            (
                FL::Qpe12h,
                "National",
                "Rain so far, 12 hours (QPE)",
                "How much rain has fallen in the last 12 hours",
                false,
            ),
            (
                FL::Qpe24h,
                "National",
                "Rain so far, 24 hours (QPE)",
                "How much rain has fallen in the last day",
                false,
            ),
            (
                FL::PrecipType,
                "National",
                "Rain or snow (precip type)",
                "Rain, snow, sleet or freezing rain at the surface",
                false,
            ),
            (
                FL::FlashFlood,
                "National",
                "Flash-flood rarity (FLASH ARI)",
                "How rare this much rain is here — flash-flood risk",
                false,
            ),
            (
                FL::HailSwath,
                "National",
                "Hail swaths",
                "Where hail has fallen — over the past day, or a window you pick",
                false,
            ),
            (
                FL::ThunderProb,
                "Models",
                "Chance of thunder (NBM)",
                "The National Blend's calibrated probability of a thunderstorm in the hour you \
                 have scrubbed to — a forecast, not a detection",
                false,
            ),
            (
                FL::RefsReflectivityProb,
                "Models",
                "Storm reflectivity probability (REFS)",
                "Neighborhood chance of exceeding a selected reflectivity threshold from 10 to 50 dBZ",
                false,
            ),
            (
                FL::SnowBands,
                "National",
                "Snow bands",
                "Snow organised into a line — the squall that whites out a road in two minutes, \
                 cut out of the national mosaic",
                false,
            ),
            (
                FL::Vil,
                "Radar site",
                "Water aloft (VIL, L3)",
                "Level III water content from the selected radar",
                false,
            ),
            (
                FL::Daa,
                "Radar site",
                "Digital Accumulation Array (DAA)",
                "One-hour digital precipitation accumulation from the selected radar",
                false,
            ),
            (
                FL::Dsa,
                "Radar site",
                "Storm Total Precipitation (DSA)",
                "Digital storm-total precipitation from the selected radar",
                false,
            ),
            (
                FL::Oha,
                "Radar site",
                "1 Hour Precip Total (OHA)",
                "Sixteen precipitation bands from the selected radar; values are band lower bounds",
                false,
            ),
            (
                FL::EchoTops,
                "Radar site",
                "Storm-top height (echo tops, L3)",
                "Level III echo-top height from the selected radar",
                false,
            ),
            (
                FL::Hca,
                "Radar site",
                "What the radar is seeing (hydrometeor class, L3)",
                "Level III hydrometeor classification from the selected radar",
                false,
            ),
            (
                FL::GlmFed,
                "National",
                "Lightning flashes (GLM)",
                "Where the satellite flashes are densest \u{2014} the total-lightning field                  behind the individual dots, and where a lightning jump shows up first.",
                false,
            ),
            (
                FL::CompositeLocal,
                "Radar",
                "Composite reflectivity",
                "The strongest echo anywhere above each point, not just what this tilt cuts through",
                false,
            ),
            (
                FL::VilLocal,
                "Radar",
                "Water aloft (VIL, derived)",
                "Water held aloft, computed from this volume \u{2014} works in archive replay",
                false,
            ),
            (
                FL::VilDensity,
                "Radar",
                "Hail signal (VIL density, derived)",
                "Water aloft per unit storm depth \u{2014} high values mean large hail",
                false,
            ),
            (
                FL::EtopLocal,
                "Radar",
                "Storm-top height (echo tops, derived)",
                "Storm-top height at a threshold you pick, from this volume",
                false,
            ),
            (
                FL::HailMehs,
                "Radar",
                "Max hail size (MEHS, derived)",
                "Largest hail this storm can be making, from the volume aloft (live only)",
                false,
            ),
            (
                FL::HailPosh,
                "Radar",
                "Severe-hail chance (POSH, derived)",
                "Odds this storm is producing hail an inch or larger (live only)",
                false,
            ),
            (
                FL::GlobalMslp,
                "Models",
                "Surface pressure (MSLP)",
                "Surface pressure worldwide — GFS or ECMWF, your pick in Layer options",
                false,
            ),
            (
                FL::GlobalHeight500,
                "Models",
                "Upper-level pattern (500 hPa height)",
                "The steering flow: where the troughs and ridges are, worldwide",
                false,
            ),
            (
                FL::GlobalTemp2m,
                "Models",
                "Surface temperature (2 m)",
                "Surface temperature worldwide",
                false,
            ),
            (
                FL::GlobalDewpoint2m,
                "Models",
                "Surface dewpoint (2 m)",
                "How much moisture the air is carrying, worldwide",
                false,
            ),
            (
                FL::GlobalWind10m,
                "Models",
                "East–west wind (10 m)",
                "Eastward wind component (U) in knots. Negative values point west.",
                false,
            ),
            (
                FL::GlobalPrecip,
                "Models",
                "Moisture in the air column",
                "Total water vapor in the air column, in millimeters",
                false,
            ),
            (
                FL::RtmaTemp2m,
                "Analysis",
                "RTMA surface temperature",
                "NOAA real-time 2 m temperature analysis",
                false,
            ),
            (
                FL::RtmaDewpoint2m,
                "Analysis",
                "RTMA surface dewpoint",
                "NOAA real-time 2 m dewpoint analysis",
                false,
            ),
            (
                FL::RtmaPressure,
                "Analysis",
                "RTMA surface pressure",
                "NOAA real-time surface pressure analysis",
                false,
            ),
            (
                FL::RtmaWindU10m,
                "Analysis",
                "RTMA west/east wind",
                "NOAA real-time 10 m U-wind analysis",
                false,
            ),
            (
                FL::RtmaWindV10m,
                "Analysis",
                "RTMA south/north wind",
                "NOAA real-time 10 m V-wind analysis",
                false,
            ),
            (
                FL::MrmsReflectivityTrail,
                "Radar",
                "Reflectivity trail (MRMS)",
                "Moving-window maximum reflectivity with configurable threshold and age",
                false,
            ),
            (
                FL::ModelDiff,
                "Models",
                "Model difference",
                "Where two models disagree \u{2014} pick the field in layer options",
                false,
            ),
            (
                FL::Hrrr,
                "Models",
                "HRRR future radar",
                "Forecast radar picture for the next 18 hours (not observed)",
                true,
            ),
            (
                FL::UpdraftHelicity,
                "Models",
                "Future rotation tracks",
                "Where storms are forecast to rotate \u{2014} scrub the timeline to extend the swath",
                true,
            ),
            (
                FL::SnowAnalysis,
                "National",
                "Snowfall analysis",
                "How much snow actually fell \u{2014} pick the window in layer options",
                false,
            ),
            (
                FL::Snowfall,
                "Models",
                "Forecast snowfall",
                "How much snow is forecast to pile up \u{2014} scrub the timeline to add hours",
                false,
            ),
            (
                FL::Smoke,
                "Models",
                "Wildfire smoke",
                "Forecast smoke near the ground, from active fires",
                false,
            ),
            (
                FL::Cape,
                "Models",
                "Storm fuel (CAPE)",
                "How much fuel the atmosphere has for storms",
                false,
            ),
            (
                FL::Srh,
                "Models",
                "Storm spin (SRH)",
                "How much spin the wind profile can feed a storm",
                false,
            ),
        ] {
            let on = self.views[self.active].fields_on.contains(&layer);
            push(
                label,
                category,
                desc,
                common,
                PaletteAction::ToggleField(layer),
                Some(on),
            );
        }
        for k in ContourKind::ALL {
            let label = format!("Contours: {}", k.display_label(self.settings.temp_unit));
            let on = self.contour_kind == k;
            push(
                &label,
                "Models",
                "Draw this forecast field as labeled contour lines",
                false,
                PaletteAction::SetContours(k),
                Some(on),
            );
        }

        // --- Severe / obs / reference toggles. ---
        for (t, category, label, desc, common) in [
            (
                T::Cells,
                "Severe",
                "Storm cells",
                "Mark each storm the radar is tracking",
                true,
            ),
            (
                T::Alerts,
                "Severe",
                "Alerts (NWS · EU · Canada)",
                "Official warning and watch polygons",
                true,
            ),
            (
                T::Couplets,
                "Severe",
                "Rotation couplets",
                "Flag tight rotation that could produce a tornado",
                true,
            ),
            (
                T::Tbss,
                "Severe",
                "Hail spikes (TBSS)",
                "Flag three-body scatter spikes \u{2014} near-proof of large hail in the core \
                 they point away from",
                false,
            ),
            (
                T::ZdrColumns,
                "Severe",
                "ZDR columns",
                "Flag rain carried above the freezing level \u{2014} an updraft proxy that \
                 deepens before a storm intensifies",
                false,
            ),
            (
                T::Tds,
                "Severe",
                "Debris detection (TDS)",
                "Flag lofted debris — a tornado is likely on the ground",
                true,
            ),
            (
                T::StormReports,
                "Severe",
                "Storm reports (LSR)",
                match self.storm_report_frame() {
                    DisplayedOverlayFrame::Live => "Ground reports from the last six hours",
                    DisplayedOverlayFrame::WaitingForScan => "Waiting for the archived radar scan",
                    frame => match frame.report_bucket() {
                        Some(b) if self.arch_lsr.contains(&b) =>
                            if self.active_storm_reports().is_empty() { "No reports in the six hours through this scan" }
                            else { "Ground reports from the six hours through this scan" },
                        Some(b) if self.arch_lsr_retry.is_some_and(|(failed, _)| failed == b) =>
                            "Archived storm reports unavailable. Retrying when enabled.",
                        _ => "Load ground reports for this archived radar scan",
                    },
                },
                true,
            ),
            (
                T::AlertPanel,
                "Severe",
                "Active alerts list",
                "Every alert in view, worst first (the sidebar's Alerts tab)",
                true,
            ),
            (
                T::Tracks,
                "Severe",
                "Projected storm tracks (SCIT)",
                "Where each tracked storm is projected to go",
                false,
            ),
            (
                T::ArrivalCones,
                "Severe",
                "Arrival-time cones",
                "When a storm is expected to reach points downstream",
                false,
            ),
            (
                T::Nowcast,
                "Severe",
                "Nowcast (echo extrapolation)",
                "Short-range radar forecast by sliding echoes forward",
                false,
            ),
            (
                T::LocalTracks,
                "Severe",
                "Local cell tracks (radar-derived)",
                "Cell motion computed here from reflectivity, with 15- and 30-minute \
                 extrapolation \u{2014} for sites and networks with no Level 3 storm-cell table. \
                 Needs a few volumes in the loop before it has motion to show.",
                false,
            ),
            (
                T::Watches,
                "Severe",
                "Watch boxes",
                "SPC tornado and severe thunderstorm watches in effect",
                false,
            ),
            (
                T::Mds,
                "Severe",
                "Mesoscale discussions",
                "SPC's notes on where watches may be issued next",
                false,
            ),
            (
                T::ProbSevere,
                "Severe",
                "Severe probability (ProbSevere)",
                "Per-storm probability of severe weather, from NOAA/CIMSS",
                false,
            ),
            (
                T::Metar,
                "Obs",
                "Surface obs (METAR)",
                "Temperature, dewpoint and wind at airports",
                true,
            ),
            (
                T::Webcams,
                "Obs",
                "Weather & highway cameras",
                "FAA airports and public Caltrans highway cameras, plus Windy webcams with a key in Settings",
                false,
            ),
            (
                T::Fires,
                "Severe",
                "Wildfires (WFIGS)",
                "Active fire perimeters and incident points from the interagency fire feed",
                false,
            ),
            (
                T::Aqi,
                "Obs",
                "Air quality (AirNow)",
                "EPA AQI at every monitor in view \u{2014} needs a free AirNow key in Settings",
                false,
            ),
            (
                T::Stations,
                "Obs",
                "Live station cards",
                "Cameras and live telemetry from surface stations, one floating card each",
                false,
            ),
            (
                T::Dat,
                "Obs",
                "Damage surveys (NWS DAT)",
                "What the survey crews found on the ground, rated point by point",
                false,
            ),
            (
                T::Spotters,
                "Obs",
                "Spotter Network",
                "Live positions of storm spotters near the radar",
                true,
            ),
            (
                T::Gauges,
                "Obs",
                "River gauges (NWPS)",
                "River levels and flood stage",
                false,
            ),
            (
                T::Sensors,
                "Obs",
                "Sensor dashboard",
                "Current conditions and 24-hour trends at the nearest station",
                false,
            ),
            (
                T::Hodo,
                "Obs",
                "Wind with height (VAD hodograph)",
                "How the wind turns with height above the radar",
                false,
            ),
            (
                T::Tropical,
                "Obs",
                "Tropical (NHC) · always on",
                "Always on — hurricane tracks and forecast cones on web and desktop",
                false,
            ),
            (
                T::Outages,
                "Severe",
                "Power outages (ODIN)",
                "Customers without power by county, from DOE/ORNL \u{2014} participating \
                 utilities only, so a blank county may just be an unreporting one",
                false,
            ),
            (
                T::Mping,
                "Obs",
                "Crowd reports (mPING)",
                "What people outside say is falling: rain, snow, sleet, freezing rain",
                false,
            ),
            (
                T::Pireps,
                "Obs",
                "Pilot reports (PIREPs)",
                "What pilots actually flew through: turbulence, icing, cloud tops",
                false,
            ),
            (
                T::Recon,
                "Obs",
                "Recon flight track",
                "Hurricane-hunter observations: flight-level and surface wind, measured",
                false,
            ),
            (
                T::Aviation,
                "Obs",
                "Aviation (SIGMET/AIRMET)",
                "Hazard areas for pilots: turbulence, icing, low ceilings",
                false,
            ),
            (
                T::Tfr,
                "Reference",
                "Flight restrictions (TFR)",
                "Airspace you may not fly through: fires, stadiums, VIP movements, launches",
                false,
            ),
            (
                T::Blockage,
                "Reference",
                "Beam blockage (terrain)",
                "Shade where terrain cuts into this tilt's beam \u{2014} the radar's blind spots",
                false,
            ),
            (
                T::RadarSites,
                "Reference",
                "Radar sites",
                "Show every NEXRAD site; click one to switch radars",
                true,
            ),
            (
                T::Wind,
                "Models",
                "Wind (animated)",
                "HRRR 10 m wind as drifting particles \u{2014} forecast output, CONUS only",
                true,
            ),
            (
                T::GlmLightning,
                "Severe",
                "Satellite lightning (GLM)",
                "Total lightning (optical) — every flash the GOES mapper sees, in-cloud included, \
                 fading as it ages. The CG density layer is the ground-strike half.",
                true,
            ),
            (
                T::Strikes,
                "Severe",
                "Lightning strikes (MQTT)",
                "Ground strikes republished onto your own MQTT broker \u{2014} needs a relay or a \
                 Home Assistant rebroadcast and the strikes topic set in Settings. Nothing is \
                 fetched from a strike network by the app itself.",
                true,
            ),
            (
                T::Fronts,
                "Reference",
                "Surface fronts (H/L)",
                "The cold, warm and stationary fronts from the national weather map",
                true,
            ),
            (
                T::RangeRings,
                "Reference",
                "Range rings",
                "Distance rings around the radar, every 50 km",
                true,
            ),
            (
                T::ScanBoundary,
                "Reference",
                "Live scan boundary",
                "Boundary at the farthest gate of the radar scan on screen",
                true,
            ),
            (
                T::LinkCameras,
                "Reference",
                "Link pane cameras",
                "Pan and zoom every pane together",
                false,
            ),
            (
                T::LinkTimes,
                "Reference",
                "Link pane times",
                "Scrub every pane to the same valid time",
                false,
            ),
            (
                T::LockSourceFrame,
                "Reference",
                "Lock exact radar source frame",
                "Use the identical radar object across linked panes when available",
                false,
            ),
            (
                T::MiniLoop,
                "Reference",
                "Mini loop window",
                // Honest about the caveat rather than promising something the compositor will
                // not do — see `mini_loop_viewport`.
                if cfg!(unix) && std::env::var_os("WAYLAND_DISPLAY").is_some() {
                    "A small window showing the active pane (Wayland cannot keep it on top)"
                } else {
                    "A small always-on-top window showing the active pane"
                },
                false,
            ),
        ] {
            let on = *self.overlay_flag(t);
            push(
                label,
                category,
                desc,
                common,
                PaletteAction::ToggleOverlay(t),
                Some(on),
            );
            if t == T::Spotters {
                push(
                    "Spotter Network settings",
                    "Obs",
                    "Choose active report window and distance from the selected radar",
                    false,
                    PaletteAction::OpenSpotterSettings,
                    None,
                );
            }
        }
        push(
            "SPC convective outlook",
            "Severe",
            "Storm Prediction Center severe-weather risk areas",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.outlook_day != 0),
        );
        push(
            "SPC fire-weather outlook",
            "Severe",
            "Public NOAA fire-weather conditions and dry-thunderstorm outlooks",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.fire_weather_day != 0),
        );
        push(
            "Climate outlook (CPC)",
            "National",
            "Public NOAA CPC temperature and precipitation outlooks",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.cpc_period.is_some()),
        );
        push(
            "Winter snow probability",
            "Severe",
            "NOAA WPC Day 1–3 chance of at least 4 inches of snow in 24 hours",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.winter_snow_day != 0),
        );
        push(
            "Winter ice probability",
            "Severe",
            "NOAA WPC Day 1–3 chance of at least 0.25 inches of ice in 24 hours",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.winter_ice_day != 0),
        );
        push(
            "Excessive rainfall outlook",
            "Severe",
            "NOAA WPC Day 1–5 flash-flood risk areas",
            true,
            PaletteAction::OpenOutlooks,
            Some(self.filters.ero_day != 0),
        );
        push(
            "Map settings",
            "Reference",
            "Active pane palettes, display smoothing, precision and globe projection",
            true,
            PaletteAction::OpenMapSettings,
            None,
        );
        push(
            "Cycle basemap",
            "Reference",
            "Switch the map underneath the radar",
            true,
            PaletteAction::CycleBasemap,
            None,
        );
        push(
            "Open this view in Windy",
            "Reference",
            "Open windy.com in your browser, looking at the same place",
            true,
            PaletteAction::OpenInWindy,
            None,
        );
        push(
            "Copy link to this view",
            "Reference",
            "Share all panes, products, layers and linked times; live stays live",
            true,
            PaletteAction::CopyViewLink,
            None,
        );
        push(
            "Share live view",
            "Reference",
            "Share all panes and layers with the newest available data",
            true,
            PaletteAction::CopyLiveSceneLink,
            None,
        );
        push(
            "Share this exact time",
            "Reference",
            "Share all panes pinned to their displayed time",
            true,
            PaletteAction::CopyExactSceneLink,
            None,
        );
        push(
            "Save workspace",
            "Reference",
            "Remember this pane layout \u{2014} sites, products, tilts, overlays \u{2014} to restore later",
            true,
            PaletteAction::SaveWorkspace,
            None,
        );
        push(
            "Export case manifest",
            "Reference",
            "Save this workspace, selected times, and exact radar source objects",
            true,
            PaletteAction::ExportCase,
            None,
        );
        push(
            "Export case report",
            "Reference",
            "Save a readable report with exact source objects and an embedded manifest",
            true,
            PaletteAction::ExportCaseReport,
            None,
        );
        push(
            "Export detector history",
            "Reference",
            "Save versioned detector thresholds, reason codes, contributing gates and scores over time",
            false,
            PaletteAction::ExportDetectorHistory,
            None,
        );
        push(
            "Open case manifest",
            "Reference",
            "Restore a portable HookEcho case manifest",
            true,
            PaletteAction::ImportCase,
            None,
        );
        push("Undo workspace action", "Reference", "Restore a closed pane, deleted marker, or replaced layout", !self.undo_history.is_empty(), PaletteAction::UndoWorkspaceAction, None);
        push("Save diagnostics", "Reference", "Export performance and source-health measurements", true, PaletteAction::SaveDiagnostics, None);
        for (i, ws) in self.settings.workspaces.iter().enumerate() {
            push(
                &format!("Workspace: {}", ws.name),
                "Reference",
                "Restore this saved pane layout",
                true,
                PaletteAction::ApplyWorkspace(i),
                None,
            );
        }
        push(
            "Mute audio alerts",
            // "Tools", not "Alerts": there is no Alerts group in the panel, and a row filed under
            // one draws nowhere — reachable from Ctrl+K and invisible everywhere else. The debug
            // assertion in `push` caught it; a debug build panicked at startup.
            "Tools",
            "Silence every chime and spoken warning without changing your sound choices",
            true,
            PaletteAction::ToggleMute,
            Some(self.settings.mute_alerts),
        );
        push(
            "Layers panel",
            "Reference",
            "The floating panel \u{2014} close it and nothing covers the map",
            false,
            PaletteAction::TogglePanel,
            Some(self.panel_open),
        );
        push(
            "About HookEcho",
            "Reference",
            "Version, links, and whether a newer release is out",
            false,
            PaletteAction::OpenWindow(AppWindow::About),
            None,
        );

        // --- Tools, windows, panes. ---
        let tool = self.tool;
        for (t, label, desc, common) in [
            (
                MapTool::Interrogate,
                "Tool: Interrogate",
                "Click anywhere to read the exact radar value",
                true,
            ),
            (
                MapTool::BoxZoom,
                "Zoom to area",
                "Drag from one corner to the opposite corner. Shortcut: Shift+drag",
                true,
            ),
            (
                MapTool::Measure,
                "Tool: Measure",
                "Drag to measure distance and bearing",
                true,
            ),
            (
                MapTool::StormTrack,
                "Tool: Manual storm track",
                "Place a storm center and projected endpoint, then edit motion and cone",
                true,
            ),
            (
                MapTool::RegionStats,
                "Tool: Area statistics",
                "Select two corners for native-value statistics and a histogram",
                false,
            ),
            (
                MapTool::Marker,
                "Tool: Drop marker",
                "Save a place — home, work, where you're headed",
                true,
            ),
            (
                MapTool::Forecast,
                "Tool: Point forecast",
                "Tap anywhere for that spot's 7-day and hourly forecast",
                true,
            ),
            (
                MapTool::Sounding,
                "Tool: Sounding",
                "Click a point for the model profile plus the nearest balloon sounding",
                false,
            ),
            (
                MapTool::CrossSection,
                "Tool: Cross-section",
                "Drag a line to slice the storm vertically",
                false,
            ),
            (
                MapTool::Chase,
                "Tool: Set chase location",
                "Tell the app where you are, for the chase readout",
                false,
            ),
            (
                MapTool::Route,
                "Tool: Plan route",
                "Click a start, optional waypoints, and destination",
                true,
            ),
            (
                MapTool::Climatology,
                "Tool: Tornado climatology",
                "How often tornadoes have hit this spot historically",
                false,
            ),
            (
                MapTool::AlertZone,
                "Tool: Watch zone",
                "Draw an area that alerts when a warning polygon touches it",
                false,
            ),
            (
                MapTool::Draw,
                "Tool: Draw",
                "Scribble on the map — circle the storm you're talking about",
                false,
            ),
        ] {
            push(
                label,
                "Tools",
                desc,
                common,
                PaletteAction::Tool(t),
                Some(tool == t),
            );
        }
        push(
            "Export area statistics",
            "Tools",
            "Save the selected field area's native-value summary and histogram as CSV",
            false,
            PaletteAction::ExportRegionStats,
            None,
        );
        for (w, label, desc, common) in [
            (
                W::Site,
                "Radar site…",
                "Pick which radar you're watching",
                true,
            ),
            (
                W::Settings,
                "Settings…",
                "Theme, units, time display, alert sounds",
                true,
            ),
            (
                W::Markers,
                "Location markers…",
                "Manage your saved places and their alerts",
                false,
            ),
            (
                W::Events,
                "Event library…",
                "Jump to a famous storm and watch it replay",
                false,
            ),
            (
                W::ChaseReplay,
                "Chase replay\u{2026}",
                "Drive a recorded chase again, with the radar as it was",
                false,
            ),
            (
                W::StormChasers,
                "Storm chasers…",
                "Browse reported chaser positions, warning areas and shared stream links",
                false,
            ),
            (
                W::PublicStreams,
                "Public camera streams\u{2026}",
                "Browse live Caltrans highway cameras in view, including those inside warnings",
                false,
            ),
            (
                W::CameraReplay,
                "Camera replay…",
                "Compare timestamped camera stills with a displayed radar scan",
                false,
            ),
            (
                W::Digest,
                "Storm digest…",
                "A plain-language summary of what's happening now",
                false,
            ),
            (
                W::Afd,
                "Forecast discussion (AFD)…",
                "What the local forecast office is writing",
                false,
            ),
            (
                W::Placefiles,
                "Placefile manager…",
                "Add GRLevelX placefile overlays",
                false,
            ),
            (
                W::LayerManager,
                "Layer manager…",
                "Reorder and set opacity for every layer",
                false,
            ),
            (
                W::Palettes,
                "Color-table editor…",
                "Change the colors a product is drawn with",
                false,
            ),
            (
                W::StormTable,
                "Storm attributes…",
                "Every tracked storm in one sortable table \u{2014} hail size, tops, rotation",
                true,
            ),
            (
                W::AlertRules,
                "Alert rules\u{2026}",
                "Tell the app what is worth interrupting you for",
                false,
            ),
            (
                W::Help,
                "Help \u{2014} shortcuts, glossary, tour\u{2026}",
                "What a TDS, a hail spike or a ZDR column actually is, and every keyboard shortcut",
                false,
            ),
            (
                W::Verify,
                "Warning verification…",
                "Score an office's warnings against what actually happened",
                false,
            ),
            (
                W::Cappi,
                "Constant-height slice (CAPPI)…",
                "See the storm at one constant altitude",
                false,
            ),
            (
                W::Volume3d,
                "3D volume…",
                "Rotate the storm in three dimensions",
                false,
            ),
            (
                W::Climatology,
                "Tornado climatology…",
                "Historical tornado tracks for this area",
                false,
            ),
            (
                W::Setup,
                "Set up again…",
                "Pick your home radar again",
                false,
            ),
            (
                W::Tour,
                "Take the tour…",
                "A 60-second walk through the app's controls",
                false,
            ),
        ] {
            // The raymarch samples a `texture_3d<u32>`, which WebGL2 does not guarantee; on wasm
            // the entry would open a black window.
            // ponytail: revisit when the web build is webgpu-only.
            if cfg!(target_arch = "wasm32") && w == W::Volume3d {
                continue;
            }
            let on = None;
            push(
                label,
                if w == W::Settings {
                    "Settings"
                } else {
                    "Tools"
                },
                desc,
                common,
                PaletteAction::OpenWindow(w),
                on,
            );
        }
        push("Compare raw / corrected velocity", "Tools", "Two linked panes of the same scan, with raw and corrected velocity", true, PaletteAction::CompareVelocity, None);
        push(
            "Compare 4 tilts",
            "Tools",
            "Four panes of this product at four heights, cameras linked",
            true,
            PaletteAction::AllTilts,
            None,
        );
        for (index, label, desc) in [
            (0, "Tornado analysis", "Reflectivity, storm-relative velocity, CC and ZDR in linked panes"),
            (1, "Hail analysis", "Reflectivity, ZDR, CC, KDP and MRMS hail size"),
            (2, "Mesoscale analysis", "Surface moisture, CAPE, SRH and satellite"),
            (3, "Forecast comparison", "HRRR, MRMS, global precipitation and satellite"),
        ] {
            push(label, "Tools", desc, false, PaletteAction::ApplyAnalystPreset(index), None);
        }
        let panes = self.views.len();
        for n in [1usize, 2, 4] {
            push(
                &format!("{n} pane{}", if n == 1 { "" } else { "s" }),
                "Tools",
                "Split the window to watch several radars or products at once",
                false,
                PaletteAction::SetPanes(n),
                Some(panes == n),
            );
        }
        push(
            "Reload",
            "Tools",
            "Fetch the latest data again",
            true,
            PaletteAction::Reload,
            None,
        );
        push(
            "Jump to live",
            "Tools",
            "Snap back to the newest scan",
            true,
            PaletteAction::GoLive,
            None,
        );
        push(
            "Instant replay (DVR)",
            "Tools",
            "Replay the scans already in memory",
            false,
            PaletteAction::InstantReplay,
            None,
        );
        for entry in &mut out {
            if entry.on == Some(true) {
                entry.health = self.palette_health(entry.action);
            }
        }
        out
    }
}


fn radar_health_for(view: &MapView, now: DateTime<Utc>) -> SourceHealth {
    let age = view.presented_time().and_then(|time| (now - time).to_std().ok());
    let painted_site = view.painted_frame_details().and_then(|frame| frame["site"].as_str());
    let requested = view.site.as_deref();
    let mut source = requested.map_or_else(|| "Radar".to_owned(), |site| format!("{site} radar"));
    if let Some(painted) = painted_site.filter(|site| Some(*site) != requested) {
        source.push_str(&format!(" · showing {painted}"));
    }
    SourceHealth {
        source,
        fetching: view.loading,
        last_attempt: view.last_poll.map(|time| time.elapsed()),
        last_success: view.last_radar_receipt.map(|time| time.elapsed()),
        data_age: age,
        last_failure: view.error.as_ref().map(|_| Duration::ZERO),
        error: view.error.clone(),
        freshness_window: Duration::from_secs(120),
        cadence: Duration::from_secs(120),
        successes: u64::from(view.last_radar_receipt.is_some()),
        failures: u64::from(view.error.is_some()),
    }
}

#[cfg(test)]
#[test]
fn radar_health_distinguishes_archive_age_from_recent_receipt_and_station_switch() {
    let mut view = MapView::new(Some("KFWS".into()), crate::render::mercator::Camera::at_lonlat(-97.0, 33.0, 8.0));
    let archive = DateTime::from_timestamp(1_300_000_000, 0).unwrap();
    let now = archive + chrono::Duration::days(1000);
    use nexrad_model::data::{PulseWidth, VolumeCoveragePattern};
    let vcp = VolumeCoveragePattern::new(
        212, 0, 0.5, PulseWidth::Short, false, 0, false, 0, false, false, 0, false, false, vec![],
    );
    view.show_volume(Arc::new(wxdata::level2::Scan::new(vcp, Vec::new())), "KFWS-fixture".into(), archive);
    view.stage_presentation(921);
    view.acknowledge_presentation(921);
    view.last_radar_receipt = Some(Instant::now());
    let health = radar_health_for(&view, now);
    assert_eq!(health.data_age, Some(Duration::from_secs(1000 * 86_400)));
    assert!(health.last_success.unwrap() < Duration::from_secs(1));
    view.site = Some("KTLX".into());
    view.begin_station_switch();
    let health = radar_health_for(&view, now);
    assert_eq!(health.source, "KTLX radar · showing KFWS");
    assert!(health.last_success.is_none());
}
