//! On-demand comparisons that reuse the map, provider clocks, and scientific grids.
use super::*;
use super::uploads::ReflectivityUpload;
use crate::render::{FieldLayer as FL, MrmsUpload};
use crate::ui::a11y::Named as _;
use futures_util::future::AbortHandle;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use wxdata::{abi, fronts::FrontKind, metar::SurfaceOb, mrms};

const COMPARISON: &str = "Forecast and observed radar";
const DISPLAY_LAYERS: [FL; 2] = [FL::CompareHrrr, FL::CompareMrms];
const FRONT_TOLERANCE: chrono::Duration = chrono::Duration::minutes(90);
const RAIN_HOUR: chrono::Duration = chrono::Duration::hours(1);
const MOSAIC_TOLERANCE: chrono::Duration = chrono::Duration::minutes(5);

type Outcome<T> = Result<T, String>;
type InfraredFrame = (wxdata::field::FieldFrame, Option<mrms::MrmsField>);

pub(super) struct Job<T> {
    rx: Receiver<Outcome<T>>,
    abort: AbortHandle,
}

impl<T> Job<T> {
    pub(super) fn result(&self) -> Option<Outcome<T>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Request interrupted".into())),
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

#[derive(Default)]
pub(super) struct EnvironmentalTools {
    point: Option<PointSelection>,
    front: Option<FrontSelection>,
    comparison: Option<ForecastComparison>,
    infrared: Option<(InfraredRequest, Job<Option<InfraredFrame>>)>,
    clear_fields: bool,
}

struct PointSelection {
    location: [f64; 2],
    end: DateTime<Utc>,
    job: Option<Job<RainHistory>>,
    history: Option<Outcome<RainHistory>>,
}

struct RainHistory {
    samples: Vec<(DateTime<Utc>, Option<f32>)>,
}

struct FrontSelection {
    kind: FrontKind,
    ends: [[f64; 2]; 2],
    location: [f64; 2],
    valid: Option<DateTime<Utc>>,
    job: Option<Job<[Option<SurfaceOb>; 2]>>,
    observations: Option<Outcome<[Option<SurfaceOb>; 2]>>,
}

struct ForecastComparison {
    original: ModeSession,
    original_name: Option<String>,
    original_analyst: bool,
    original_fronts: bool,
    original_transport: Vec<(bool, f32, bool)>,
    run: DateTime<Utc>,
    valid: DateTime<Utc>,
    model_upload: ReflectivityUpload,
    mosaic_upload: Option<ReflectivityUpload>,
    mosaic_job: Option<Job<(DateTime<Utc>, ReflectivityUpload, String)>>,
    mosaic: Option<Outcome<DateTime<Utc>>>,
    assessment: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct InfraredRequest {
    pane: usize,
    layer: FL,
    scene: abi::Scene,
    time: DateTime<Utc>,
}

impl InfraredRequest {
    fn pin_decoded(self, view: &mut MapView, frame: &wxdata::field::FieldFrame) -> DateTime<Utc> {
        view.fields_on.remove(&self.layer);
        view.fields_on.insert(FL::GoesC13);
        view.satellite.follow_radar = false;
        let time = frame.stamp.valid_time;
        view.satellite.time = Some(time);
        time
    }
}

impl HookEchoApp {
    pub(super) fn environment_job<F, T>(&self, ctx: &egui::Context, future: F) -> Job<T>
    where
        F: std::future::Future<Output = anyhow::Result<T>>
            + wxdata::shared_read::MaybeSend
            + 'static,
        T: wxdata::shared_read::MaybeSend + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let abort = self.spawner.spawn_abortable(async move {
            let _ = tx.send(future.await.map_err(|error| error.to_string()));
            ctx.request_repaint();
        });
        Job { rx, abort }
    }

    pub(super) fn select_environment_point(
        &mut self,
        pane: usize,
        location: [f64; 2],
        cam: Camera,
        rect: egui::Rect,
        pos: egui::Pos2,
    ) {
        self.environment_tools.front = None;
        self.environment_tools.point = None;
        if self.national_fronts_visible() {
            if let Some(front) = self
                .fronts
                .as_ref()
                .and_then(|analysis| pick_front(analysis, cam, rect, pos))
            {
                self.environment_tools.front = Some(front);
                return;
            }
        }
        if LIGHTWEIGHT_VIEWER {
            return;
        }
        // Match MRMS CONUS availability and use the painted archive time if there is one.
        if (-130.0..=-60.0).contains(&location[0]) && (20.0..=55.0).contains(&location[1]) {
            let view = &self.views[pane];
            let end = if view.timeline.following {
                Some(Utc::now())
            } else {
                view.presented_time().or_else(|| {
                    (!view.show_radar)
                        .then(|| {
                            self.top_measurement_field(pane)
                                .and_then(|(_, field)| field.metadata.as_ref())
                                .map(|(_, stamp)| stamp.valid_time)
                        })
                        .flatten()
                })
            };
            self.environment_tools.point = end.map(|end| PointSelection {
                location,
                end,
                job: None,
                history: None,
            });
        }
    }

    pub(super) fn clear_environment_point(&mut self) {
        self.environment_tools.point = None;
        self.environment_tools.front = None;
    }

    fn load_rainfall(&mut self, ctx: &egui::Context) {
        let Some(point) = &self.environment_tools.point else {
            return;
        };
        let PointSelection {
            location: [lon, lat],
            end,
            ..
        } = *point;
        let own = self
            .fields
            .get(&FL::PrecipRate)
            .and_then(|field| field.frame.as_ref())
            .cloned();
        let http = self.http.clone();
        let job = self.environment_job(ctx, async move {
            let keys =
                mrms::observation_keys(&http, mrms::PRECIP_RATE, end - RAIN_HOUR, end).await?;
            let mut samples = Vec::with_capacity(keys.len());
            for (at, key) in keys {
                let sample = if let Some(frame) = own
                    .as_ref()
                    .filter(|frame| frame.stamp.source_identity == key)
                {
                    frame.sample(lon, lat).value
                } else {
                    mrms::sample_precip_rate_key(&http, &key, lon, lat)
                        .await
                        .ok()
                        .filter(|(actual, _)| *actual == at)
                        .and_then(|(_, value)| value)
                };
                samples.push((at, sample));
            }
            Ok(RainHistory { samples })
        });
        self.environment_tools.point.as_mut().unwrap().job = Some(job);
    }

    fn load_front_observations(&mut self, ctx: &egui::Context) {
        let Some(front) = self.environment_tools.front.as_ref() else {
            return;
        };
        let Some(valid) = front.valid else { return };
        let [lon, lat] = front.location;
        let ends = front.ends;
        let longitude_padding = (0.91 / lat.to_radians().cos().abs().max(0.05)).min(180.0);
        let http = self.http.clone();
        let existing = nearest_front_observations(&self.metars, [lon, lat], ends, valid);
        let job = self.environment_job(ctx, async move {
            let stations = wxdata::metar::fetch_bbox_at(
                &http,
                (
                    (lat - 0.91).max(-90.0),
                    (lon - longitude_padding).max(-180.0),
                    (lat + 0.91).min(90.0),
                    (lon + longitude_padding).min(180.0),
                ),
                valid,
            )
            .await;
            let stations = match stations {
                Ok(stations) => stations,
                Err(_) if existing.iter().any(Option::is_some) => return Ok(existing),
                Err(error) => return Err(error),
            };
            let mut selected = nearest_front_observations(&stations, [lon, lat], ends, valid);
            for (station, fallback) in selected.iter_mut().zip(existing) {
                if station.as_ref().is_none_or(|sample| {
                    fallback.as_ref().is_some_and(|old| {
                        crate::geo::great_circle([lon, lat], [old.lon, old.lat]).0
                            < crate::geo::great_circle([lon, lat], [sample.lon, sample.lat]).0
                    })
                }) {
                    *station = fallback;
                }
            }
            Ok(selected)
        });
        self.environment_tools.front.as_mut().unwrap().job = Some(job);
    }

    pub(super) fn comparing_forecast(&self) -> bool {
        self.environment_tools.comparison.is_some()
            && self.active_workspace.as_deref() == Some(COMPARISON)
            && self.views.len() == 2
    }

    fn available_forecast_frame(&self) -> Option<&wxdata::field::FieldFrame> {
        let frame = self.fields.get(&FL::Hrrr)?.frame.as_ref()?;
        let lead = frame.stamp.valid_time - frame.stamp.run_time?;
        (lead == chrono::Duration::hours(i64::from(self.hrrr_fcst_hour))).then_some(frame)
    }

    fn open_forecast_comparison(&mut self, ctx: &egui::Context) {
        let Some(model) = self.available_forecast_frame().cloned() else {
            return;
        };
        self.open_model_comparison(ctx, model);
    }

    pub(super) fn open_model_comparison(
        &mut self,
        ctx: &egui::Context,
        model: wxdata::field::FieldFrame,
    ) {
        let Some(run) = model.stamp.run_time else {
            return;
        };
        let (x, y) = self.views[self.active].camera.center;
        let center = crate::render::mercator::world_to_lonlat(x, y).into();
        let metric = self.metric();
        let valid = model.stamp.valid_time;
        let table = self.palettes.table(Moment::Reflectivity).clone();
        let palette_gen = self.palettes.gen;
        let cap = self.field_texture_cap().min(2_048);
        let http = self.http.clone();
        let original = self.capture_mode_session();
        let original_name = self.active_workspace.clone();
        let original_analyst = self.analyst_open;
        let original_fronts = self.show_fronts;
        let original_transport = self
            .views
            .iter()
            .map(|view| {
                (
                    view.timeline.playing,
                    view.timeline.speed,
                    view.timeline.loop_enabled,
                )
            })
            .collect();
        let mut pane = crate::workspace::PaneSnap::capture(&self.views[self.active]);
        pane.show_radar = false;
        pane.show_legend = false;
        pane.fields_on = Some(Vec::new());
        if crate::tiles::BasemapStyle::from_slug(&pane.basemap)
            .weather_product_kind()
            .is_some()
        {
            pane.basemap = crate::tiles::BasemapStyle::default().slug().into();
        }
        let mut pair = original.workspace.clone();
        pair.name = COMPARISON.into();
        pair.panes = vec![pane.clone(), pane];
        pair.active = 0;
        pair.link_cameras = true;
        pair.link_times = false;
        let suspended = self.undo_suspended;
        self.undo_suspended = true;
        self.apply_workspace_raw(&pair, ctx);
        self.undo_suspended = suspended;
        self.analyst_open = true;
        self.active_workspace = Some(COMPARISON.into());
        self.panel_open = false;
        for view in &mut self.views {
            view.timeline.playing = false;
            // The national map always keeps the warning clock live.
            view.timeline.following = LIGHTWEIGHT_VIEWER;
            view.timeline.seek_target = None;
            view.clear_presentation();
        }
        let model_grid = model.field().decimated_display(cap);
        let model_upload = mrms_upload(
            model_grid.as_ref().unwrap_or_else(|| model.field()),
            &table,
        );
        let mosaic_job = self.environment_job(ctx, async move {
            anyhow::ensure!(
                valid - MOSAIC_TOLERANCE <= Utc::now(),
                "Observation time is still in the future"
            );
            let keys = mrms::observation_keys(
                &http,
                mrms::REFLECTIVITY,
                valid - MOSAIC_TOLERANCE,
                (valid + MOSAIC_TOLERANCE).min(Utc::now()),
            )
            .await?;
            let mut ordered = keys;
            ordered.sort_by_key(|(at, _)| ((*at - valid).abs(), *at));
            for (advertised, key) in ordered {
                let Ok((frame, display)) =
                    mrms::fetch_frame_key_display(&http, mrms::REFLECTIVITY, &key, cap).await
                else {
                    continue;
                };
                if (frame.stamp.valid_time - valid).abs() <= MOSAIC_TOLERANCE
                    && (frame.stamp.valid_time - advertised).abs() <= chrono::Duration::minutes(1)
                {
                    return Ok((
                        frame.stamp.valid_time,
                        ReflectivityUpload::new(
                            mrms_upload(display.as_ref().unwrap_or_else(|| frame.field()), &table),
                            palette_gen,
                        ),
                        echo_comparison(model.field(), frame.field(), center, metric),
                    ));
                }
            }
            anyhow::bail!("No MRMS observation available within five minutes")
        });
        self.environment_tools.comparison = Some(ForecastComparison {
            original,
            original_name,
            original_analyst,
            original_fronts,
            original_transport,
            run,
            valid,
            model_upload: ReflectivityUpload::new(model_upload, palette_gen),
            mosaic_upload: None,
            mosaic_job: Some(mosaic_job),
            mosaic: None,
            assessment: None,
        });
    }

    pub(super) fn close_forecast_comparison(&mut self, ctx: &egui::Context, restore: bool) {
        let Some(comparison) = self.environment_tools.comparison.take() else {
            return;
        };
        self.environment_tools.clear_fields = true;
        if restore {
            let suspended = self.undo_suspended;
            self.undo_suspended = true;
            self.restore_mode_session(comparison.original, ctx);
            self.undo_suspended = suspended;
            self.active_workspace = comparison.original_name;
            self.analyst_open = comparison.original_analyst;
            self.show_fronts = comparison.original_fronts;
            // A paired map cancels outstanding field requests. Resume a pending
            // national frame immediately on return, even after a long comparison.
            if self.national_forecast() && !self.national_forecast_ready() {
                self.hrrr_fetched_hour = None;
            } else if self.lean_national_active() && !self.national_forecast() {
                let state = self.fields.entry(FL::Mrms).or_default();
                if state.metadata.is_none() {
                    state.last_fetch = None;
                }
            }
            for (view, (playing, speed, looping)) in
                self.views.iter_mut().zip(comparison.original_transport)
            {
                view.timeline.playing = playing;
                view.timeline.speed = speed;
                view.timeline.loop_enabled = looping;
            }
        }
    }

    pub(super) fn comparison_time(&self, pane: usize) -> Option<Option<DateTime<Utc>>> {
        self.comparing_forecast().then(|| {
            let comparison = self.environment_tools.comparison.as_ref().unwrap();
            if pane == 0 {
                (comparison.valid <= Utc::now()).then_some(comparison.valid)
            } else {
                comparison
                    .mosaic
                    .as_ref()
                    .and_then(|result| result.as_ref().ok())
                    .copied()
            }
        })
    }

    pub(super) fn prepare_comparison_fields(
        &mut self,
        idx: usize,
        first: bool,
        uploads: &mut Vec<(FL, MrmsUpload)>,
        draws: &mut Vec<(FL, f32)>,
        drop_fields: &mut Vec<FL>,
    ) {
        if first && self.environment_tools.clear_fields {
            drop_fields.extend(DISPLAY_LAYERS);
            self.environment_tools.clear_fields = false;
        }
        if self.comparing_forecast() {
            let comparison = self.environment_tools.comparison.as_mut().unwrap();
            if first {
                let cutoff = self.settings.gate_filter(true);
                if let Some(upload) = comparison.model_upload.take_update(&self.palettes, cutoff) {
                    uploads.push((DISPLAY_LAYERS[0], upload));
                }
                if let Some(upload) = comparison.mosaic_upload.as_mut()
                    .and_then(|mosaic| mosaic.take_update(&self.palettes, cutoff))
                {
                    uploads.push((DISPLAY_LAYERS[1], upload));
                }
            }
            draws.clear();
            if idx == 0 || matches!(&comparison.mosaic, Some(Ok(_))) {
                draws.push((DISPLAY_LAYERS[idx], 1.0));
            }
        }
    }

    pub(super) fn paint_forecast_comparison(
        &self,
        pane: usize,
        rect: egui::Rect,
        painter: &egui::Painter,
    ) {
        if !self.comparing_forecast() {
            return;
        }
        let pair = self.environment_tools.comparison.as_ref().unwrap();
        let label = if pane == 0 {
            format!("HRRR forecast · valid {}", pair.valid.format("%H:%MZ"))
        } else {
            match &pair.mosaic {
                Some(Ok(at)) => format!("MRMS observed · {}", at.format("%H:%M:%SZ")),
                Some(Err(_)) => "MRMS observation unavailable".into(),
                None => "MRMS observation loading…".into(),
            }
        };
        let y = if LIGHTWEIGHT_VIEWER && rect.width() < 560.0 { 86.0 } else { 29.0 };
        let anchor = rect.left_top() + egui::vec2(12.0, y);
        let text = painter.layout_no_wrap(
            label,
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
        );
        let bounds = egui::Rect::from_min_size(anchor, text.size());
        painter.rect_filled(
            bounds.expand2(egui::vec2(6.0, 3.0)),
            3.0,
            egui::Color32::from_black_alpha(210),
        );
        painter.galley(anchor, text, egui::Color32::WHITE);
    }

    fn infrared_candidate(&self) -> Option<InfraredRequest> {
        let pane = self.active;
        let view = self.views.get(pane)?;
        let layer = view.fields_on.iter().copied().find(|layer| match layer {
            FL::GoesVisible => true,
            FL::GoesCatalog(index) => wxdata::abi::CATALOG
                .get(*index as usize)
                .is_some_and(|entry| (1..=6).contains(&entry.band)),
            _ => false,
        })?;
        let state = self.field_state(pane, layer)?;
        let time = state.metadata.as_ref()?.1.valid_time;
        let (lon, lat) =
            crate::render::mercator::world_to_lonlat(view.camera.center.0, view.camera.center.1);
        if !crate::astro::is_dark(lat, lon, time) {
            return None;
        }
        Some(InfraredRequest {
            pane,
            layer,
            scene: view.abi_scene.unwrap_or(self.settings.abi_scene),
            time,
        })
    }

    fn env_tools_update(&mut self, ctx: &egui::Context) {
        if self.environment_tools.comparison.is_some() && !self.comparing_forecast() {
            self.close_forecast_comparison(ctx, false);
        }
        if let Some(point) = &mut self.environment_tools.point {
            if let Some(result) = point.job.as_ref().and_then(Job::result) {
                point.job = None;
                point.history = Some(result);
            }
        }
        if let Some(front) = &mut self.environment_tools.front {
            if let Some(result) = front.job.as_ref().and_then(Job::result) {
                front.job = None;
                front.observations = Some(result);
            }
        }
        if let Some(comparison) = &mut self.environment_tools.comparison {
            if let Some(result) = comparison.mosaic_job.as_ref().and_then(Job::result) {
                comparison.mosaic_job = None;
                comparison.mosaic = Some(result.map(|(time, upload, assessment)| {
                    comparison.mosaic_upload = Some(upload);
                    comparison.assessment = Some(assessment);
                    time
                }));
            }
        }
        let infrared = self.infrared_candidate();
        if let Some((original, job)) = &self.environment_tools.infrared {
            if infrared != Some(*original) {
                self.environment_tools.infrared = None;
            } else if let Some(result) = job.result() {
                let original = *original;
                self.environment_tools.infrared = None;
                match result {
                    Ok(Some((frame, display))) => {
                        let layer = FL::GoesC13;
                        let time = original.pin_decoded(&mut self.views[original.pane], &frame);
                        let lane = RequestLane::PaneField(original.pane, layer);
                        {
                            let mut requests = self.overlay_requests.lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            requests.cancel(&lane);
                            if let Some(generation) = requests.start(lane.clone(), 0) {
                                requests.finish(&lane, generation, None, Some(time));
                            }
                        }
                        self.accept_pane_field(original.pane, layer, frame, display.as_ref());
                        let state = self.pane_fields.entry((original.pane, layer)).or_default();
                        state.requested_time = Some(Some(time));
                        state.requested_scene = Some(original.scene);
                        state.last_fetch = Some(Instant::now());
                        ctx.request_repaint();
                        self.toast(
                            ToastKind::Info,
                            format!("Infrared acquired {}", time.format("%H:%M UTC")),
                        );
                    }
                    Ok(None) => self.toast(ToastKind::Info, "No infrared frame within 15 minutes"),
                    Err(error) => self.toast(
                        ToastKind::Error,
                        format!("Infrared catalog unavailable ({error})"),
                    ),
                }
            }
        }
    }

    pub(super) fn show_environment_tools(&mut self, ctx: &egui::Context) {
        self.env_tools_update(ctx);
        if self.obs_mode || self.embed || self.radar_only_active() {
            return;
        }
        let compare = self.comparing_forecast();
        let forecast = self.views[self.active].fields_on.contains(&FL::Hrrr) && !self.national_forecast();
        let can_compare = forecast && self.available_forecast_frame().is_some();
        let infrared = self.infrared_candidate();
        let has_probe =
            self.environment_tools.front.is_some() || self.environment_tools.point.is_some();
        if !(compare || forecast || infrared.is_some() || has_probe) {
            return;
        }
        let mut open_comparison = false;
        let mut close_comparison = false;
        let mut load_ir = false;
        let mut load_rain = false;
        let mut load_front = false;
        let mut close_probe = false;
        let mut change_pane = None;
        let compact = chrome::compact(ctx);
        let offset = if compact {
            egui::vec2(8.0, -150.0)
        } else {
            egui::vec2(12.0, -115.0)
        };
        let area = egui::Area::new(egui::Id::new("environment-tools"))
            .anchor(egui::Align2::LEFT_BOTTOM, offset)
            .constrain_to(self.chrome_rect)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((self.chrome_rect.width() - 36.0).clamp(200.0, 340.0));
                    if let Some(pair) = self
                        .environment_tools
                        .comparison
                        .as_ref()
                        .filter(|_| compare)
                    {
                        ui.strong("Forecast and observed radar");
                        if LIGHTWEIGHT_VIEWER && self.filters.show_alerts {
                            ui.weak("Warning polygons are live");
                        }
                        ui.label(format!(
                            "HRRR run {} · valid {}",
                            pair.run.format("%b %-d %H:%MZ"),
                            pair.valid.format("%b %-d %H:%MZ")
                        ));
                        match &pair.mosaic {
                            Some(Ok(at)) => {
                                ui.label(format!(
                                    "MRMS observed {} · {:+.1} min",
                                    at.format("%b %-d %H:%M:%SZ"),
                                    (*at - pair.valid).num_seconds() as f64 / 60.0
                                ));
                                if let Some(summary) = &pair.assessment {
                                    ui.separator();
                                    ui.weak("35+ dBZ within 100 km of the initial map center");
                                    ui.strong(summary);
                                }
                            }
                            Some(Err(error)) => {
                                ui.weak(error);
                            }
                            None => {
                                ui.weak("Finding observed MRMS…");
                            }
                        }
                        ui.horizontal_wrapped(|ui| {
                            if compact {
                                if ui
                                    .add(egui::Button::selectable(
                                        self.active == 0,
                                        "HRRR forecast",
                                    ))
                                    .named("Show HRRR forecast pane")
                                    .clicked()
                                {
                                    change_pane = Some(0);
                                }
                                if ui
                                    .add(egui::Button::selectable(
                                        self.active == 1,
                                        "MRMS observed",
                                    ))
                                    .named("Show MRMS observed pane")
                                    .clicked()
                                {
                                    change_pane = Some(1);
                                }
                            }
                            close_comparison = ui
                                .button("Close comparison")
                                .named("Close forecast comparison")
                                .clicked();
                        });
                    } else {
                        if (forecast || has_probe)
                            && ui.button("SPC changes and forecast briefing").clicked() {
                            self.open_forecast_briefing();
                        }
                        if forecast {
                            open_comparison = ui
                                .add_enabled(
                                    can_compare,
                                    egui::Button::new("Compare with observed radar"),
                                )
                                .named("Compare with observed radar")
                                .clicked();
                            if !can_compare { ui.weak("Waiting for the selected HRRR frame"); }
                        }
                        if infrared.is_some() {
                            load_ir = ui
                                .add_enabled(
                                    self.environment_tools.infrared.is_none(),
                                    egui::Button::new(
                                        if self.environment_tools.infrared.is_some() {
                                            "Looking up infrared…"
                                        } else {
                                            "Switch to infrared"
                                        },
                                    ),
                                )
                                .named("Switch to infrared")
                                .clicked();
                        }
                        if let Some(front) = &self.environment_tools.front {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(front.kind.label());
                                close_probe =
                                    ui.button("Close").named("Close front comparison").clicked();
                            });
                            if let Some(time) = front.valid {
                                ui.weak(format!("WPC analysis · {}", time.format("%b %-d %H:%MZ")));
                            }
                            load_front = ui
                                .add_enabled(
                                    front.valid.is_some() && front.job.is_none(),
                                    egui::Button::new("Compare sides"),
                                )
                                .named("Compare sides")
                                .clicked();
                            if front.valid.is_none() {
                                ui.weak("Analysis time unavailable");
                            }
                            if front.job.is_some() {
                                ui.weak("Loading surface observations…");
                            }
                            if let Some(result) = &front.observations {
                                match result {
                                    Ok(sides) => {
                                        let names = front_side_names(front.ends, front.location);
                                        for (name, observation) in names.into_iter().zip(sides) {
                                            ui.label(front_observation_text(
                                                name,
                                                observation.as_ref(),
                                                self.metric(),
                                            ));
                                        }
                                    }
                                    Err(error) => {
                                        ui.weak(format!(
                                            "Surface observations unavailable ({error})"
                                        ));
                                    }
                                }
                            }
                        } else if let Some(point) = &self.environment_tools.point {
                            ui.horizontal_wrapped(|ui| {
                                load_rain = ui
                                    .add_enabled(
                                        point.job.is_none(),
                                        egui::Button::new("Recent rainfall"),
                                    )
                                    .named("Recent rainfall")
                                    .clicked();
                                close_probe =
                                    ui.button("Close").named("Close point comparison").clicked();
                            });
                            if point.job.is_some() {
                                ui.weak("Sampling the past hour…");
                            }
                            if let Some(result) = &point.history {
                                ui.weak(format!(
                                    "{:.3}°, {:.3}° · NOAA MRMS",
                                    point.location[1], point.location[0]
                                ));
                                match result {
                                    Ok(history) => show_rain_history(ui, history, point.end),
                                    Err(error) => {
                                        ui.weak(format!("Rainfall history unavailable ({error})"));
                                    }
                                }
                            }
                        }
                    }
                });
            });
        self.mobile_occlusion.push(area.response.rect);
        if close_comparison {
            self.close_forecast_comparison(ctx, true);
        }
        if let Some(index) = change_pane {
            self.active = index;
        }
        if open_comparison {
            self.open_forecast_comparison(ctx);
        }
        if close_probe {
            self.clear_environment_point();
        }
        if load_rain {
            self.load_rainfall(ctx);
        }
        if load_front {
            self.load_front_observations(ctx);
        }
        if let Some(request) = infrared.filter(|_| load_ir) {
            let http = self.http.clone();
            let cap = self.field_texture_cap();
            let job = self.environment_job(ctx, async move {
                let Some(image) = abi::fetch_nearest(
                    &http,
                    abi::Satellite::East,
                    request.scene,
                    13,
                    request.time,
                )
                .await? else { return Ok(None) };
                let mut frame = image.into_frame_async(Utc::now()).await?;
                frame.stamp.received_time = Utc::now();
                let display = registered_display_field(&frame, cap);
                Ok(Some((frame, display)))
            });
            self.environment_tools.infrared = Some((request, job));
        }
    }
}

// A displacement between centers of echo coverage is not a storm track.
// Sample both grids at the same points, excluding gaps in either product.
fn echo_comparison(
    forecast: &mrms::MrmsField,
    observed: &mrms::MrmsField,
    [lon, lat]: [f64; 2],
    metric: bool,
) -> String {
    use crate::geo::{compass, fmt_distance, great_circle};
    let width = 111.2 * lat.to_radians().cos().max(0.05);
    let mut sums = [[0.0; 2]; 2];
    let mut counts = [0; 2];
    let (mut total, mut valid) = (0, 0);
    for y in -20..=20 {
        for x in -20..=20 {
            if x * x + y * y > 20 * 20 {
                continue;
            }
            total += 1;
            let a = lon + f64::from(x) * 5.0 / width;
            let b = lat + f64::from(y) * 5.0 / 111.2;
            let (Some(f), Some(o)) = (forecast.sample_nearest(a, b), observed.sample_nearest(a, b))
            else {
                continue;
            };
            valid += 1;
            for (i, z) in [f, o].into_iter().enumerate() {
                if z >= 35.0 {
                    counts[i] += 1;
                    sums[i][0] += a;
                    sums[i][1] += b;
                }
            }
        }
    }
    if valid * 4 < total * 3 {
        return "Insufficient overlapping coverage".into();
    }
    match counts {
        [0, 0] => "No strong echoes sampled on either map".into(),
        [_, 0] => "Strong echoes only in the forecast samples".into(),
        [0, _] => "Strong echoes only in the radar samples".into(),
        [a, b] if a < 4 || b < 4 => "Too few echoes to estimate an offset".into(),
        [a, b] => {
            let (km, bearing) = great_circle(
                sums[0].map(|v| v / f64::from(a)),
                sums[1].map(|v| v / f64::from(b)),
            );
            if km < 5.0 {
                return "Echo centers agree within 5 km".into();
            }
            format!(
                "Observed echo center ~{} {} of forecast",
                fmt_distance(km, metric, 0),
                compass(bearing as f32)
            )
        }
    }
}

fn pick_front(
    analysis: &wxdata::fronts::SurfaceAnalysis,
    cam: Camera,
    rect: egui::Rect,
    pos: egui::Pos2,
) -> Option<FrontSelection> {
    let project = |point: (f64, f64)| {
        let w = crate::render::mercator::lonlat_to_world(point.0, point.1);
        let vp = (rect.width(), rect.height());
        cam.point_visible(w, vp).then(|| {
            let (x, y) = cam.world_to_screen(w, vp);
            rect.min + egui::vec2(x, y)
        })
    };
    analysis
        .fronts
        .iter()
        .filter(|front| front.kind != FrontKind::Trough)
        .flat_map(|front| front.pts.windows(2).map(move |points| (front.kind, points)))
        .filter_map(|(kind, points)| {
            let a = project(points[0])?;
            let b = project(points[1])?;
            let delta = b - a;
            if delta.length_sq() < 1.0 {
                return None;
            }
            let along = ((pos - a).dot(delta) / delta.length_sq()).clamp(0.0, 1.0);
            let distance = pos.distance(a + delta * along);
            let location = [
                points[0].0 + f64::from(along) * (points[1].0 - points[0].0),
                points[0].1 + f64::from(along) * (points[1].1 - points[0].1),
            ];
            (distance <= 14.0).then_some((
                distance,
                FrontSelection {
                    kind,
                    location,
                    ends: [[points[0].0, points[0].1], [points[1].0, points[1].1]],
                    valid: analysis.valid,
                    job: None,
                    observations: None,
                },
            ))
        })
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, front)| front)
}

fn front_side_names(ends: [[f64; 2]; 2], center: [f64; 2]) -> [&'static str; 2] {
    let tangent = [
        (ends[1][0] - ends[0][0]) * center[1].to_radians().cos(),
        ends[1][1] - ends[0][1],
    ];
    let normal_bearing = (-tangent[1]).atan2(tangent[0]).to_degrees();
    let names = [
        "North side",
        "Northeast side",
        "East side",
        "Southeast side",
        "South side",
        "Southwest side",
        "West side",
        "Northwest side",
    ];
    let label = |bearing: f64| names[((bearing.rem_euclid(360.0) / 45.0).round() as usize) % 8];
    [label(normal_bearing), label(normal_bearing + 180.0)]
}

fn nearest_front_observations(
    stations: &[SurfaceOb],
    center: [f64; 2],
    ends: [[f64; 2]; 2],
    valid: DateTime<Utc>,
) -> [Option<SurfaceOb>; 2] {
    let mut closest: [Option<&SurfaceOb>; 2] = [None, None];
    let mut distances = [100.0, 100.0];
    let [a, b] = ends;
    for station in stations {
        let Some(at) = station
            .obs_time
            .and_then(|time| DateTime::from_timestamp(time, 0))
        else {
            continue;
        };
        if at > valid || valid - at > FRONT_TOLERANCE {
            continue;
        }
        let side =
            (b[0] - a[0]) * (station.lat - center[1]) - (b[1] - a[1]) * (station.lon - center[0]);
        if !side.is_finite() || side.abs() < 1e-9 {
            continue;
        }
        let index = usize::from(side < 0.0);
        let distance = crate::geo::great_circle(center, [station.lon, station.lat]).0;
        if distance < distances[index]
            || (distance == distances[index]
                && closest[index].is_none_or(|current| station.obs_time > current.obs_time))
        {
            distances[index] = distance;
            closest[index] = Some(station);
        }
    }
    closest.map(|station| station.cloned())
}

fn front_observation_text(name: &str, station: Option<&SurfaceOb>, metric: bool) -> String {
    let Some(station) = station else {
        return format!("{name} · observation unavailable");
    };
    let temperature = |number: Option<f32>| {
        number.map_or("—".to_owned(), |c| {
            if metric {
                format!("{c:.0}°C")
            } else {
                format!("{:.0}°F", c * 1.8 + 32.0)
            }
        })
    };
    let wind = match (station.wspd_kt, station.wdir_deg) {
        (Some(0.0), _) => "Calm".into(),
        (Some(speed), Some(direction)) => format!("{direction:03.0}° at {speed:.0} kt"),
        (Some(speed), None) if station.variable_wind => format!("Variable at {speed:.0} kt"),
        (Some(speed), None) => format!("{speed:.0} kt · direction unavailable"),
        (None, _) => "Wind unavailable".into(),
    };
    let time = station
        .obs_time
        .and_then(|time| DateTime::from_timestamp(time, 0))
        .unwrap();
    format!(
        "{name} · {} · {} UTC\nTemperature {} · Dewpoint {}\n{wind}",
        station.icao,
        time.format("%H:%M"),
        temperature(station.temp_c),
        temperature(station.dewp_c)
    )
}

fn wet_passages(samples: &[(DateTime<Utc>, Option<f32>)]) -> usize {
    let mut wet = false;
    let mut passages = 0;
    for rate in samples.iter().filter_map(|(_, rate)| *rate) {
        if rate > 0.0 && !wet {
            passages += 1;
        }
        wet = rate > 0.0;
    }
    passages
}

fn show_rain_history(ui: &mut egui::Ui, history: &RainHistory, end: DateTime<Utc>) {
    let available = history
        .samples
        .iter()
        .filter(|(_, rate)| rate.is_some())
        .count();
    if available == 0 {
        ui.weak("No precipitation-rate observations in this window");
        return;
    }
    ui.label(format!(
        "{} wet periods separated by observed dry scans",
        wet_passages(&history.samples)
    ));
    let peak = history
        .samples
        .iter()
        .filter_map(|(_, rate)| *rate)
        .fold(1.0, f32::max);
    let desired = egui::vec2(ui.available_width().clamp(150.0, 310.0), 60.0);
    let (chart, painter) = ui.allocate_painter(desired, egui::Sense::hover());
    let rect = chart.rect.shrink(3.0);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let mut previous = None;
    for &(time, rate) in &history.samples {
        let x = rect.right() - rect.width() * (end - time).num_seconds() as f32 / 3600.0;
        let Some(rate) = rate else {
            previous = None;
            continue;
        };
        let pos = egui::pos2(x, rect.bottom() - rect.height() * rate / peak);
        if let Some((last, from)) = previous {
            if time - last <= chrono::Duration::minutes(3) {
                painter.line_segment(
                    [from, pos],
                    egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
                );
            }
        }
        painter.circle_filled(pos, 1.5, ui.visuals().selection.stroke.color);
        previous = Some((time, pos));
    }
    ui.weak(format!(
        "{}–{} UTC · 0–{peak:.0} mm/h",
        (end - RAIN_HOUR).format("%H:%M"),
        end.format("%H:%M")
    ));
    ui.collapsing("Sample times and rates", |ui| {
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                for (at, rate) in &history.samples {
                    ui.label(format!(
                        "{} UTC · {}",
                        at.format("%H:%M:%S"),
                        rate.map_or_else(|| "Unavailable".into(), |rate| format!("{rate:.1} mm/h"))
                    ));
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> DateTime<Utc> {
        value.parse().unwrap()
    }

    #[test]
    fn comparison_distinguishes_echo_offset_from_missing_observations() {
        let mut radar = mrms::MrmsField {
            nx: 100, ny: 100, values: vec![0.; 10_000],
            lon_west: -100., lon_east: -96., lat_north: 37., lat_south: 33.,
            time: at("2026-12-14T22:00:00Z"),
        };
        let mut model = radar.clone();
        for row in 40..60 {
            model.values[row * 100 + 40..row * 100 + 45].fill(40.);
            radar.values[row * 100 + 55..row * 100 + 60].fill(40.);
        }
        let compare = |f: &mrms::MrmsField, o: &mrms::MrmsField| echo_comparison(f, o, [-98., 35.], false);
        assert!(compare(&model, &radar).contains("mi E of forecast"));
        assert!(compare(&model, &model).contains("agree"));
        radar.values.fill(0.);
        assert!(compare(&model, &radar).contains("only in the forecast"));
        assert!(compare(&radar, &model).contains("only in the radar"));
        radar.values.fill(f32::NAN);
        assert!(compare(&model, &radar).contains("Insufficient"));
    }

    #[test]
    fn rain_gaps_do_not_count_as_observed_dry_passages() {
        let begin = at("2026-12-05T22:00:00Z");
        let values = [Some(4.0), None, Some(3.0), Some(0.0), Some(7.0)];
        let samples: Vec<_> = values
            .into_iter()
            .enumerate()
            .map(|(index, value)| (begin + chrono::Duration::minutes(2 * index as i64), value))
            .collect();
        assert_eq!(wet_passages(&samples), 2);
    }

    #[test]
    fn darkness_uses_image_time_across_utc_midnight() {
        assert!(crate::astro::is_dark(
            34.1,
            -98.5,
            at("2026-12-06T03:00:00Z")
        ));
        assert!(!crate::astro::is_dark(
            34.1,
            -98.5,
            at("2026-12-05T20:00:00Z")
        ));
        assert!(crate::astro::is_dark(
            72.0,
            -150.0,
            at("2026-12-05T21:00:00Z")
        ));
    }

    #[test]
    fn front_stations_use_nearest_observations_available_at_analysis() {
        let stations = wxdata::metar::parse(
            r#"[
          {"icaoId":"N", "lat":35.3,"lon":-97,"obsTime":0},
          {"icaoId":"S", "lat":34.8,"lon":-97,"obsTime":11000},
          {"icaoId":"FUTURE", "lat":34.9,"lon":-97,"obsTime":12001},
          {"icaoId":"STALE", "lat":35.2,"lon":-97,"obsTime":4000}]"#,
        );
        let ends = [[-98.0, 35.0], [-96.0, 35.0]];
        let center = [-97.0, 35.0];
        let [north, south] = nearest_front_observations(
            &stations,
            center,
            ends,
            DateTime::from_timestamp(12000, 0).unwrap(),
        );
        assert!(north.is_none());
        assert_eq!(south.unwrap().icao, "S");
        assert_eq!(front_side_names(ends, center), ["North side", "South side"]);
    }

    #[test]
    fn infrared_switch_pins_the_decoded_observation_time() {
        use wxdata::field::{DataClass, DataStamp, FieldFrame, QualitySummary};
        use wxdata::timecoord::{self, TimePolicy, TimedFrame};

        let start = at("2026-12-07T02:26:18Z");
        let observed = at("2026-12-07T02:27:37Z");
        let camera = Camera::at_lonlat(-97.5, 35.12, 5.0);
        let mut view = MapView::new(None, camera);
        view.fields_on.insert(FL::GoesVisible);
        let request = InfraredRequest { pane: 0, layer: FL::GoesVisible, scene: abi::Scene::Conus, time: start };
        let frame = FieldFrame::new(abi::descriptor_for_band(13).unwrap(), mrms::MrmsField {
            values: vec![272.0; 4], nx: 2, ny: 2, lon_west: -98.0, lon_east: -97.0,
            lat_north: 36.0, lat_south: 35.0, time: observed,
        }, DataStamp {
            source_identity: "GOES C13 fixture".into(), issue_time: None, run_time: None,
            valid_time: observed, received_time: observed, class: DataClass::Observed,
            quality: QualitySummary::Unknown, available_members: None,
        });
        let frames = [TimedFrame { valid: observed, value: () }];
        let tolerance = chrono::Duration::minutes(2);
        assert!(timecoord::align(&frames, start, TimePolicy::NearestPast, tolerance).is_none());

        request.pin_decoded(&mut view, &frame);
        let pinned = view.satellite.time.unwrap();
        assert_eq!(pinned, observed);
        assert!(!view.satellite.follow_radar);
        assert!(!view.fields_on.contains(&FL::GoesVisible));
        assert!(view.fields_on.contains(&FL::GoesC13));
        assert_eq!(view.camera, camera);
        assert!(timecoord::align(&frames, pinned, TimePolicy::NearestPast, tolerance).is_some());
    }
}
