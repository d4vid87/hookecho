use super::*;

impl OverlaySource {
    pub(super) fn identity(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        // Debug includes every selector carried by the enum. Hash immediately so credentials and
        // private coordinates never enter request state, health UI, or diagnostics.
        format!("{self:?}").hash(&mut hash);
        hash.finish()
    }

    pub(super) fn lane(&self) -> RequestLane {
        use crate::render::FieldLayer as FL;
        match self {
            Self::Alerts(..) => RequestLane::Feed("Weather alerts"),
            Self::Mds => RequestLane::Feed("Mesoscale discussions"),
            Self::Watches => RequestLane::Feed("Watch boxes"),
            Self::Wssi(..) => RequestLane::Feed("Winter storm severity"),
            Self::WinterProb(_, wxdata::winter_prob::Kind::Snow) => RequestLane::Feed("Winter snow probability"),
            Self::WinterProb(_, wxdata::winter_prob::Kind::Ice) => RequestLane::Feed("Winter ice probability"),
            Self::Ero(..) => RequestLane::Feed("Excessive rainfall outlook"),
            Self::EroIssues => RequestLane::Feed("Rainfall outlook archive"),
            Self::Mping(..) => RequestLane::Feed("mPING reports"),
            Self::Pireps(..) => RequestLane::Feed("Pilot reports"),
            Self::Recon => RequestLane::Feed("Hurricane reconnaissance"),
            Self::Outlook(..) => RequestLane::Feed("SPC outlook"),
            Self::FireWeather(..) => RequestLane::Feed("SPC fire weather"),
            Self::Cpc(..) => RequestLane::Feed("CPC outlook"),
            Self::Cells(..) => RequestLane::Feed("Storm cells"),
            Self::Placefile(url) => RequestLane::Placefile(url.clone()),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Plugin(key, ..) => RequestLane::Placefile(key.clone()),
            Self::Field(layer, ..)
            | Self::MrmsHistory(layer, ..)
            | Self::Env(layer, ..)
            | Self::HrrrLayer(layer, ..)
            | Self::Global(layer, ..)
            | Self::Rtma(layer, ..) => RequestLane::Field(*layer),
            Self::MrmsMeasurement(layer, ..) => RequestLane::MrmsMeasurement(*layer),
            Self::GefsDistribution(..) => RequestLane::Feed("GEFS plume"),
            Self::GefsPostage(..) => RequestLane::Feed("GEFS postage stamps"),
            Self::ModelDiff(..) => RequestLane::Field(FL::ModelDiff),
            Self::RefsProbability(..) => RequestLane::Field(FL::RefsReflectivityProb),
            Self::Mosaic(..) => RequestLane::Field(FL::Mosaic),
            Self::Hrrr(..) => RequestLane::Field(FL::Hrrr),
            Self::HrrrLoop(..) => national_loop::LANE,
            Self::Snow(..) => RequestLane::Field(FL::SnowAnalysis),
            Self::SnowBands => RequestLane::Field(FL::SnowBands),
            Self::StormReports(Some(_)) => RequestLane::Feed("Archived storm reports"),
            Self::StormReports(None) => RequestLane::Feed("Storm reports"),
            Self::Spotters => RequestLane::Feed("Spotter Network"),
            Self::RadarSiteStatus => RequestLane::Feed("NWS radar station status"),
            Self::ProbSevere => RequestLane::Feed("ProbSevere"),
            Self::Fronts => RequestLane::Feed("Surface analysis"),
            Self::JetStream => jet_stream::LANE,
            Self::GoesAbi(pane, layer, ..) => RequestLane::PaneField(*pane, *layer),
            Self::GoesRgb(pane, ..) => RequestLane::PaneField(*pane, crate::render::FieldLayer::GoesTrueColor),
            Self::L3Grid(pane, layer, ..) => RequestLane::PaneField(*pane, *layer),
            Self::FreezingLevels(site, ..) => RequestLane::FreezingLevels(site.clone()),
            Self::Obs { .. } => RequestLane::Feed("Nearest station observations"),
            Self::SensorHrrr { .. } => RequestLane::Feed("HRRR station temperature"),
            Self::SensorRtma { .. } => RequestLane::Feed("RTMA station temperature"),
            Self::SensorGfs { .. } => RequestLane::Feed("GFS station temperature"),
            Self::PointHrrr { .. } => RequestLane::Feed("HRRR selected-point temperature"),
            Self::PointRtma { .. } => RequestLane::Feed("RTMA selected-point temperature"),
            Self::PointGfs { .. } => RequestLane::Feed("GFS selected-point temperature"),
            Self::Vwp(..) => RequestLane::Feed("VAD profile"),
            Self::ArchiveWarnings(_, slot) => RequestLane::ArchiveWarnings(*slot),
            Self::Aviation => RequestLane::Feed("Aviation advisories"),
            Self::Tfr(..) => RequestLane::Feed("Temporary flight restrictions"),
            Self::Metar(..) => RequestLane::Feed("Surface observations"),
            Self::Webcams(..) => RequestLane::Feed("Webcams"),
            Self::Fires(part, _) => part.lane(),
            Self::Aqi(..) => RequestLane::Feed("Air quality"),
            Self::Stations { .. } => RequestLane::Feed("Live stations"),
            Self::Ppef => RequestLane::Feed("Electric field"),
            Self::DotCams(..) => RequestLane::Feed("Highway cameras"),
            Self::Mill(..) => RequestLane::Feed("Field mill"),
            Self::Dat(..) => RequestLane::Feed("Damage surveys"),
            Self::Gauges(..) => RequestLane::Feed("River gauges"),
            Self::Contours(..) | Self::AnalysisContours(..) => RequestLane::Feed("Contours"),
            Self::Outages => RequestLane::Feed("Power outages"),
            Self::Tropical(..) => RequestLane::Feed("Tropical cyclones"),
            Self::Wind(..) => RequestLane::Feed("Wind particles"),
        }
    }

    async fn fetch(
        self, http: &reqwest::Client, display_cap: usize, preview_alerts: impl Fn(&[GeoFeature]),
    ) -> anyhow::Result<OverlayMsg> {
        Ok(match self {
            OverlaySource::Alerts(points, bounds, enabled_optional, saved_canada) => {
                let excluded: Vec<_> = alerts::OPTIONAL_EVENTS.into_iter()
                    .filter(|event| !alerts::event_enabled(event, &enabled_optional)).collect();
                let canada = saved_canada || wxdata::eccc::in_view(bounds);
                let europe = !wxdata::meteoalarm::countries_in_view(bounds).is_empty();
                // These feeds have independent deadlines. A stalled regional provider must not
                // consume the time left after resolving the US county polygons.
                let regional = async {
                    let mut extra = Vec::new();
                    let mut ca_loaded = false;
                    if canada {
                        match wxdata::task::timeout(Duration::from_secs(20), wxdata::eccc::fetch_active(http)).await.and_then(|r| r) {
                            Ok(ca) => {
                                extra.extend(ca);
                                ca_loaded = true;
                            }
                            Err(e) => log::warn!("eccc alerts fetch failed ({e})"),
                        }
                    }
                    if europe {
                        match wxdata::task::timeout(Duration::from_secs(20), wxdata::meteoalarm::fetch_in_view(http, bounds)).await.and_then(|r| r) {
                            Ok(eu) => extra.extend(eu),
                            Err(e) => log::warn!("meteoalarm fetch failed ({e})"),
                        }
                    }
                    (extra, ca_loaded)
                };
                let us = alerts::fetch_active_with_progress(http, &points, &excluded, &preview_alerts);
                let mut us = std::pin::pin!(us);
                let mut regional = std::pin::pin!(regional);
                use futures_util::future::{select, Either};
                let ((mut feats, nws_zones), (extra, canada)) = match select(&mut regional, &mut us).await {
                    Either::Left((extra, pending)) => (pending.await?, extra),
                    Either::Right((ready, pending)) => {
                        let ready = ready?;
                        preview_alerts(&ready.0);
                        (ready, pending.await)
                    }
                };
                let nws_backup = feats.first().and_then(|f| f.alert.as_ref()).is_some_and(alerts::is_map_backup);
                feats.extend(extra);
                let coverage = AlertCoverage { nws_zones, nws_backup, canada };
                OverlayMsg::Alerts(feats, coverage)
            }
            OverlaySource::Mds => {
                OverlayMsg::Mds(wxdata::spc::fetch_mesoscale_discussions(http).await?)
            }
            OverlaySource::Watches => OverlayMsg::Watches(wxdata::spc::fetch_watches(http).await?),
            OverlaySource::Wssi(day) => {
                OverlayMsg::Wssi(day, wxdata::wssi::fetch(http, day).await?)
            }
            OverlaySource::WinterProb(day, kind) => {
                OverlayMsg::WinterProb(day, kind, wxdata::winter_prob::fetch(http, day, kind).await?)
            }
            OverlaySource::Mping(key) => {
                OverlayMsg::Mping(wxdata::mping::fetch(http, &key, 60).await?)
            }
            OverlaySource::Pireps(lat0, lon0, lat1, lon1) => OverlayMsg::Pireps(
                wxdata::aviation::fetch_pireps(http, lat0, lon0, lat1, lon1).await?,
            ),
            OverlaySource::Ero(day, key) => {
                let features = match key.as_deref() {
                    Some(key) => wxdata::ero::fetch_archive(http, day, key).await?,
                    None => wxdata::ero::fetch(http, day).await?,
                };
                OverlayMsg::Ero(day, key, features)
            }
            OverlaySource::EroIssues => OverlayMsg::EroIssues(wxdata::ero::fetch_archive_index(http).await?),
            OverlaySource::Recon => OverlayMsg::Recon(wxdata::recon::fetch(http, 6).await?),
            OverlaySource::Outlook(day, kind) => {
                OverlayMsg::Outlook(day, kind, wxdata::spc::fetch_outlook_layer(http, day, kind).await?)
            }
            OverlaySource::FireWeather(day, kind) => {
                OverlayMsg::FireWeather(day, kind, wxdata::fire_weather::fetch(http, day, kind).await?)
            }
            OverlaySource::Cpc(period, variable) => {
                OverlayMsg::Cpc(period, variable, wxdata::cpc::fetch(http, period, variable).await?)
            }
            OverlaySource::Cells(site) => {
                let cells = level3::fetch_cells(http, &site).await;
                OverlayMsg::Cells(site, cells)
            }
            OverlaySource::Placefile(url) => {
                let pf = wxdata::placefile::fetch(http, &url).await?;
                OverlayMsg::Placefile(url, pf)
            }
            #[cfg(not(target_arch = "wasm32"))]
            OverlaySource::Plugin(key, command, args, manifest, pctx) => {
                // A plugin failure is the user's own command misbehaving, so it has to reach the
                // manager window rather than only the log — hence a message either way.
                match crate::plugins::run(&command, &args, &manifest, &pctx).await {
                    Ok(pf) => OverlayMsg::Placefile(key, pf),
                    Err(e) => OverlayMsg::PlacefileError(key, e.to_string()),
                }
            }
            OverlaySource::Field(layer, product) => {
                if wxdata::mrms::descriptor_for_product(&product).is_some() {
                    let (frame, display) = wxdata::mrms::fetch_latest_frame_display(http, &product, display_cap).await?;
                    OverlayMsg::RegisteredField(layer, frame, display)
                } else {
                    OverlayMsg::Field(layer, wxdata::mrms::fetch_latest(http, &product).await?)
                }
            }
            OverlaySource::MrmsHistory(..) => unreachable!("regional history streams through spawn_overlay"),
            OverlaySource::MrmsMeasurement(layer, product, key) => {
                OverlayMsg::MrmsMeasurement(layer, wxdata::mrms::fetch_frame_key(http, &product, &key).await?)
            }
            OverlaySource::GoesAbi(pane, layer, band, scene, at) => {
                let received = Utc::now();
                let image = wxdata::abi::fetch_at(
                    http,
                    wxdata::abi::Satellite::East,
                    scene,
                    band,
                    at.unwrap_or(received),
                )
                .await?;
                let mut frame = image.into_frame_async(received).await?;
                frame.stamp.received_time = Utc::now();
                OverlayMsg::PaneField(pane, layer, frame, None)
            }
            OverlaySource::GoesRgb(pane, scene, at) => OverlayMsg::PaneRgb(
                pane,
                crate::render::FieldLayer::GoesTrueColor,
                wxdata::abi::fetch_rgb_at(
                    http,
                    wxdata::abi::Satellite::East,
                    scene,
                    &wxdata::abi::TRUE_COLOR,
                    at.unwrap_or_else(Utc::now),
                )
                .await?,
            ),
            OverlaySource::SnowBands => {
                // Both grids at once: the mask is useless without the echo and vice versa.
                let (mosaic, flags) = futures_util::future::try_join(
                    wxdata::mrms::fetch_latest_frame(http, wxdata::mrms::REFLECTIVITY),
                    wxdata::mrms::fetch_latest_frame(http, wxdata::mrms::PRECIP_TYPE),
                )
                .await?;
                // MRMS PrecipFlag: 3 is snow, 4 is wet snow. Everything else is rain, ice or
                // nothing, and a snow-squall layer that lit up over warm rain would be a liar.
                let bands = wxdata::banding::snow_bands_frame(&mosaic, &flags)
                    .ok_or_else(|| anyhow::anyhow!("the mosaic came back empty"))?;
                OverlayMsg::RegisteredField(
                    crate::render::FieldLayer::SnowBands,
                    bands,
                    None,
                )
            }
            OverlaySource::Global(layer, model, field, fh) => {
                let fc = wxdata::global::fetch(http, model, field, fh).await?;
                OverlayMsg::RegisteredField(layer, fc.into_frame(field.descriptor()), None)
            }
            OverlaySource::GefsDistribution(field, fh, lon, lat) => {
                OverlayMsg::GefsDistribution(
                    wxdata::global::fetch_gefs_point_plume(http, field, fh, lon, lat).await?,
                )
            }
            OverlaySource::GefsPostage(field, fh) => OverlayMsg::GefsPostage(
                wxdata::global::fetch_gefs_postage_stamps(http, field, fh).await?,
            ),
            OverlaySource::Rtma(layer, source, field) => {
                let frame = match source {
                    wxdata::rtma::Source::Rtma => wxdata::rtma::fetch_latest_rtma(http, field).await?,
                    wxdata::rtma::Source::Urma => wxdata::rtma::fetch_latest_urma(http, field).await?,
                };
                OverlayMsg::RegisteredField(layer, frame, None)
            }
            OverlaySource::ModelDiff(field, fh) => {
                use crate::fielddiff::DiffField;
                use wxdata::global::{GlobalField, GlobalModel};
                let (a, b, valid) = match field {
                    DiffField::Global(kind) => {
                        let g: GlobalField = kind.into();
                        // Both cycles at once: they are independent services, and the layer is
                        // useless until both answer anyway.
                        let (gfs, ecmwf) = futures_util::future::try_join(
                            wxdata::global::fetch(http, GlobalModel::Gfs, g, fh),
                            wxdata::global::fetch(http, GlobalModel::Ecmwf, g, fh),
                        )
                        .await?;
                        anyhow::ensure!(
                            crate::fielddiff::same_valid_time(gfs.valid(), ecmwf.valid()),
                            "model difference unavailable: GFS valid {} but ECMWF valid {}",
                            gfs.valid().format("%d %H:%MZ"),
                            ecmwf.valid().format("%d %H:%MZ")
                        );
                        let valid = (
                            gfs.valid().format("%d %H:%MZ").to_string(),
                            ecmwf.valid().format("%d %H:%MZ").to_string(),
                        );
                        (
                            gfs.into_frame(g.descriptor()),
                            ecmwf.into_frame(g.descriptor()),
                            valid,
                        )
                    }
                    DiffField::Cape | DiffField::Srh => {
                        let (var, level, min_valid) = match field {
                            DiffField::Srh => ("HLCY", "3000-0 m above ground", f64::NEG_INFINITY),
                            _ => ("CAPE", "surface", 0.0),
                        };
                        let (hrrr, rap) = futures_util::future::try_join(
                            wxdata::hrrr::fetch_field(
                                http,
                                wxdata::hrrr::Model::Hrrr,
                                var,
                                level,
                                0,
                                min_valid,
                            ),
                            wxdata::hrrr::fetch_field(
                                http,
                                wxdata::hrrr::Model::Rap,
                                var,
                                level,
                                0,
                                min_valid,
                            ),
                        )
                        .await?;
                        anyhow::ensure!(
                            crate::fielddiff::same_valid_time(hrrr.run, rap.run),
                            "model difference unavailable: HRRR valid {} but RAP valid {}",
                            hrrr.run.format("%d %H:%MZ"),
                            rap.run.format("%d %H:%MZ")
                        );
                        let valid = (
                            hrrr.run.format("%d %H:%MZ").to_string(),
                            rap.run.format("%d %H:%MZ").to_string(),
                        );
                        let descriptor = match field {
                            DiffField::Cape => &wxdata::hrrr::CAPE_DESCRIPTOR,
                            _ => &wxdata::hrrr::SRH_DESCRIPTOR,
                        };
                        (
                            hrrr.into_frame(descriptor, wxdata::hrrr::Model::Hrrr),
                            rap.into_frame(descriptor, wxdata::hrrr::Model::Rap),
                            valid,
                        )
                    }
                };
                let d = crate::fielddiff::diff_frames(&a, &b, field.descriptor())
                    .ok_or_else(|| anyhow::anyhow!("the model fields are incompatible"))?;
                OverlayMsg::ModelDiff(d, valid)
            }
            OverlaySource::StormReports(bucket) => {
                // Archive bucket: the 6 h of reports ending at the bucket's close; live: last 6 h.
                let reports = match bucket {
                    Some(b) => {
                        let end =
                            chrono::DateTime::from_timestamp((b + 1) * 1800, 0).unwrap_or_default();
                        let start = end - chrono::Duration::minutes(390); // six hours before the earliest scan in this bucket
                        let fmt = "%Y-%m-%dT%H:%MZ";
                        wxdata::lsr::fetch(
                            http,
                            Some((&start.format(fmt).to_string(), &end.format(fmt).to_string())),
                        )
                        .await?
                    }
                    None => wxdata::lsr::fetch(http, None).await?,
                };
                OverlayMsg::StormReports(bucket, reports)
            }
            OverlaySource::Fronts => OverlayMsg::Fronts(wxdata::fronts::fetch(http).await?),
            OverlaySource::JetStream => {
                let (run, u, v) = wxdata::global::fetch_jet_stream(http).await?;
                OverlayMsg::JetStream(Box::new(jet_stream::JetStream::new(run, u, v)))
            }
            OverlaySource::Spotters => {
                OverlayMsg::Spotters(wxdata::spotters::fetch_spotters(http).await?)
            }
            OverlaySource::RadarSiteStatus => {
                OverlayMsg::RadarSiteStatus(wxdata::radar_status::fetch(http).await?)
            }
            OverlaySource::ProbSevere => {
                OverlayMsg::ProbSevere(wxdata::probsevere::fetch_probsevere(http).await?)
            }
            OverlaySource::Hrrr(fh, None) | OverlaySource::HrrrLoop(fh, None) => {
                OverlayMsg::RegisteredField(
                    crate::render::FieldLayer::Hrrr,
                    wxdata::hrrr::fetch_forecast(http, fh)
                        .await?
                        .into_reflectivity_frame(),
                    None,
                )
            }
            OverlaySource::Hrrr(fh, Some(run)) | OverlaySource::HrrrLoop(fh, Some(run)) => {
                let forecast = wxdata::hrrr::fetch_forecast_at_run(http, run, fh).await?;
                OverlayMsg::RegisteredField(crate::render::FieldLayer::Hrrr, forecast.into_reflectivity_frame(), None)
            }
            OverlaySource::HrrrLayer(layer, fh) => {
                use crate::render::FieldLayer as FL;
                let (fc, model) = match layer {
                    // Rotation tracks read as a swath: the union of every hourly max window from
                    // now through the scrubbed hour, not just that one hour's slice.
                    FL::UpdraftHelicity => (
                        wxdata::hrrr::fetch_field_swath(
                            http,
                            "MXUPHL",
                            "5000-2000 m above ground",
                            fh.max(1),
                            0.0,
                        )
                        .await?,
                        wxdata::hrrr::Model::Hrrr,
                    ),
                    // Accumulated snowfall since the run started, through the scrubbed hour.
                    FL::Snowfall => (
                        wxdata::hrrr::fetch_field(
                            http,
                            wxdata::hrrr::Model::Hrrr,
                            "ASNOW",
                            "surface",
                            fh,
                            0.0,
                        )
                        .await?,
                        wxdata::hrrr::Model::Hrrr,
                    ),
                    // NBM's calibrated probability of thunder over the hour ending at `fh`. The
                    // idx lists the trailing window first, so the plain var+level match already
                    // picks that one over the run-total windows beside it.
                    FL::ThunderProb => (
                        wxdata::hrrr::fetch_field(
                            http,
                            wxdata::hrrr::Model::Nbm,
                            "TSTM",
                            "surface",
                            fh.max(1),
                            0.0,
                        )
                        .await?,
                        wxdata::hrrr::Model::Nbm,
                    ),
                    FL::Smoke => (
                        wxdata::hrrr::fetch_field(
                            http,
                            wxdata::hrrr::Model::Hrrr,
                            "MASSDEN",
                            "8 m above ground",
                            fh,
                            0.0,
                        )
                        .await?,
                        wxdata::hrrr::Model::Hrrr,
                    ),
                    _ => anyhow::bail!("unregistered forecast field {layer:?}"),
                };
                let descriptor = layer
                    .descriptor()
                    .ok_or_else(|| anyhow::anyhow!("unregistered forecast field {layer:?}"))?;
                let frame = if layer == FL::UpdraftHelicity {
                    fc.into_swath_frame(descriptor, model)
                } else {
                    fc.into_frame(descriptor, model)
                };
                OverlayMsg::RegisteredField(layer, frame, None)
            }
            OverlaySource::RefsProbability(fh, threshold) => OverlayMsg::RegisteredField(
                crate::render::FieldLayer::RefsReflectivityProb,
                wxdata::refs::fetch_reflectivity(http, fh, threshold).await?,
                None,
            ),
            OverlaySource::Env(layer, model, ml, srh_km) => {
                use crate::render::FieldLayer as FL;
                let (var, level, min_valid) = match layer {
                    FL::Cape if ml => ("CAPE", "90-0 mb above ground".to_string(), 0.0),
                    FL::Cape => ("CAPE", "surface".to_string(), 0.0),
                    FL::Srh => (
                        "HLCY",
                        format!("{}000-0 m above ground", srh_km),
                        f64::NEG_INFINITY,
                    ),
                    _ => ("REFC", "entire atmosphere".to_string(), -30.0),
                };
                let fc = wxdata::hrrr::fetch_field(http, model, var, &level, 0, min_valid).await?;
                let descriptor = layer
                    .descriptor()
                    .ok_or_else(|| anyhow::anyhow!("unregistered environment field {layer:?}"))?;
                OverlayMsg::RegisteredField(layer, fc.into_frame(descriptor, model), None)
            }
            OverlaySource::L3Grid(pane, layer, site) => {
                use crate::render::FieldLayer as FL;
                let field = match layer {
                    FL::Vil => wxdata::level3::fetch_dvl_frame(http, &site).await,
                    FL::EchoTops => wxdata::level3::fetch_eet_frame(http, &site).await,
                    FL::StormRelativeVelocity => wxdata::level3::fetch_srm_frame(http, &site).await,
                    FL::Hca => wxdata::level3::fetch_hhc_frame(http, &site).await,
                    FL::Daa => wxdata::level3::fetch_daa_frame(http, &site).await,
                    FL::Oha => wxdata::level3::fetch_oha_frame(http, &site).await,
                    FL::Dsa => wxdata::level3::fetch_dsa_frame(http, &site).await,
                    _ => None,
                };
                match field {
                    Some(f) => OverlayMsg::PaneField(pane, layer, f, None),
                    None => anyhow::bail!("no L3 grid for {site}"),
                }
            }
            OverlaySource::Snow(hours) => OverlayMsg::RegisteredField(
                crate::render::FieldLayer::SnowAnalysis,
                wxdata::nohrsc::fetch_frame(http, hours).await?,
                None,
            ),
            OverlaySource::FreezingLevels(site, lon, lat) => {
                // HRRR carries both isotherm heights as analysis fields, so the hail algorithm
                // sources its own thermodynamics instead of asking the user for a freezing level.
                // Both heights must come from the same model analysis.
                let (valid_time, fields) = wxdata::hrrr::fetch_fields_one_run(
                    http, wxdata::hrrr::Model::Hrrr, 0,
                    &[("HGT", "0C isotherm", f64::NEG_INFINITY),
                      ("HGT", "253 K level", f64::NEG_INFINITY)],
                ).await?;
                match (
                    fields[0].sample_bilinear(lon, lat),
                    fields[1].sample_bilinear(lon, lat),
                ) {
                    (Some(a), Some(b)) => OverlayMsg::FreezingLevels(site, FreezingLevels {
                        valid_time, h0: a as f64, hm20: b as f64,
                    }),
                    _ => anyhow::bail!("no freezing levels at {lon},{lat}"),
                }
            }
            OverlaySource::Obs { site, lat, lon } => {
                let r = wxdata::obs::fetch_nearest(http, lat, lon)
                    .await
                    .map_err(|e| e.to_string());
                OverlayMsg::Obs(site, r)
            }
            OverlaySource::SensorHrrr { station, lon, lat } => {
                OverlayMsg::SensorHrrr(station, wxdata::hrrr::fetch_point_temperature_trace(http, lon, lat).await?)
            }
            OverlaySource::SensorRtma { station, lon, lat } => {
                OverlayMsg::SensorRtma(station, wxdata::rtma::fetch_point_temperature_history(http, lon, lat).await?)
            }
            OverlaySource::SensorGfs { station, lon, lat } => {
                OverlayMsg::SensorGfs(station, wxdata::global::fetch_point_temperature_trace(http, lon, lat).await?)
            }
            OverlaySource::PointHrrr { point, lon, lat } => {
                OverlayMsg::PointHrrr(point, wxdata::hrrr::fetch_point_temperature_trace(http, lon, lat).await?)
            }
            OverlaySource::PointRtma { point, lon, lat } => {
                OverlayMsg::PointRtma(point, wxdata::rtma::fetch_point_temperature_history(http, lon, lat).await?)
            }
            OverlaySource::PointGfs { point, lon, lat } => {
                OverlayMsg::PointGfs(point, wxdata::global::fetch_point_temperature_trace(http, lon, lat).await?)
            }
            OverlaySource::Vwp(site) => {
                let levels = wxdata::level3::fetch_vwp(http, &site).await;
                OverlayMsg::Vwp(site, levels)
            }
            OverlaySource::ArchiveWarnings(window, slot) => {
                let start = chrono::DateTime::from_timestamp(window, 0)
                    .ok_or_else(|| anyhow::anyhow!("Invalid archive warning window"))?;
                OverlayMsg::ArchiveWarnings(window, slot, wxdata::archive_warnings::fetch_window(http, start).await?)
            }
            OverlaySource::Metar(lat0, lon0, lat1, lon1) => {
                let mut obs = wxdata::metar::fetch_bbox(http, lat0, lon0, lat1, lon1).await?;
                // Buoys extend the same layer offshore and over the Great Lakes, where the
                // airport network simply has no stations. A buoy outage must not take the
                // METARs down with it.
                match wxdata::ndbc::fetch_bbox(http, lat0, lon0, lat1, lon1).await {
                    Ok(buoys) => obs.extend(buoys),
                    Err(e) => note_feed_error("Buoy observations", e),
                }
                // Terminal forecasts for the same box, riding along with the obs they belong
                // beside. A TAF outage costs the tooltips their forecast line, nothing more.
                let tafs = match wxdata::metar::fetch_tafs(http, lat0, lon0, lat1, lon1).await {
                    Ok(t) => t,
                    Err(e) => {
                        note_feed_error("Terminal forecasts (TAF)", e);
                        Default::default()
                    }
                };
                OverlayMsg::Metar(obs, tafs)
            }
            OverlaySource::Webcams(min_lon, min_lat, max_lon, max_lat, windy_key) => {
                // Both networks, merged: the FAA is keyless but US-only, Windy covers the rest of
                // the world for anyone who has supplied a key. Nothing for the user to choose.
                let mut sites = match wxdata::webcams::fetch_bbox(http, min_lon, min_lat, max_lon, max_lat).await {
                    Ok(sites) => sites,
                    Err(e) if windy_key.is_empty() => return Err(e),
                    Err(e) => { note_feed_error("FAA webcams", e); Vec::new() }
                };
                if !windy_key.is_empty() {
                    // A bad or throttled key must not take the FAA cameras down with it.
                    match wxdata::webcams::fetch_windy_bbox(
                        http, &windy_key, min_lon, min_lat, max_lon, max_lat,
                    )
                    .await
                    {
                        Ok(w) => sites.extend(w),
                        Err(e) => note_feed_error("Windy webcams", e),
                    }
                }
                OverlayMsg::Webcams(sites)
            }
            OverlaySource::Fires(FireLayer::Perimeters, bbox) =>
                OverlayMsg::FirePerimeters(wxdata::wfigs::fetch_perimeters(http, bbox).await?),
            OverlaySource::Fires(FireLayer::Incidents, bbox) =>
                OverlayMsg::FireIncidents(wxdata::wfigs::fetch_incidents(http, bbox).await?),
            OverlaySource::Aqi(w, s, e, n, key) => {
                OverlayMsg::Aqi(wxdata::airnow::fetch_bbox(http, &key, [w, s, e, n]).await?)
            }
            OverlaySource::Stations {
                bbox,
                center,
                tempest,
                wu,
                synoptic,
            } => {
                // METARs come first and cost one request; the keyed networks add themselves.
                let metars = wxdata::metar::fetch_bbox(http, bbox.0, bbox.1, bbox.2, bbox.3)
                    .await
                    .unwrap_or_default();
                OverlayMsg::Stations(
                    wxdata::stations::fetch_all(
                        http, &metars, &tempest, &wu, &synoptic, center.0, center.1,
                    )
                    .await,
                )
            }
            OverlaySource::Ppef => OverlayMsg::Ppef(wxdata::efield::fetch_ppef(http).await?),
            OverlaySource::DotCams(min_lon, min_lat, max_lon, max_lat) => OverlayMsg::DotCams(
                wxdata::dotcams::fetch_bbox(http, min_lon, min_lat, max_lon, max_lat).await?,
            ),
            OverlaySource::Mill(url) => {
                let mut r = wxdata::efield::fetch_mill(http, &url).await?;
                r.sort_by_key(|x| x.time);
                OverlayMsg::Mill(r.last().map(|x| x.kv_per_m).unwrap_or(0.0))
            }
            OverlaySource::Dat((bbox, day)) => {
                // A survey is filed against the storm's local date, which can be either side of the
                // UTC one for an evening event — ask for the day either side and let the bbox and
                // the map do the rest.
                let start = day
                    .pred_opt()
                    .unwrap_or(day)
                    .and_hms_opt(0, 0, 0)
                    .unwrap_or_default()
                    .and_utc();
                let end = start + chrono::Duration::days(3);
                let (points, tracks) = wxdata::dat::fetch(http, bbox, start, end).await?;
                OverlayMsg::Dat((bbox, day), points, tracks)
            }
            OverlaySource::Mosaic(sites) => {
                let m = wxdata::mosaic::fetch(http, &sites)
                    .await
                    .ok_or_else(|| anyhow::anyhow!("no radar mosaic for {sites:?}"))?;
                OverlayMsg::Mosaic(m)
            }
            OverlaySource::Gauges(lat0, lon0, lat1, lon1) => {
                OverlayMsg::Gauges(wxdata::river::fetch_bbox(http, lat0, lon0, lat1, lon1).await?)
            }
            OverlaySource::Contours(kind, model, temp_unit) => {
                // Composite parameters (STP/SCP/EHI) combine several same-run HRRR fields.
                if let Some(sk) = kind.severe() {
                    let fc = wxdata::severe::fetch_grid(http, model, sk).await?;
                    let valid = fc.valid();
                    let lines = wxdata::contour::contour_lines(&fc.field, kind.severe_interval());
                    return Ok(OverlayMsg::Contours(kind, lines, valid));
                }
                let (var, level, _) = kind
                    .params()
                    .ok_or_else(|| anyhow::anyhow!("contour Off"))?;
                let interval = kind.interval(temp_unit);
                let mut fc =
                    wxdata::hrrr::fetch_field(http, model, var, level, 0, f64::NEG_INFINITY)
                        .await?;
                // Convert to display units so the interval is in hPa / °F / etc, then contour off-thread.
                for v in &mut fc.field.values {
                    if v.is_finite() {
                        *v = kind.to_display(*v, temp_unit);
                    }
                }
                let valid = fc.valid();
                OverlayMsg::Contours(
                    kind,
                    wxdata::contour::contour_lines(&fc.field, interval),
                    valid,
                )
            }
            OverlaySource::AnalysisContours(kind, source, temp_unit) => {
                if kind == ContourKind::AnalysisThetaE {
                    let latest = match source {
                        wxdata::rtma::Source::Rtma => wxdata::rtma::fetch_latest_rtma(http, wxdata::rtma::SurfaceField::Temperature2m).await?,
                        wxdata::rtma::Source::Urma => wxdata::rtma::fetch_latest_urma(http, wxdata::rtma::SurfaceField::Temperature2m).await?,
                    };
                    let valid = latest.stamp.valid_time;
                    drop(latest);
                    let grid = wxdata::rtma::fetch_theta_e(http, source, valid).await?;
                    return Ok(OverlayMsg::Contours(kind, wxdata::contour::contour_lines(
                        &grid, kind.interval(temp_unit),
                    ), valid));
                }
                let field = kind.analysis_field().ok_or_else(|| anyhow::anyhow!("not an analysis contour"))?;
                let frame = match source {
                    wxdata::rtma::Source::Rtma => wxdata::rtma::fetch_latest_rtma(http, field).await?,
                    wxdata::rtma::Source::Urma => wxdata::rtma::fetch_latest_urma(http, field).await?,
                };
                let mut grid = frame.field().clone();
                for value in &mut grid.values {
                    if value.is_finite() { *value = kind.to_display(*value, temp_unit); }
                }
                OverlayMsg::Contours(kind, wxdata::contour::contour_lines(
                    &grid, kind.interval(temp_unit),
                ), frame.stamp.valid_time)
            }
            OverlaySource::Outages => OverlayMsg::Outages(wxdata::outages::fetch(http).await?),
            OverlaySource::Tropical(wind_kt, surge) => OverlayMsg::Tropical(
                wxdata::tropical::fetch_active_opts(http, wind_kt, surge).await?,
            ),
            OverlaySource::Wind(level, fh) => {
                let (run, u, v) = wxdata::hrrr::fetch_wind(http, level, fh).await?;
                OverlayMsg::Wind(Box::new(crate::wind_draw::WindField {
                    u,
                    v,
                    level,
                    run,
                    fcst_hour: fh,
                }))
            }
            OverlaySource::Aviation => {
                let mut f = wxdata::aviation::fetch_airsigmet(http).await?;
                // G-AIRMETs ride with the SIGMETs: same layer, same question, and a failure
                // fetching them must not cost the SIGMETs that already arrived.
                match wxdata::aviation::fetch_gairmet(http).await {
                    Ok(g) => f.extend(g),
                    Err(e) => log::warn!("g-airmet: {e}"),
                }
                OverlayMsg::Aviation(f)
            }
            OverlaySource::Tfr(have) => {
                let (new, remaining) = wxdata::tfr::fetch(http, &have, TFR_BATCH).await?;
                OverlayMsg::Tfr(new, remaining)
            }
        })
    }
}

impl HookEchoApp {
    pub(super) fn spawn_overlay(&self, ctx: &egui::Context, source: OverlaySource) {
        let lane = source.lane();
        let identity = source.identity();
        let Some(generation) = self
            .overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .start(lane.clone(), identity)
        else {
            return;
        };
        let http = self.http.clone();
        let tx = self.overlay_tx.clone();
        let ctx = ctx.clone();
        let cap = self.field_texture_cap();
        let delivery_lane = lane.clone();
        // Never replace an existing map with a subset during a background refresh.
        let preview = matches!(source, OverlaySource::Alerts(..)) && self.alert_features.is_empty();
        let history = if let OverlaySource::MrmsHistory(layer, ..) = &source {
            let prior = self.mrms_loops.iter().find(|state| state.layer == *layer);
            Some((
                prior.filter(|state| !state.loading).and_then(|state| state.frames.get(state.index))
                    .map(|frame| frame.stamp.source_identity.clone()),
                prior.map_or_else(Vec::new, |state| state.frames.clone()),
                (self.palettes.gen, self.palettes.table(Moment::Reflectivity).clone()),
                prior.and_then(|state| state.follow_from.map(MrmsWindowEdge::After)
                    .or_else(|| state.backward_from.map(MrmsWindowEdge::Before))),
            ))
        } else {
            None
        };
        let handle = self.spawner.spawn_abortable(async move {
            if let (OverlaySource::MrmsHistory(layer, product, at), Some((selected, cached, (palette_gen, palette), edge))) =
                (&source, history)
            {
                use futures_util::StreamExt;
                let (layer, at) = (*layer, *at);
                let mut newest = None;
                let result = wxdata::task::timeout(OVERLAY_TIMEOUT, async {
                    let keys = retry_once(Duration::from_millis(750), || async {
                        if let Some(at) = at {
                            wxdata::mrms::history_keys_before(&http, product, at, 6).await
                        } else {
                            wxdata::mrms::recent_keys(&http, product, 6).await
                        }
                    }).await?;
                    let mut frames = std::pin::pin!(mrms_history_frames(keys, selected.as_deref(), edge, |key| {
                        let cached = cached.iter().find(|item| item.stamp.source_identity == key).cloned();
                        let http = &http;
                        let palette = &palette;
                        async move {
                            if let Some(frame) = cached {
                                return Ok(frame);
                            }
                            let (frame, display) = wxdata::mrms::fetch_frame_key_display(http, product, &key, cap.min(2_048)).await?;
                            let grid = display.as_ref().unwrap_or_else(|| frame.field());
                            let upload = if frame.descriptor.palette_key == "reflectivity" {
                                mrms_upload(grid, palette)
                            } else {
                                field_upload_indexed(layer, grid)
                            };
                            Ok(MrmsLoopFrame {
                                descriptor: frame.descriptor, grid: frame.grid, stamp: frame.stamp, upload, palette_gen,
                            })
                        }
                    }));
                    let mut last_error = None;
                    while let Some(result) = frames.next().await {
                        match result {
                            Ok(frame) => {
                                newest = newest.max(Some(frame.stamp.valid_time));
                                if tx.send(OverlayDelivery::MrmsFrame { layer, at, generation, frame: Box::new(frame) }).is_err() {
                                    break;
                                }
                                ctx.request_repaint();
                            }
                            Err(error) => last_error = Some(error),
                        }
                    }
                    newest.ok_or_else(|| last_error.unwrap_or_else(|| {
                        match edge {
                            Some(MrmsWindowEdge::After(_)) => anyhow::anyhow!("No newer mosaic in this window. Choose a later time or return to latest."),
                            Some(MrmsWindowEdge::Before(_)) => anyhow::anyhow!("No earlier mosaic in this window. Choose another time."),
                            None => anyhow::anyhow!("no MRMS history frames"),
                        }
                    }))
                }).await.unwrap_or_else(Err);
                let result = newest.map_or(result, Ok).map(|time| OverlayMsg::MrmsHistory(layer, at, time));
                let _ = tx.send(OverlayDelivery::Fetched {
                    lane: delivery_lane, generation, result: result.map_err(|error| error.to_string()),
                });
                ctx.request_repaint();
                return;
            }
            // Deliberately shorter than the 120 s refresh that drives this: a fetch that cannot
            // outlive its own cadence cannot stack. Before, a feed the network swallowed left a
            // task alive forever and the next tick started another one on top of it.
            let result = match wxdata::task::timeout(
                OVERLAY_TIMEOUT,
                retry_once(std::time::Duration::from_millis(750), || {
                    source.clone().fetch(&http, cap, |features| {
                        if preview && !features.is_empty() {
                            let _ = tx.send(OverlayDelivery::AlertPreview { generation, features: features.to_vec() });
                            ctx.request_repaint();
                        }
                    })
                }),
            )
            .await
            .unwrap_or_else(Err)
            {
                Ok(msg) => {
                    // Fetch adapters decode before returning. Yield once so cancellation can stop
                    // an obsolete request before the next CPU-heavy stage pools its full grid.
                    wxdata::task::yield_now().await;
                    // Max-pool oversized grids here, on the fetch task: MRMS rotation tracks and
                    // AzShear arrive 14000x7000, and doing this on the UI thread stalled a frame
                    // for the whole pool.
                    Ok(match msg {
                        OverlayMsg::Field(layer, f) => OverlayMsg::Field(layer, f.decimated(cap)),
                        OverlayMsg::RegisteredField(layer, frame, display) => {
                            let display = display.or_else(|| registered_display_field(&frame, cap));
                            OverlayMsg::RegisteredField(layer, frame, display)
                        }
                        OverlayMsg::PaneField(pane, layer, frame, _) => {
                            let display = registered_display_field(&frame, cap);
                            OverlayMsg::PaneField(pane, layer, frame, display)
                        }
                        other => other,
                    })
                }
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(OverlayDelivery::Fetched {
                lane: delivery_lane,
                generation,
                result,
            });
            ctx.request_repaint();
        });
        self.overlay_requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .attach_abort(&lane, generation, handle);
    }

    pub(super) fn outlook_kind_for_day(&self) -> wxdata::spc::OutlookKind {
        outlook::map_kind(self.filters.outlook_day, self.filters.outlook_kind)
    }

    pub(super) fn displayed_outlook(&self) -> Option<&Arc<wxdata::spc::OutlookLayer>> {
        let i = self.filters.outlook_day.checked_sub(1)? as usize;
        let (kind, layer) = self.outlook_layers.get(i)?.as_ref()?;
        (*kind == self.outlook_kind_for_day()).then_some(layer)
    }

    pub(super) fn select_outlook_at(&mut self, ctx: &egui::Context, lon: f64, lat: f64) {
        let Some(primary) = self.displayed_outlook().cloned() else { return };
        let kind = self.outlook_kind_for_day();
        let day = self.filters.outlook_day;
        let cache = outlook::Context::for_layer(&mut self.outlook_context, day, kind, primary);
        cache.load(&self.http, &self.spawner, ctx);
        if let Some(detail) = &mut self.detail {
            detail.outlook = Some(outlook::Selection::new(lon, lat, detail.color));
        }
    }

    pub(super) fn fetch_overlays(&mut self, ctx: &egui::Context) {
        self.overlay_last_fetch = Some(Instant::now());
        self.fetch_alerts(ctx);
        // Only fetch the SPC outlook the user has selected (off = day 0 fetches nothing).
        if (1..=8).contains(&self.filters.outlook_day) {
            self.spawn_overlay(
                ctx,
                OverlaySource::Outlook(self.filters.outlook_day, self.outlook_kind_for_day()),
            );
        }
        if LIGHTWEIGHT_VIEWER { return; }
        self.spawn_overlay(ctx, OverlaySource::Mds);
        self.spawn_overlay(ctx, OverlaySource::Watches);
        if (1..=4).contains(&self.filters.wssi_day) {
            self.spawn_overlay(ctx, OverlaySource::Wssi(self.filters.wssi_day));
        }
        for (day, kind) in [
            (self.filters.winter_snow_day, wxdata::winter_prob::Kind::Snow),
            (self.filters.winter_ice_day, wxdata::winter_prob::Kind::Ice),
        ] {
            if (1..=3).contains(&day) { self.spawn_overlay(ctx, OverlaySource::WinterProb(day, kind)); }
        }
        if (1..=5).contains(&self.filters.ero_day) && self.filters.ero_archive.is_none() {
            self.spawn_overlay(ctx, OverlaySource::Ero(self.filters.ero_day, None));
        }
        if (1..=8).contains(&self.filters.fire_weather_day) {
            self.spawn_overlay(ctx, OverlaySource::FireWeather(self.filters.fire_weather_day, self.filters.fire_weather_kind));
        }
        if let Some(period) = self.filters.cpc_period {
            self.spawn_overlay(ctx, OverlaySource::Cpc(period, self.filters.cpc_variable));
        }
        // Storm cells for the active view's site (Level 3 products are per-site). Terminal and
        // DWD radars don't publish the storm-cell algorithms under their four-letter id.
        if let Some(site) = self.views[self.active]
            .site
            .clone()
            .filter(|s| wxdata::sites::is_nexrad(s))
        {
            self.spawn_overlay(ctx, OverlaySource::Cells(site));
        }
    }

    pub(super) fn fetch_alerts(&mut self, ctx: &egui::Context) {
        self.alert_retry_at = None;
        // Alerts cover the whole map. Keep local points for the zone-service outage fallback.
        let mut points: Vec<(f64, f64)> = self.views[self.active]
            .site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)
            .map(|s| (s.latitude as f64, s.longitude as f64))
            .into_iter()
            .collect();
        if LIGHTWEIGHT_VIEWER {
            points.extend(self.lean_warning_place().map(|[lon, lat]| (lat, lon)));
        }
        points.extend(self.settings.markers.iter().map(|m| (m.lat, m.lon)));
        let saved_canada = self.settings.markers.iter().any(|m| {
            wxdata::eccc::in_view(warning_tones::watch_bounds(m.lon, m.lat, m.alert_radius_mi))
        });
        self.spawn_overlay(ctx, OverlaySource::Alerts(
            points, self.view_bounds(), self.settings.optional_alert_events.clone(), saved_canada,
        ));
    }
}
