//! Forecast fields have their own clock, independent of radar and alerts.
mod playback;
use super::{fit_text, fs, ph, HookEchoApp, Layer};
use crate::{
    app::{
        field_index_upload,
        forecast_briefing::{spawn, Job},
    },
    render::{
        field_ramps::{self, FieldRamp, FieldScale},
        mercator::world_to_lonlat,
        FieldLayer as FL, MrmsUpload,
    },
    settings::{ForecastModel as Model, ModelProduct as Product, WeatherLayerPrefs},
    timefmt::fmt_date_clock,
    ui::a11y::Named as _,
};
use chrono::{DateTime, Utc};
use egui::{pos2, vec2, Align2, Button, Rect, RichText, Sense, Ui};
use playback::Playback;
use std::time::Duration;
use wxdata::{
    clock::Instant,
    global::{self, GlobalModel},
    hrrr,
    mrms::MrmsField,
};

const LAYER: FL = FL::ModelForecast;
const SETTLE: Duration = Duration::from_millis(320);
const IDLE_CACHE: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(90);
const MODELS: [Model; 6] = [
    Model::Hrrr,
    Model::Rrfs,
    Model::Gfs,
    Model::Ecmwf,
    Model::GefsMean,
    Model::EpsMean,
];

#[derive(Clone, Copy)]
enum Provider {
    Regional(hrrr::Model),
    Global(GlobalModel),
}

impl Model {
    fn provider(self) -> Provider {
        match self {
            Self::Hrrr => Provider::Regional(hrrr::Model::Hrrr),
            Self::Rrfs => Provider::Regional(hrrr::Model::Rrfs),
            Self::Gfs => Provider::Global(GlobalModel::Gfs),
            Self::Ecmwf => Provider::Global(GlobalModel::EcmwfHighRes),
            Self::GefsMean => Provider::Global(GlobalModel::GefsMean),
            Self::EpsMean => Provider::Global(GlobalModel::EpsMean),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Hrrr => "HRRR",
            Self::Rrfs => "RRFS",
            Self::Gfs => "GFS",
            Self::Ecmwf => "ECMWF",
            Self::GefsMean => "GEFS mean",
            Self::EpsMean => "EPS mean",
        }
    }

    fn description(self, hour: u16) -> &'static str {
        match self {
            Self::Hrrr => "NOAA · Regional detail · 3 km · 48 hours",
            Self::Rrfs => "NOAA · Regional detail · 3 km · 84 hours",
            Self::Gfs => "NOAA · Global · 0.25° · 16 days",
            Self::Ecmwf => "ECMWF Open Data · IFS · 0.1° · North America",
            Self::GefsMean if hour > 240 => "NOAA · Ensemble average · 0.5° · 16 days",
            Self::GefsMean => "NOAA · Ensemble average · 0.25° · 16 days",
            Self::EpsMean => "ECMWF Open Data · 51-member average · 0.25°",
        }
    }

    fn has_native_reflectivity(self) -> bool {
        matches!(self, Self::Hrrr | Self::Rrfs | Self::Gfs)
    }

    fn supports(self, product: Product, hour: u16) -> bool {
        if hour == 0 && (product == Product::Precipitation
            || (product == Product::Reflectivity && self == Self::GefsMean))
        {
            return false;
        }
        // The 00 UTC run has the longest forecast window for each source.
        match self.provider() {
            Provider::Regional(m) => m.supports_forecast_hour(0, hour),
            Provider::Global(m) => m.supports_forecast_hour(0, hour),
        }
    }

    fn hours(self, product: Product) -> Vec<u16> {
        let max = match self.provider() {
            Provider::Regional(m) => m.definition().max_forecast_hour,
            Provider::Global(m) => m.definition().max_forecast_hour,
        };
        (0..=max).filter(|&h| self.supports(product, h)).collect()
    }
}

impl Product {
    fn ramp(self) -> &'static FieldRamp {
        match self {
            Self::Reflectivity => &field_ramps::MODEL_REFLECTIVITY,
            Self::Precipitation => &field_ramps::MODEL_PRECIPITATION,
            Self::Temperature => &field_ramps::MODEL_TEMPERATURE,
        }
    }

    fn upload(self, field: &MrmsField) -> MrmsUpload {
        let ramp = self.ramp();
        let FieldScale::Ramp { stops, .. } = ramp.scale else {
            unreachable!()
        };
        field_index_upload(
            field,
            |v| ramp.index(v),
            field_ramps::bake_ramp_lut(stops, ramp.alpha),
        )
    }

    fn label(self) -> &'static str {
        match self {
            Self::Reflectivity => "Reflectivity",
            Self::Precipitation => "Precipitation",
            Self::Temperature => "Temperature",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    product: Product,
    model: Model,
    hour: u16,
}

impl Selection {
    fn estimated(self) -> bool {
        self.product == Product::Reflectivity && !self.model.has_native_reflectivity()
    }

    fn label(self) -> &'static str {
        if self.estimated() { "Estimated dBZ" } else { self.product.label() }
    }

    fn new(prefs: &WeatherLayerPrefs) -> Self {
        let model = prefs.forecast_model;
        let product = prefs.model_product;
        let requested = prefs.model_hour;
        let hour = if model.supports(product, requested) {
            requested
        } else {
            model
                .hours(product)
                .into_iter()
                .min_by_key(|h| h.abs_diff(requested))
                .unwrap_or_default()
        };
        Self {
            model,
            hour,
            product,
        }
    }

    async fn load(
        self,
        http: &reqwest::Client,
        pinned: Option<DateTime<Utc>>,
    ) -> anyhow::Result<Frame> {
        let product = match self.product {
            Product::Reflectivity => hrrr::MapProduct::Reflectivity,
            Product::Precipitation => hrrr::MapProduct::Precipitation,
            Product::Temperature => hrrr::MapProduct::Temperature,
        };
        let (grid, run, start) = match self.model.provider() {
            Provider::Regional(m) => {
                hrrr::fetch_map_field(http, m, product, self.hour, pinned).await?
            }
            Provider::Global(m) if self.estimated() => {
                let fc = global::fetch_estimated_reflectivity(http, m, self.hour, pinned).await?;
                (fc.field, fc.run, None)
            }
            Provider::Global(m) => {
                global::fetch_map_field(http, m, product, self.hour, pinned).await?
            }
        };
        anyhow::ensure!(
            grid.time == run + chrono::Duration::hours(i64::from(self.hour))
                && start.is_none_or(|h| h < self.hour),
            "Incorrect forecast interval"
        );
        Ok(Frame {
            key: self,
            run,
            start,
            upload: self.product.upload(&grid),
            grid,
            loaded: Instant::now(),
        })
    }
}

struct Frame {
    key: Selection,
    grid: MrmsField,
    run: DateTime<Utc>,
    /// Start of the provider's accumulation interval, in hours from the run.
    start: Option<u16>,
    upload: MrmsUpload,
    loaded: Instant,
}

#[derive(Default)]
pub(super) struct State {
    selected: Option<Selection>,
    pending: Option<Job<Frame>>,
    playback: Option<Playback>,
    // Arm only the requested lead and workspace. A late download must
    // never start a loop after a seek, source change or workspace switch.
    autoplay: Option<(Selection, usize)>,
    rate: playback::Rate,
    cache: Vec<Frame>,
    uploaded: Option<(Selection, Instant)>,
    next: Option<Instant>,
    failed: bool,
    scrubbing: bool,
}

impl State {
    fn select(&mut self, key: Option<Selection>, now: Instant) {
        if self.selected == key {
            return;
        }
        self.cancel_loop();
        // Dropping the job aborts it. Never relabel another source or lead.
        self.pending = None;
        self.selected = key;
        self.failed = false;
        self.next = Some(now + SETTLE);
    }

    fn start_when_ready(&mut self, key: Selection, slot: usize, now: Instant) {
        if self.autoplay != Some((key, slot)) {
            self.autoplay = None;
        } else if self.frame(key).is_some() && self.pending.is_none() {
            self.autoplay = None;
            self.toggle_play(key, slot, now);
        }
    }

    fn frame(&self, key: Selection) -> Option<&Frame> {
        self.cache.iter().find(|f| f.key == key)
    }

    fn accept(&mut self, result: Result<Frame, String>, now: Instant) {
        self.pending = None;
        match result {
            Ok(frame) if Some(frame.key) == self.selected => {
                self.failed = false;
                self.cache.retain(|f| f.key != frame.key);
                self.cache.insert(0, frame);
                // Keep a small working set for switching models, never raw GRIB.
                self.cache.truncate(3);
            }
            Ok(_) => (),
            Err(error) => {
                log::warn!("Model forecast {:?}: {error}", self.selected);
                self.failed = true;
                self.next = Some(now + RETRY);
            }
        }
    }
}

impl HookEchoApp {
    pub(in crate::app) fn layer_model_on(&self) -> bool {
        self.layer_prefs().models
            && !self.layers_paused()
            && self.monitor.is_none()
            && !(self.lean_national_active() && self.national_timeline.previewing())
            && self
                .views
                .get(self.active)
                .is_some_and(|v| v.timeline.following && !v.timeline.cut_playback)
    }

    // A retry refreshes the selected field in place. Keep any pending autoplay
    // intent, but never restart a loop the user paused or scrubbed.
    pub(in crate::app) fn retry_model_frame(&mut self) {
        let state = &mut self.weather_layers.models;
        if state.failed && state.pending.is_none() {
            state.next = None;
            state.failed = false;
        }
    }

    fn displayed_model(&self) -> Selection {
        self.weather_layers
            .models
            .displayed(Selection::new(self.layer_prefs()), self.layer_slot())
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn national_model(&mut self, name: &str) {
        let model = match name {
            "HRRR" => Model::Hrrr,
            "Euro" => Model::Ecmwf,
            "GFS" => Model::Gfs,
            "RRFS" => Model::Rrfs,
            "GEFS" => Model::GefsMean,
            "EPS" => Model::EpsMean,
            _ => return,
        };
        self.set_national_source(false);
        let prefs = self.layer_prefs_mut();
        prefs.models = true;
        prefs.forecast_model = model;
        // National shortcuts always compare reflectivity, even after a manual field change.
        prefs.model_product = Product::Reflectivity;
        prefs.model_hour = if model == Model::Hrrr { 3 } else { 6 };
        if prefs.model_opacity == 0 { prefs.model_opacity = 100; }
        let key = Selection::new(prefs);
        let slot = self.layer_slot();
        let state = &mut self.weather_layers.models;
        state.cancel_loop();
        state.select(Some(key), Instant::now());
        state.next = None;
        state.failed = false;
        state.scrubbing = false;
        state.autoplay = Some((key, slot));
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn national_model_play(&mut self) {
        let key = self.displayed_model();
        if self.weather_layers.models.autoplay.take().is_some() {
            return;
        }
        if self.model_playing() || self.model_visible(key) {
            self.toggle_model_loop();
        } else {
            let slot = self.layer_slot();
            let state = &mut self.weather_layers.models;
            state.autoplay = Some((key, slot));
            state.next = None;
            state.failed = false;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn national_model_info(&self) -> serde_json::Value {
        let key = self.displayed_model();
        let state = &self.weather_layers.models;
        let frame = state.frame(key);
        let (hours, index) = self.phone_model_hours();
        let ramp = key.product.ramp();
        let FieldScale::Ramp { stops, .. } = ramp.scale else { unreachable!() };
        let ticks = self.model_ticks(key.product).iter().map(|&raw| {
            let (v, unit) = ramp.label_value(raw, &self.settings);
            ((ramp.index(raw) as f32 - 2.) / 253., (v * 100.).round() / 100., unit)
        }).collect::<Vec<_>>();
        serde_json::json!({
            "name": match key.model {
                Model::Ecmwf => "Euro", Model::GefsMean => "GEFS",
                Model::EpsMean => "EPS", m => m.label(),
            },
            "title": match key.product {
                Product::Reflectivity if key.estimated() => "Estimated reflectivity",
                Product::Reflectivity => "Simulated reflectivity",
                Product::Temperature => "2 m temperature",
                Product::Precipitation => "Precipitation",
            },
            "reflectivity": key.product == Product::Reflectivity,
            "estimated": key.estimated(),
            "label": key.model.label(),
            "hours": hours, "index": index, "stops": stops, "ticks": ticks,
            "window": state.playback.as_ref().map(|p| p.hours()),
            "playing": self.model_playing() || state.autoplay.is_some(),
            "status": if self.layer_prefs().model_opacity == 0 { "Forecast hidden".into() } else { self.model_time(key) },
            "run": frame.map(|f| fmt_date_clock(f.run, self.active_tz())),
            "interval": frame.and_then(|f| f.start).map(|start| key.hour - start),
            "reading": frame.filter(|_| self.model_visible(key)).map(|f| self.model_reading(f)),
            "radar": !self.model_only(self.active),
            "loop": state.playback.as_ref().map(|p| p.status(state.pending.is_some())),
            "failed": state.selected == Some(key) && state.failed,
        })
    }

    pub(super) fn sync_layers_model(&mut self, ctx: &egui::Context) {
        let Some(key) = self
            .layer_model_on()
            .then(|| Selection::new(self.layer_prefs()))
        else {
            let state = &mut self.weather_layers.models;
            state.autoplay = None;
            if state.selected.is_some() {
                let now = Instant::now();
                state.select(None, now);
                state.scrubbing = false;
                state.next = Some(now + IDLE_CACHE);
                ctx.request_repaint_after(IDLE_CACHE);
            } else if !state.cache.is_empty() && state.next.is_some_and(|t| Instant::now() >= t) {
                state.cache.clear();
            }
            return;
        };
        let prefs = self.layer_prefs_mut();
        prefs.model_product = key.product;
        prefs.model_hour = key.hour;
        prefs.model_opacity = prefs.model_opacity.min(100);
        let now = Instant::now();
        let slot = self.layer_slot();
        let state = &mut self.weather_layers.models;
        state.select(Some(key), now);
        if state.playback.as_ref().is_some_and(|p| p.slot != slot) {
            state.cancel_loop();
        }
        if let Some(result) = state.pending.as_ref().and_then(Job::take) {
            if state.playing() {
                state.accept_step(result);
            } else {
                state.accept(result, now);
            }
        }
        state.start_when_ready(key, slot, now);
        if std::mem::take(&mut state.scrubbing) {
            state.next = Some(now + SETTLE);
            ctx.request_repaint_after(SETTLE);
            return;
        }
        if state.pending.is_some() {
            return;
        }
        if state.playing() {
            // Panning away from a regional grid suspends the clock and prefetch.
            // Re-entering coverage repaints the map and resumes the same run.
            if !self.model_visible(self.displayed_model()) {
                return;
            }
            let state = &mut self.weather_layers.models;
            match state.tick(key, now) {
                Ok(deadline) => ctx.request_repaint_after(deadline.saturating_duration_since(now)),
                Err(next) => {
                    let run = state.playback.as_ref().unwrap().run;
                    let http = self.http.clone();
                    self.weather_layers.models.pending = Some(spawn(self, ctx, async move {
                        next.load(&http, Some(run)).await
                    }));
                }
            }
            return;
        }
        let mut next = state.next.unwrap_or(now);
        if let Some(frame) = state.frame(key) {
            let interval = match key.model.provider() {
                Provider::Regional(_) => 15,
                Provider::Global(_) => 60,
            };
            next = next.max(frame.loaded + Duration::from_secs(60 * interval));
        }
        if next > now {
            ctx.request_repaint_after(next - now);
            return;
        }
        state.cancel_loop();
        let http = self.http.clone();
        self.weather_layers.models.pending =
            Some(spawn(self, ctx, async move { key.load(&http, None).await }));
    }

    fn model_center(&self) -> [f64; 2] {
        let (x, y) = self.views[self.active].camera.center;
        let (lon, lat) = world_to_lonlat(x.rem_euclid(1.), y);
        [lon, lat]
    }

    // A clear composite can have empty cells. Check domain bounds, not echo strength.
    fn model_covers_center(&self, frame: &Frame) -> bool {
        let [lon, lat] = self.model_center();
        let field = &frame.grid;
        let lon = (lon - field.lon_west).rem_euclid(360.) + field.lon_west;
        lon <= field.lon_east && (field.lat_south..=field.lat_north).contains(&lat)
    }

    fn model_visible(&self, key: Selection) -> bool {
        self.layer_prefs().model_opacity > 0
            && self
                .weather_layers
                .models
                .frame(key)
                .is_some_and(|f| self.model_covers_center(f))
    }

    // Keep the radar timeline running. Only suppress the observed imagery once
    // we have a visible matching frame, and never affect adjacent analysis panes.
    pub(in crate::app) fn model_only(&self, pane: usize) -> bool {
        let prefs = self.layer_prefs();
        pane == self.active
            && !prefs.model_show_radar
            && prefs.models
            && !self.radar_only_active()
            && self.layer_model_on()
            && self.model_visible(self.displayed_model())
    }

    pub(in crate::app) fn prepare_layers_model(
        &mut self,
        pane: usize,
        uploads: &mut Vec<(FL, MrmsUpload)>,
        draws: &mut Vec<(FL, f32)>,
        drops: &mut Vec<FL>,
    ) {
        if pane != self.active {
            return;
        }
        let target = self.layer_model_on().then(|| self.displayed_model());
        let opacity = self.layer_prefs().model_opacity.min(100) as f32 / 100.;
        let state = &self.weather_layers.models;
        let Some(frame) = target.and_then(|key| state.frame(key)) else {
            if self.weather_layers.models.uploaded.take().is_some() {
                drops.push(LAYER);
            }
            return;
        };
        if !self.model_covers_center(frame) || opacity == 0. {
            return;
        }
        let id = (frame.key, frame.loaded);
        if state.uploaded != Some(id) {
            uploads.push((LAYER, frame.upload.clone()));
            self.weather_layers.models.uploaded = Some(id);
        }
        draws.push((LAYER, opacity));
    }

    fn model_reading(&self, frame: &Frame) -> String {
        let pin = self
            .analysis_pin
            .filter(|_| self.analysis_grid() || self.interface_pin_enabled());
        let label = if pin.is_some() { "Pin" } else { "Center" };
        let value = self.model_value(frame, pin.unwrap_or_else(|| self.model_center()));
        format!("{label}  {value}")
    }

    pub(in crate::app) fn model_probe(&self, pane: usize, point: [f64; 2]) -> Option<String> {
        if !self.model_only(pane) {
            return None;
        }
        let f = self.weather_layers.models.frame(self.displayed_model())?;
        Some(self.model_value(f, point))
    }

    pub(in crate::app) fn model_header(&self, pane: usize) -> Option<(String, String)> {
        if !self.model_only(pane) {
            return None;
        }
        let key = self.displayed_model();
        Some((self.phone_model_label(), self.model_time(key)))
    }

    fn model_value(&self, frame: &Frame, [x, y]: [f64; 2]) -> String {
        let product = frame.key.product;
        let x = (x - frame.grid.lon_west).rem_euclid(360.) + frame.grid.lon_west;
        let Some(raw) = frame.grid.sample_bilinear(x, y).filter(|v| v.is_finite()) else {
            return "—".into();
        };
        let (v, unit) = product.ramp().label_value(raw, &self.settings);
        match product {
            Product::Reflectivity if raw < 5. => "<5 dBZ".into(),
            Product::Reflectivity => format!("{v:.0} dBZ"),
            Product::Precipitation if unit == "in" && v > 0. && v < 0.01 => "<0.01 in".into(),
            Product::Precipitation if unit == "in" => format!("{v:.2} in"),
            Product::Precipitation => format!("{v:.1} mm"),
            Product::Temperature => format!("{v:.0}{unit}"),
        }
    }

    pub(super) fn layers_models_subtitle(&self) -> String {
        let key = self.displayed_model();
        let prefix = if self.layer_model_on() {
            key.label()
        } else {
            "Paused"
        };
        format!("{prefix} · {} · +{} h", key.model.label(), key.hour)
    }

    fn model_time(&self, key: Selection) -> String {
        let state = &self.weather_layers.models;
        if !self.layer_model_on() {
            return "Paused · Return to live radar".into();
        }
        let failed = state.selected == Some(key) && state.failed;
        if let Some(frame) = state.frame(key) {
            if !self.model_covers_center(frame) {
                return "Outside forecast area · Layer paused".into();
            }
            let prefix = if failed { "Cached · Valid" } else { "Valid" };
            format!(
                "{prefix} {}",
                fmt_date_clock(frame.grid.time, self.active_tz())
            )
        } else if failed {
            "Unavailable · Retrying automatically".into()
        } else {
            "Loading forecast…".into()
        }
    }

    // The phone deck and the detailed Models card share one playhead and cache.
    pub(in crate::app) fn phone_model_label(&self) -> String {
        let key = self.displayed_model();
        format!("{} · {}", key.model.label(), key.label())
    }

    pub(in crate::app) fn phone_model_times(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        let key = self.displayed_model();
        let frame = self.weather_layers.models.frame(key)?;
        (self.layer_model_on() && self.model_visible(key)).then_some((frame.grid.time, frame.run))
    }

    pub(in crate::app) fn phone_model_status(&self) -> String {
        let key = self.displayed_model();
        let state = &self.weather_layers.models;
        let failed = state.selected == Some(key) && state.failed;
        if !self.layer_model_on() {
            return "Forecast paused".into();
        }
        if self.layer_prefs().model_opacity == 0 {
            return "Forecast hidden".into();
        }
        if let Some(frame) = state.frame(key) {
            if !self.model_covers_center(frame) {
                return "Outside forecast area".into();
            }
            let date = self.active_tz().map_or(frame.grid.time.date_naive(), |tz| {
                frame.grid.time.with_timezone(&tz).date_naive()
            });
            let label = if failed { "Cached" } else { "Valid" };
            return format!("{label} {} · +{} h", date.format("%b %-d"), key.hour);
        }
        let label = if failed { "Retrying" } else { "Loading" };
        format!("{label} +{} h", key.hour)
    }

    pub(in crate::app) fn phone_model_title(&self) -> String {
        let key = self.displayed_model();
        let state = &self.weather_layers.models;
        let Some(frame) = state.frame(key).filter(|_| self.model_visible(key)) else {
            return self.phone_model_status().to_uppercase();
        };
        let status = if state.selected == Some(key) && state.failed {
            "CACHED".to_owned()
        } else if state.playback.is_some() && !state.playing() {
            "PAUSED".to_owned()
        } else if let Some(start) = frame.start {
            format!("{} H TOTAL", key.hour - start)
        } else {
            "FORECAST VALID".to_owned()
        };
        format!("{status} · +{} h", key.hour)
    }

    pub(in crate::app) fn phone_model_legend(&self, ui: &mut Ui, rect: Rect) {
        let mut legend = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        legend.spacing_mut().item_spacing.y = 0.;
        self.model_scale(&mut legend, self.displayed_model().product);
    }

    /// When the selected hour requires a different model cycle, its valid
    /// time is not known until the new grid arrives. Show the lead alone.
    pub(in crate::app) fn phone_model_valid_time(
        &self,
        run: DateTime<Utc>,
        hour: u16,
    ) -> Option<DateTime<Utc>> {
        use chrono::Timelike;
        let supported = match self.displayed_model().model.provider() {
            Provider::Regional(m) => m.supports_forecast_hour(run.hour(), hour),
            Provider::Global(m) => m.supports_forecast_hour(run.hour(), hour),
        };
        supported.then(|| run + chrono::Duration::hours(i64::from(hour)))
    }

    pub(in crate::app) fn phone_model_hours(&self) -> (Vec<u16>, usize) {
        let key = self.displayed_model();
        let hours = key.model.hours(key.product);
        let index = hours.binary_search(&key.hour).unwrap_or_default();
        (hours, index)
    }

    pub(in crate::app) fn phone_seek_model(&mut self, hour: u16, dragging: bool) {
        self.weather_layers.models.cancel_loop();
        self.weather_layers.models.autoplay = None;
        self.weather_layers.models.scrubbing = dragging;
        self.layer_prefs_mut().model_hour = hour;
    }

    pub(in crate::app) fn phone_model_rate(&self) -> &'static str {
        self.weather_layers.models.rate.label()
    }

    pub(in crate::app) fn cycle_model_rate(&mut self) {
        let state = &mut self.weather_layers.models;
        state.rate = state.rate.next();
    }

    pub(in crate::app) fn model_playing(&self) -> bool {
        self.weather_layers.models.playing()
    }

    pub(in crate::app) fn toggle_model_loop(&mut self) {
        self.weather_layers.models.autoplay = None;
        let key = self.displayed_model();
        if self.layer_model_on() && (self.model_playing() || self.model_visible(key)) {
            let slot = self.layer_slot();
            self.layer_prefs_mut().model_hour = key.hour;
            self.weather_layers
                .models
                .toggle_play(key, slot, Instant::now());
        }
    }

    fn model_transport(&mut self, ui: &mut Ui, key: Selection, compact: bool) {
        let state = &self.weather_layers.models;
        let playing = state.playing();
        // The user can still stop a suspended loop before returning to coverage.
        let ready = self.layer_model_on() && (playing || self.model_visible(key));
        let (icon, label, name) = if playing {
            (ph::PAUSE, "Pause", "Pause model loop")
        } else {
            (ph::PLAY, "Play loop", "Play model loop")
        };
        let icon = RichText::new(icon).size(17.).color(fs::BASE);
        let button = if compact {
            Button::new(icon).min_size(vec2(38., 38.)).corner_radius(19)
        } else {
            Button::new((
                icon,
                RichText::new(label).size(13.).strong().color(fs::BASE),
            ))
            .min_size(vec2(100., 36.))
            .corner_radius(9)
        };
        let button = button
            .fill(crate::workspace_style::playback_action_color(playing))
            .stroke(egui::Stroke::NONE);
        if ui
            .add_enabled(ready, button)
            .named_toggle(name, playing)
            .clicked()
        {
            self.toggle_model_loop();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn layers_models_detail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 5.;
        ui.spacing_mut().interact_size.y = 34.;
        ui.spacing_mut().slider_rail_height = 5.;
        ui.visuals_mut().widgets.inactive.bg_fill = fs::EDGE;
        ui.visuals_mut().selection.bg_fill = fs::ACCENT;
        let mut key = self.displayed_model();
        egui::Frame::new()
            .fill(egui::Color32::BLACK)
            .inner_margin(3)
            .corner_radius(10)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding.x = 2.;
                let width = (ui.available_width() - 4.) / 3.;
                ui.horizontal(|ui| {
                    for product in [
                        Product::Reflectivity,
                        Product::Precipitation,
                        Product::Temperature,
                    ] {
                        let on = key.product == product;
                        let label = RichText::new(product.label())
                            .strong()
                            .size(if width < 92. { 11.5 } else { 13. })
                            .color(if on { fs::BASE } else { fs::INK });
                        let button = Button::new(label)
                            .min_size(vec2(width, 36.))
                            .corner_radius(7)
                            .fill(if on {
                                crate::workspace_style::NEON_GREEN
                            } else {
                                egui::Color32::TRANSPARENT
                            });
                        let name = match product {
                            Product::Reflectivity => "Model reflectivity",
                            Product::Precipitation => "Model precipitation",
                            Product::Temperature => "Model temperature",
                        };
                        if ui
                            .add(button)
                            .named_toggle(name, on)
                            .clicked()
                        {
                            self.weather_layers.models.cancel_loop();
                            self.layer_prefs_mut().model_hour = key.hour;
                            self.layer_prefs_mut().model_product = product;
                            key = Selection::new(self.layer_prefs());
                        }
                    }
                });
            });
        for row in MODELS.chunks(3) {
            let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
            ui.horizontal(|ui| {
                for &m in row {
                    let on = m == key.model;
                    let text = RichText::new(m.label())
                        .size(if width < 90. { 12. } else { 13.5 })
                        .color(if on { fs::BASE } else { fs::INK })
                        .strong();
                    let button = Button::new(text)
                        .fill(if on { fs::ACCENT } else { fs::PANEL })
                        .corner_radius(8);
                    if ui
                        .add_sized([width, 39.], button)
                        .named_toggle(m.label(), on)
                        .clicked()
                    {
                        self.weather_layers.models.cancel_loop();
                        self.layer_prefs_mut().model_hour = key.hour;
                        self.layer_prefs_mut().forecast_model = m;
                        key = Selection::new(self.layer_prefs());
                        self.layer_prefs_mut().model_product = key.product;
                    }
                }
            });
        }
        fs::caption(ui, key.model.description(key.hour));
        if key.estimated() {
            fs::caption(ui, "Estimated dBZ from surface rain rate. May miss hail, snow and peak intensity.");
        }
        if key.model == Model::EpsMean {
            let size = if key.product == Product::Precipitation {
                "Large download · up to ~33 MB per hour"
            } else {
                "About 18 MB per forecast hour"
            };
            ui.colored_label(fs::GOLD, size);
        }
        let hours = key.model.hours(key.product);
        let last = hours.len() - 1;
        let mut index = hours.binary_search(&key.hour).unwrap_or_default();
        fs::card(ui, |ui| {
            ui.spacing_mut().interact_size.y = 29.;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                self.model_transport(ui, key, false);
                let state = &self.weather_layers.models;
                if let Some(p) = &state.playback {
                    let loading = state.playing() && state.pending.is_some();
                    if loading && ui.available_width() > 164. {
                        ui.add(egui::Spinner::new().size(13.).color(fs::ACCENT));
                    }
                    ui.label(RichText::new(p.status(loading)).size(12.5).color(fs::MUTED));
                } else {
                    ui.label(RichText::new("Forecast hour").size(13.).color(fs::MUTED));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("+{} h", key.hour))
                            .strong()
                            .color(fs::ACCENT),
                    );
                });
            });
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 84. - ui.spacing().item_spacing.x * 2.).max(50.);
                let arrow = |icon| Button::new(icon).min_size(vec2(40., 40.));
                if ui
                    .add_enabled(index > 0, arrow(ph::CARET_LEFT))
                    .named("Previous forecast hour")
                    .clicked()
                {
                    index = index.saturating_sub(1);
                }
                ui.spacing_mut().slider_width = w;
                let slider = ui
                    .add(
                        egui::Slider::new(&mut index, 0..=last)
                            .show_value(false)
                            .trailing_fill(true)
                            .smart_aim(false)
                            .handle_shape(egui::style::HandleShape::Circle)
                            .custom_formatter(|n, _| {
                                format!("+{} h", hours[(n as usize).min(last)])
                            }),
                    )
                    .named("Forecast hour");
                self.weather_layers.models.scrubbing = slider.dragged();
                if ui
                    .add_enabled(index < last, arrow(ph::CARET_RIGHT))
                    .named("Next forecast hour")
                    .clicked()
                {
                    index = (index + 1).min(last);
                }
            });
            if key.hour != hours[index] || self.weather_layers.models.scrubbing {
                self.weather_layers.models.cancel_loop();
                key.hour = hours[index];
                self.layer_prefs_mut().model_hour = key.hour;
            }
            let state = &self.weather_layers.models;
            let failed = state.selected == Some(key) && state.failed;
            let label = ui.label(
                RichText::new(self.model_time(key))
                    .strong()
                    .color(if failed { fs::GOLD } else { fs::ACCENT }),
            );
            crate::ui::a11y::record_target(
                &label,
                if failed {
                    "Model unavailable"
                } else if self.layer_model_on() && state.frame(key).is_some() {
                    "Model valid time"
                } else {
                    "Model status"
                },
            );
            if self.layer_model_on() {
                if let Some(f) = state.frame(key) {
                    crate::ui::a11y::record_target(
                        &label,
                        &format!("Displaying forecast hour {}", f.key.hour),
                    );
                    fs::caption(
                        ui,
                        format!("Run  {}", fmt_date_clock(f.run, self.active_tz())),
                    );
                }
                if failed
                    && fs::action(
                        ui,
                        ph::ARROW_CLOCKWISE,
                        "Retry now",
                        state.pending.is_none(),
                    )
                {
                    self.retry_model_frame();
                }
            }
            let frame = self
                .weather_layers
                .models
                .frame(key)
                .filter(|_| self.layer_model_on());
            ui.horizontal(|ui| {
                let title = match frame.and_then(|f| f.start) {
                    Some(start) => {
                        format!("{} h total · +{start} to +{} h", key.hour - start, key.hour)
                    }
                    None if key.estimated() => key.label().into(),
                    None => key.product.ramp().label.into(),
                };
                ui.label(RichText::new(title).size(13.).strong());
                if let Some(f) = frame {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.model_reading(f))
                                .size(13.)
                                .color(fs::ACCENT),
                        );
                    });
                }
            });
            self.model_scale(ui, key.product);
        });
        ui.horizontal(|ui| {
            ui.label("Opacity");
            ui.spacing_mut().slider_width = (ui.available_width() - 72.).max(48.);
            ui.add(
                egui::Slider::new(&mut self.layer_prefs_mut().model_opacity, 0..=100)
                    .trailing_fill(true)
                    .handle_shape(egui::style::HandleShape::Circle)
                    .suffix("%"),
            )
            .named("Model opacity");
        });
        if self.satellite_only(self.active) {
            fs::caption(ui, "Turn off Satellite only to overlay observed radar.");
        } else {
            crate::ui::style::toggle(
                ui,
                &mut self.layer_prefs_mut().model_show_radar,
                "Overlay observed radar",
            );
        }
    }

    fn model_ticks(&self, product: Product) -> &'static [f32] {
        let imperial = self.settings.temp_unit == crate::settings::TempUnit::Fahrenheit;
        match product {
            Product::Temperature => &[233.15, 253.15, 273.15, 293.15, 308.15, 323.15],
            Product::Reflectivity => &[5., 15., 25., 35., 45., 55., 75.],
            Product::Precipitation if imperial => &[0.254, 1.27, 6.35, 25.4, 76.2, 254.],
            Product::Precipitation => &[0.1, 0.5, 2., 10., 50., 500.],
        }
    }

    fn model_scale(&self, ui: &mut Ui, product: Product) {
        let ramp = product.ramp();
        let FieldScale::Ramp { stops, .. } = ramp.scale else {
            return;
        };
        super::satellite::paint_ramp(ui, stops);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.), Sense::hover());
        let imperial = self.settings.temp_unit == crate::settings::TempUnit::Fahrenheit;
        let ticks = self.model_ticks(product);
        for (i, &value) in ticks.iter().enumerate() {
            let t = (ramp.index(value) as f32 - 2.) / 253.;
            let (v, unit) = ramp.label_value(value, &self.settings);
            let label = if product == Product::Precipitation && v < 1. {
                if imperial {
                    format!("{v:.2}")
                } else {
                    format!("{v:.1}")
                }
            } else {
                format!("{v:.0}")
            };
            let (anchor, text) = if i == 0 && t < 0.04 {
                (Align2::LEFT_CENTER, label)
            } else if i + 1 == ticks.len() {
                (Align2::RIGHT_CENTER, format!("{label} {unit}"))
            } else {
                (Align2::CENTER_CENTER, label)
            };
            ui.painter().text(
                pos2(egui::lerp(r.x_range(), t), r.center().y),
                anchor,
                text,
                egui::FontId::proportional(11.),
                fs::MUTED,
            );
        }
    }

    pub(super) fn model_stamp(&mut self, ctx: &egui::Context, map: Rect, toolbar: Rect) {
        #[cfg(target_arch = "wasm32")]
        if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("national react")).unwrap_or(false)) && self.lean_national_active() {
            return;
        }
        if !self.layer_model_on() || self.radar_only_active() || self.tour.open {
            return;
        }
        let key = self.displayed_model();
        let offset = if self.layer_sat_on() { 34. } else { 7. };
        let width = (map.width() - 40.).clamp(100., 330.);
        let area = egui::Area::new("model_forecast_legend".into())
            .order(egui::Order::Middle)
            .constrain_to(map)
            .anchor(
                Align2::CENTER_BOTTOM,
                vec2(0., toolbar.top() - map.bottom() - offset),
            )
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(fs::BASE)
                    .corner_radius(11)
                    .stroke(egui::Stroke::new(1., fs::EDGE))
                    .inner_margin(9)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            self.model_transport(ui, key, true);
                            ui.vertical(|ui| {
                                let width = ui.available_width();
                                ui.spacing_mut().item_spacing.y = 3.;
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(width, 18.), Sense::hover());
                                let frame = self.weather_layers.models.frame(key);
                                let title = match frame.and_then(|f| f.start) {
                                    Some(start) => format!("{} h precip", key.hour - start),
                                    None if key.estimated() => key.label().into(),
                                    None if key.product == Product::Reflectivity => {
                                        "Simulated radar".into()
                                    }
                                    None => key.product.ramp().label.into(),
                                };
                                let name =
                                    format!("{}  +{} h  ·  {title}", key.model.label(), key.hour);
                                fit_text(
                                    ui.painter(),
                                    r.left_center(),
                                    Align2::LEFT_CENTER,
                                    &name,
                                    width - 96.,
                                    13.5,
                                    fs::INK,
                                );
                                if let Some(f) = frame {
                                    fit_text(
                                        ui.painter(),
                                        r.right_center(),
                                        Align2::RIGHT_CENTER,
                                        &self.model_reading(f),
                                        94.,
                                        13.,
                                        fs::ACCENT,
                                    );
                                }
                                let (line, _) =
                                    ui.allocate_exact_size(vec2(width, 16.), Sense::hover());
                                fit_text(
                                    ui.painter(),
                                    line.left_center(),
                                    Align2::LEFT_CENTER,
                                    &if self.radar_hidden_by_layer(self.active) && frame.is_some() {
                                        format!("{}  ·  Forecast only", self.model_time(key))
                                    } else if self.layer_prefs().model_opacity == 0
                                        && frame.is_some()
                                    {
                                        "Forecast hidden · Opacity 0%".into()
                                    } else if frame.is_some_and(|f| self.model_covers_center(f)) {
                                        format!("{}  ·  Radar overlay", self.model_time(key))
                                    } else {
                                        self.model_time(key)
                                    },
                                    width,
                                    12.5,
                                    fs::MUTED,
                                );
                                if frame.is_some() {
                                    self.model_scale(ui, key.product);
                                }
                            })
                            .response
                            .interact(Sense::click())
                            .named("Edit model forecast")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        })
                        .inner
                    })
                    .inner
            });
        self.mobile_occlusion.push(area.response.rect);
        if area.inner {
            self.inspect_weather_layer(Layer::Models);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(model: Model, hour: u16) -> Selection {
        Selection::new(&WeatherLayerPrefs {
            forecast_model: model,
            model_hour: hour,
            ..Default::default()
        })
    }

    #[test]
    fn slider_uses_real_leads_and_snaps_across_sources() {
        for (model, limit) in MODELS.into_iter().zip([48, 84, 384, 360, 384, 360]) {
            let hours = model.hours(Product::Temperature);
            assert_eq!(hours[0], 0);
            assert_eq!(hours.last(), Some(&limit));
            assert!(hours.windows(2).all(|p| p[0] < p[1]));
            assert_eq!(select(model, u16::MAX).hour, limit);
        }
        assert_eq!(select(Model::Gfs, 121).hour, 120);
        assert_eq!(select(Model::EpsMean, 148).hour, 150);
        assert_eq!(select(Model::GefsMean, 7).hour, 6);
        assert_eq!(select(Model::GefsMean, 243).hour, 240);
        assert_eq!(select(Model::Rrfs, 78).hour, 78);
    }

    #[test]
    fn forecast_choices_only_request_fields_the_provider_publishes() {
        let default = Selection::new(&WeatherLayerPrefs::default());
        assert_eq!(
            (default.model, default.product, default.hour),
            (Model::Hrrr, Product::Reflectivity, 6)
        );
        for model in MODELS {
            let key = select(model, 0);
            let first = if model == Model::GefsMean { 3 } else { 0 };
            assert_eq!((key.product, key.hour), (Product::Reflectivity, first));
            assert_eq!(key.estimated(), matches!(model, Model::GefsMean | Model::Ecmwf | Model::EpsMean));
            let hours = model.hours(Product::Precipitation);
            assert!(!hours.is_empty() && hours[0] > 0);
            let p = Selection::new(&WeatherLayerPrefs {
                model_product: Product::Precipitation,
                forecast_model: model,
                model_hour: 0,
                ..Default::default()
            });
            assert_eq!(p.hour, hours[0]);
        }
        let previous: WeatherLayerPrefs =
            serde_json::from_str(r#"{"temperature_model":"Ecmwf","model_hour":9}"#).unwrap();
        assert_eq!(Selection::new(&previous), select(Model::Ecmwf, 9));
    }

    #[test]
    fn dry_and_clear_air_are_transparent_and_units_follow_user_preferences() {
        let reflectivity = Product::Reflectivity.ramp();
        let precipitation = Product::Precipitation.ramp();
        for dbz in [-20., -10., 0., 4.99] {
            assert_eq!(reflectivity.index(dbz), 0);
        }
        assert!(reflectivity.index(5.) > 0);
        assert_eq!(precipitation.index(0.), 0);
        assert!(precipitation.index(0.1) > 0);
        assert!(precipitation.index(0.1) < precipitation.index(25.4));
        let mut settings = crate::settings::Settings::default();
        assert_eq!(precipitation.label_value(25.4, &settings), (1., "in"));
        settings.temp_unit = crate::settings::TempUnit::Celsius;
        assert_eq!(precipitation.label_value(25.4, &settings), (25.4, "mm"));
        assert_eq!(reflectivity.label_value(34., &settings), (34., "dBZ"));
    }

    fn fixture(key: Selection) -> Frame {
        let now = Utc::now();
        let field = wxdata::mrms::MrmsField {
            time: now,
            values: vec![273.15, 293.15, 273.15, 293.15],
            nx: 2,
            ny: 2,
            lon_west: -100.,
            lon_east: -98.,
            lat_north: 38.,
            lat_south: 36.,
        };
        Frame {
            upload: key.product.upload(&field),
            key,
            grid: field,
            run: now - chrono::Duration::hours(key.hour.into()),
            start: None,
            loaded: Instant::now(),
        }
    }

    fn at_run(key: Selection, run: DateTime<Utc>) -> Frame {
        let mut f = fixture(key);
        f.run = run;
        f.grid.time = run + chrono::Duration::hours(key.hour.into());
        f
    }

    #[test]
    fn national_autoplay_waits_for_its_own_frame_and_workspace() {
        let now = Instant::now();
        let run = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        for model in MODELS {
            let key = Selection {
                model,
                product: Product::Reflectivity,
                hour: if model == Model::Hrrr { 3 } else { 6 },
            };
            assert!(model.supports(key.product, key.hour));
            let mut s = State::default();
            s.select(Some(key), now);
            s.autoplay = Some((key, 1));
            s.start_when_ready(key, 1, now);
            assert!(!s.playing());
            s.accept(Ok(at_run(key, run)), now);
            s.start_when_ready(key, 0, now);
            assert!(!s.playing() && s.autoplay.is_none());
            s.autoplay = Some((key, 1));
            s.start_when_ready(key, 1, now);
            assert!(s.playing() && s.autoplay.is_none());
            let next = s.tick(key, now).unwrap_err();
            assert_eq!(next.model, model);
            assert_eq!(next.product, Product::Reflectivity);
            assert!(next.hour > key.hour);
            s.accept_step(Ok(at_run(next, run)));
            s.tick(key, now + Duration::from_secs(2)).unwrap();
            assert_eq!(s.displayed(key, 1), next);
            s.toggle_play(next, 1, now);
            s.start_when_ready(next, 1, now);
            assert!(!s.playing());
        }
    }

    #[test]
    fn loop_waits_for_matching_grids_then_wraps_from_memory_and_pauses_in_place() {
        let now = Instant::now();
        let run = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let mut s = State::default();
        let start = select(Model::Hrrr, 6);
        s.select(Some(start), now);
        s.accept(Ok(at_run(start, run)), now);
        s.cache.push(at_run(
            select(Model::Hrrr, 7),
            run - chrono::Duration::hours(1),
        ));
        s.toggle_play(start, 0, now);
        assert_eq!(s.cache.len(), 1);
        let mut clock = now;
        for hour in 7..=11 {
            let next = select(Model::Hrrr, hour);
            assert_eq!(s.tick(start, clock), Err(next));
            assert_eq!(s.displayed(start, 0).hour, hour - 1);
            s.accept_step(Ok(at_run(next, run)));
            assert!(s.tick(start, clock).unwrap() > clock);
            clock += Duration::from_secs(2);
            s.tick(start, clock).unwrap();
            assert_eq!(s.displayed(start, 0).hour, hour);
            assert_eq!(s.displayed(start, 1), start);
        }
        for expected in [6, 7, 8, 9, 10, 11, 6, 7] {
            clock += Duration::from_secs(2);
            s.tick(start, clock).unwrap();
            assert_eq!(s.displayed(start, 0).hour, expected);
        }
        let paused = s.displayed(start, 0);
        s.toggle_play(paused, 0, clock);
        assert!(!s.playing());
        assert_eq!(s.selected, Some(paused));
        s.toggle_play(paused, 0, clock);
        assert!(s.playing());
        assert_eq!(s.displayed(paused, 0), paused);
        s.select(Some(select(Model::Rrfs, 6)), clock);
        assert!(!s.playing() && s.cache.len() <= 3);
        assert!(s.frame(paused).is_some());
    }

    #[test]
    fn reel_rates_change_dwell_without_changing_forecast_hours() {
        let run = "2026-01-01T00:00:00Z".parse().unwrap();
        let key = select(Model::Hrrr, 3);
        let now = Instant::now();
        let mut state = State::default();
        for (speed, millis) in [("1×", 1000), ("2×", 500), ("0.5×", 2000)] {
            state.select(Some(key), now);
            state.accept(Ok(at_run(key, run)), now);
            state.toggle_play(key, 0, now);
            let next = state.tick(key, now).unwrap_err();
            assert_eq!(next.hour, 4);
            state.accept_step(Ok(at_run(next, run)));
            assert_eq!(state.rate.label(), speed);
            assert_eq!(
                state.tick(key, now),
                Ok(now + Duration::from_millis(millis))
            );
            state.select(None, now);
            state.cache.clear();
            state.rate = state.rate.next();
        }
        assert_eq!(state.rate.label(), "1×");
    }

    #[test]
    fn loop_uses_cycle_specific_steps_and_respects_precipitation_intervals() {
        let now = Instant::now();
        for (model, cycle, first, next, range) in [
            (Model::Rrfs, 13, 18, 13, "+13–18 h"),
            (Model::Rrfs, 12, 25, 26, "+25–30 h"),
            (Model::Gfs, 12, 120, 123, "+120–135 h"),
            (Model::GefsMean, 6, 240, 246, "+240–270 h"),
            (Model::Ecmwf, 18, 144, 129, "+129–144 h"),
            (Model::EpsMean, 0, 3, 6, "+3–9 h"),
        ] {
            let run = format!("2026-01-01T{cycle:02}:00:00Z").parse().unwrap();
            let key = Selection {
                model,
                product: Product::Precipitation,
                hour: first,
            };
            let mut s = State::default();
            s.select(Some(key), now);
            s.accept(Ok(at_run(key, run)), now);
            s.toggle_play(key, 1, now);
            assert_eq!(s.playback.as_ref().unwrap().status(false), range);
            assert_eq!(s.tick(key, now).unwrap_err().hour, next);
            s.select(None, now);
            s.accept_step(Ok(at_run(Selection { hour: next, ..key }, run)));
            assert!(!s.playing() && s.cache.len() == 1);
        }
    }

    #[test]
    fn latest_published_step_can_loop_over_earlier_hours_of_the_same_run() {
        let now = Instant::now();
        let run = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        for (model, hour, first) in [(Model::Hrrr, 6, 1), (Model::EpsMean, 15, 9)] {
            let key = select(model, hour);
            let mut s = State::default();
            s.select(Some(key), now);
            s.accept(Ok(at_run(key, run)), now);
            s.toggle_play(key, 0, now);
            s.accept_step(Err("Not published yet".into()));
            assert!(s.playing());
            assert_eq!(s.displayed(key, 0), key);
            let earlier = s.tick(key, now).unwrap_err();
            assert_eq!(earlier.hour, first);
            s.accept_step(Ok(at_run(earlier, run)));
            s.tick(key, now + Duration::from_secs(2)).unwrap();
            assert_eq!(s.displayed(key, 0), earlier);
        }
        let key = select(Model::Hrrr, 0);
        let mut s = State::default();
        s.select(Some(key), now);
        s.accept(Ok(at_run(key, run)), now);
        s.toggle_play(key, 0, now);
        s.accept_step(Err("Only the analysis is available".into()));
        assert!(!s.playing());
        assert_eq!(s.displayed(key, 0), key);
    }

    #[test]
    fn partial_loop_never_mixes_runs_or_plays_through_a_missing_hour() {
        let now = Instant::now();
        let run = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let key = select(Model::Hrrr, 6);
        let mut s = State::default();
        s.select(Some(key), now);
        s.accept(Ok(at_run(key, run)), now);
        s.toggle_play(key, 0, now);
        s.accept_step(Ok(at_run(select(Model::Hrrr, 7), run)));
        s.tick(key, now + Duration::from_secs(2)).unwrap();
        s.accept_step(Ok(at_run(
            select(Model::Hrrr, 8),
            run + chrono::Duration::hours(1),
        )));
        assert_eq!(s.cache.len(), 2);
        assert_eq!(
            s.playback.as_ref().unwrap().status(false),
            "Partial · +6–7 h"
        );
        s.tick(key, now + Duration::from_secs(4)).unwrap();
        assert_eq!(s.displayed(key, 0), key);
    }

    #[test]
    fn underlay_has_independent_opacity_and_native_point_samples() {
        assert!(LAYER.below_radar());
        assert!(!FL::draw_order().any(|l| l == LAYER));
        let f = fixture(Selection {
            product: Product::Temperature,
            ..select(Model::Hrrr, 6)
        });
        let ramp = Product::Temperature.ramp();
        assert_eq!(ramp.alpha, 255);
        assert_eq!(f.upload.data[0], ramp.index(273.15));
        assert!(f.upload.data[0] < f.upload.data[1]);
        assert_eq!(f.grid.sample_bilinear(-99., 37.), Some(283.15));
        assert_eq!(f.grid.sample_bilinear(-105., 37.), None);
    }

    #[test]
    fn unrelated_or_late_results_cannot_relabel_the_map() {
        let mut state = State::default();
        let now = Instant::now();
        let current = select(Model::Hrrr, 6);
        state.select(Some(current), now);
        state.accept(Ok(fixture(current)), now);
        state.accept(Err("network failure".into()), now);
        assert!(state.frame(current).is_some() && state.failed);
        assert_eq!(state.next, Some(now + RETRY));
        let rain = Selection {
            product: Product::Precipitation,
            ..current
        };
        state.select(Some(rain), now);
        assert!(state.frame(rain).is_none());
        state.accept(Ok(fixture(current)), now);
        assert!(state.frame(rain).is_none());
        let other = select(Model::Rrfs, 6);
        state.select(Some(other), now);
        assert!(!state.failed && state.frame(other).is_none());
        state.accept(Ok(fixture(select(Model::Hrrr, 7))), now);
        assert_eq!(state.cache.len(), 1);
        for h in 7..=10 {
            let key = select(Model::Hrrr, h);
            state.select(Some(key), now);
            state.accept(Ok(fixture(key)), now);
        }
        assert_eq!(state.cache.len(), 3);
        assert!(state.frame(current).is_none());
        state.select(None, now);
        assert!(state.selected.is_none());
    }
}
