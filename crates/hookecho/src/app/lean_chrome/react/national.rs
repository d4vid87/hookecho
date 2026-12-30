//! The map remains the authority for source, playback, timestamps and legend.
use super::{Context, Id, Rect, CTX};
use crate::app::{
    jet_stream,
    national_timeline::{Step, FIRST_LEAD, LAST_LEAD, NEAR},
    weather_layers::Layer,
    HealthState, HookEchoApp, Moment, RequestLane,
};
use crate::render::FieldLayer;
use crate::timefmt::{fmt_clock, fmt_date_clock};
use chrono::Utc;
use serde_json::json;

impl HookEchoApp {
    fn national_command(&mut self, ctx: &Context, map: Rect, key: &str, value: usize) {
        match key {
            "live" | "quick" => {
                self.layer_prefs_mut().models = false;
                self.set_national_source(key == "quick");
                if key == "quick" {
                    self.play_national_loop();
                }
            }
            "seek" if self.layer_model_on() => {
                if let Some(&hour) = self.phone_model_hours().0.get(value) {
                    self.phone_seek_model(hour, false);
                }
            }
            "seek" if self.national_forecast() => {
                if let Some(hour) = (FIRST_LEAD..=LAST_LEAD).nth(value) {
                    self.pause_national_loop();
                    self.select_national_step(Step::Lead(hour), ctx);
                }
            }
            "seek" => {
                if let Some(&step) = NEAR.get(value) {
                    self.select_national_step(step, ctx);
                }
            }
            "play" if self.layer_model_on() => self.national_model_play(),
            "play" if self.national_forecast() => {
                if self.national_loop.active() {
                    self.pause_national_loop();
                } else {
                    self.play_national_loop();
                }
            }
            "speed" => self.cycle_model_rate(),
            "options" => self.inspect_weather_layer(Layer::Models),
            "fit" => self.fit_lean_national(map),
            "focus" => {
                let focused = super::super::layout::panels::national_focus(ctx);
                ctx.data_mut(|d| d.insert_temp(Id::new("Focus National"), !focused));
            }
            "compare" => {
                if self.model_playing() {
                    self.toggle_model_loop();
                }
                self.compare_national_forecast(ctx);
            }
            "briefing" => self.open_forecast_briefing(),
            "fronts" => {
                self.show_fronts = !self.show_fronts;
                if !self.show_fronts {
                    self.clear_environment_point();
                } else if self
                    .request_health(RequestLane::Feed("Surface analysis"))
                    .state()
                    == HealthState::Failed
                {
                    self.fronts_last_fetch = None;
                }
            }
            "jet" => {
                self.show_jet_stream = !self.show_jet_stream;
                if self.show_jet_stream
                    && (self.request_health(jet_stream::LANE).state() == HealthState::Failed
                        || self.jet_stream.as_ref().is_some_and(|j| !j.current()))
                {
                    self.jet_last_fetch = None;
                }
            }
            "retry" if self.layer_model_on() => self.retry_model_frame(),
            "retry" if self.national_timeline.previewing() => {
                self.select_national_step(self.national_step(), ctx)
            }
            "retry" if self.national_forecast() => {
                self.clear_national_loop();
                self.national_timeline.pinned_run = None;
                self.hrrr_fetched_hour = None;
            }
            "retry" => self.fields.entry(FieldLayer::Mrms).or_default().last_fetch = None,
            name => self.national_model(name),
        }
        ctx.request_repaint();
    }

    pub(in crate::app::lean_chrome) fn react_national(&mut self, ctx: &Context, map: Rect) -> bool {
        if !super::national_ready() {
            return false;
        }
        CTX.with(|c| {
            c.get_or_init(|| ctx.clone());
        });
        let events =
            ctx.data_mut(|d| d.remove_temp::<Vec<(String, usize)>>(Id::new("national commands")));
        for (key, value) in events.unwrap_or_default() {
            self.national_command(ctx, map, &key, value);
        }
        let tz = self.settings.tz_for(
            self.workspace_return_session
                .as_ref()
                .and_then(|s| s.workspace.panes.get(s.workspace.active))
                .and_then(|p| p.site.as_deref()),
        );
        let forecast = self.national_forecast();
        let layer = if forecast {
            FieldLayer::Hrrr
        } else {
            FieldLayer::Mrms
        };
        let stamp = if forecast {
            self.national_forecast_stamp()
        } else {
            self.field_state(self.active, layer)
                .and_then(|s| s.metadata.as_ref())
                .map(|(_, stamp)| stamp)
        };
        let preview = self.national_timeline.preview_status();
        let failed = self.request_health(RequestLane::Field(layer)).state() == HealthState::Failed;
        let hidden = stamp.is_some() && !self.field_aligned(self.active, layer);
        let status = if let Some((target, _, error)) = preview {
            if let Some(e) = error {
                e.to_owned()
            } else if self.national_timeline.loading() {
                "Loading frame…".to_owned()
            } else {
                fmt_date_clock(target, tz)
            }
        } else if hidden {
            if forecast {
                "Forecast expired"
            } else {
                "Radar out of date"
            }
            .to_owned()
        } else if let Some(stamp) = stamp {
            let t = stamp.valid_time;
            if forecast {
                format!("Valid {}", fmt_date_clock(t, tz))
            } else {
                format!(
                    "{} · {} min ago",
                    fmt_clock(t, tz, false),
                    (Utc::now() - t).num_minutes().max(0)
                )
            }
        } else if failed {
            "Data unavailable".to_owned()
        } else {
            "Loading…".to_owned()
        };
        let step = self.national_step();
        let index = match step {
            Step::Lead(h) => h.clamp(FIRST_LEAD, LAST_LEAD) - FIRST_LEAD,
            _ => NEAR.iter().position(|s| *s == step).unwrap_or(4) as u8,
        };
        let model = self.layer_model_on();
        let cutoff = self.settings.gate_filter(true);
        let palette = self.palettes.table(Moment::Reflectivity);
        let colors = (!model && self.views[self.active].show_legend).then(|| {
            (0..=40)
                .map(|i| {
                    let v = 10. + 1.5 * i as f32;
                    let mut c = palette.sample(v).unwrap_or_default();
                    if cutoff.is_some_and(|min| v < min) {
                        c[3] = c[3].min(45);
                    }
                    c
                })
                .collect::<Vec<_>>()
        });
        let host = self.national_host(ctx, map);
        let state = json!({
            "model": model.then(||self.national_model_info()),
            "rate": self.phone_model_rate(),
            "quick": forecast, "playing": self.national_loop.active(),
            "progress": self.national_loop.progress(), "unavailable": self.national_loop.unavailable(),
            "status": status, "label": step.label(), "index": index,
            "run": stamp.and_then(|s|s.run_time).map(|t|fmt_date_clock(t,tz)),
            "failed": preview.map_or(failed || hidden, |(_,_,e)|e.is_some()),
            "loading": self.national_timeline.loading() || (preview.is_none() && stamp.is_none() && !failed),
            "base": preview.and_then(|(_,base,_)|base).map(|t|fmt_clock(t,tz,false)),
            "compare": self.national_timeline.comparing(), "error": self.national_timeline.comparison_error,
            "fronts": self.show_fronts, "jet": self.show_jet_stream,
            "wpc": self.fronts.as_ref().and_then(|a|a.valid).map(|t|fmt_clock(t,tz,false)),
            "wind": self.jet_stream.as_ref().filter(|j|j.current()).map(|j|fmt_clock(j.run,tz,false)),
            "windFailed": self.request_health(jet_stream::LANE).state()==HealthState::Failed || self.jet_stream.as_ref().is_some_and(|j|!j.current()),
            "wpcFailed": self.request_health(RequestLane::Feed("Surface analysis")).state()==HealthState::Failed,
            "alerts": self.filters.show_alerts, "colors": colors,
            "focused": super::super::layout::panels::national_focus(ctx),
            "host": host.map(|h|[h.left()-map.left(),h.top()-map.top(),h.width(),h.height()])
        });
        let rail_h = if map.width() < 860. { 152. } else { 128. };
        self.mobile_occlusion.push(Rect::from_center_size(
            map.center_bottom() - egui::vec2(0., rail_h * 0.5),
            egui::vec2(map.width().min(960.), rail_h),
        ));
        if let Some(rect) = host {
            self.mobile_occlusion.push(rect);
        }
        super::offer_national(
            &state.to_string(),
            map.left(),
            map.top(),
            map.width(),
            map.height(),
            ctx.pixels_per_point(),
        );
        true
    }
}
