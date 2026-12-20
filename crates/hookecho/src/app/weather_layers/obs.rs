//! Surface observations follow the displayed radar time, independently of the computer clock.
use crate::{
    app::{environment_tools::Job, HookEchoApp},
    geo,
    render::mercator::{lonlat_to_world, world_to_lonlat, Camera},
    settings::TempUnit,
    ui::{a11y::Named as _, forecast_style as fs},
};
use chrono::{DateTime, Utc};
use egui::{vec2, Align2, Color32, FontId, Painter, Pos2, Rect, RichText, Stroke, Ui};
use wxdata::{
    clock::Instant,
    metar::{self, SurfaceOb},
};

type Bounds = (f64, f64, f64, f64);
type Time = DateTime<Utc>;
const OLD: i64 = 45 * 60;
const MAX_AGE: i64 = 90 * 60;

#[derive(Clone, Copy)]
enum Query {
    World,
    Archive { end: Time },
    Local { bounds: Bounds, end: Time },
}

impl Query {
    fn covers(self, view: Bounds, time: Time, world: bool) -> bool {
        match self {
            Self::Archive { end } => {
                // Three hours returned. Reserve 90 minutes for pre-frame reports.
                (1..=5400).contains(&(end - time).num_seconds())
            }
            Self::World => world,
            Self::Local {
                bounds: (w, s, e, n),
                end,
            } => {
                !world
                    && view.0 >= w
                    && view.1 >= s
                    && view.2 <= e
                    && view.3 <= n
                    && (0..=MAX_AGE).contains(&(end - time).num_seconds())
            }
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct State {
    pending: Option<(Query, Job<Vec<SurfaceOb>>)>,
    loaded: Option<(Query, Instant)>,
    last_attempt: Option<Instant>,
    failed: bool,
    reports: Vec<SurfaceOb>,
    frame: Option<i64>,
    current: Vec<usize>,
    selected: Option<String>,
    // Only actual, visible plots are targets. Never intercept a click on another pane.
    pane: usize,
    marks: Vec<(Rect, usize)>,
    // Read-only snapshot for the paint pass. Preferences belong to each workspace.
    paint_field: usize,
}

impl State {
    pub(in crate::app) fn match_frame(&mut self, at: i64) {
        if self.frame == Some(at) {
            return;
        }
        self.frame = Some(at);
        self.current.clear();
        self.marks.clear();
        // Reports sorted by station, newest first. Never take a future report.
        let mut last = "";
        for (i, r) in self.reports.iter().enumerate() {
            if r.icao.is_empty() || r.icao == last {
                continue;
            }
            if r.obs_time
                .is_some_and(|t| (0..=MAX_AGE).contains(&(at - t)))
            {
                self.current.push(i);
                last = &r.icao;
            }
        }
        self.current.sort_by_cached_key(|&i| {
            let r = &self.reports[i];
            (
                at - r.obs_time.unwrap() >= OLD,
                r.temp_c.is_none() || r.dewp_c.is_none(),
                r.wspd_kt.is_none(),
                r.slp_mb.is_none(),
            )
        });
    }

    // Inspection is independent of label placement. Opening the sheet can
    // hide a station, and a playback step invalidates last frame's hit boxes.
    pub(in crate::app) fn in_view(&self, (w, s, e, n): Bounds) -> impl Iterator<Item = &SurfaceOb> {
        self.current
            .iter()
            .map(|&i| &self.reports[i])
            .filter(move |ob| {
                let x = wxdata::overlay::longitude_near(ob.lon, (w + e) / 2.);
                (s..=n).contains(&ob.lat) && (w..=e).contains(&x)
            })
    }

    fn hit_index(&self, idx: usize, pos: Pos2) -> Option<usize> {
        if self.pane != idx {
            return None;
        }
        self.marks
            .iter()
            .find(|(r, _)| r.expand(4.).contains(pos))
            .map(|(_, i)| *i)
    }

    pub(in crate::app) fn station_at(&self, idx: usize, pos: Pos2) -> Option<String> {
        self.hit_index(idx, pos).map(|i| self.reports[i].icao.clone())
    }

    pub(in crate::app) fn select_station(&mut self, icao: String) {
        self.selected = Some(icao);
    }

    pub(in crate::app) fn station_selection(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::app) fn paint(
        &mut self,
        idx: usize,
        p: &Painter,
        cam: Camera,
        rect: Rect,
        plots: bool,
        units: TempUnit,
        blocked: &mut Vec<Rect>,
        occlusion: &[Rect],
    ) {
        self.marks.clear();
        self.pane = idx;
        let Some(frame) = self.frame else {
            return;
        };
        let vp = (rect.width(), rect.height());
        let center = world_to_lonlat(cam.center.0, cam.center.1).0;
        let spacing = if cam.zoom < 6.0 {
            55.
        } else if cam.zoom < 9.0 {
            26.
        } else {
            12.
        };
        let size = if plots {
            vec2(90., 54.)
        } else {
            vec2(64., 26.)
        };
        let limit = ((rect.area() / 8000.) as usize).clamp(8, 160);
        let selected = self.selected.as_deref().and_then(|key| {
            self.current
                .iter()
                .copied()
                .find(|&i| self.reports[i].icao == key)
        });
        for i in selected.into_iter().chain(
            self.current
                .iter()
                .copied()
                .filter(|i| Some(*i) != selected),
        ) {
            let ob = &self.reports[i];
            let world = lonlat_to_world(wxdata::overlay::longitude_near(ob.lon, center), ob.lat);
            let (x, y) = cam.world_to_screen(world, vp);
            let pos = rect.min + vec2(x, y);
            let area = Rect::from_center_size(pos, size);
            if !rect.contains_rect(area)
                || (selected != Some(i) && occlusion.iter().any(|r| r.intersects(area)))
                || blocked.iter().any(|r| r.intersects(area.expand(spacing)))
            {
                continue;
            }
            let old = frame - ob.obs_time.unwrap() >= OLD;
            let border = if selected == Some(i) {
                fs::ACCENT
            } else if old {
                fs::GOLD
            } else {
                fs::EDGE
            };
            let labels = (!plots).then(|| simple(ob, self.paint_field, units));
            if labels.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            p.rect(
                area,
                8.,
                Color32::from_rgba_unmultiplied(9, 20, 34, 234),
                Stroke::new(if selected == Some(i) { 2. } else { 1. }, border),
                egui::StrokeKind::Inside,
            );
            if plots {
                paint_station(
                    p,
                    pos,
                    ob,
                    units,
                    cam.heading_on_screen(world, ob.wdir_deg.unwrap_or_default().into(), vp),
                );
            } else {
                let labels = labels.unwrap();
                for (k, (text, color)) in labels.iter().enumerate() {
                    let offset = if labels.len() == 1 {
                        0.
                    } else if k == 0 {
                        -15.
                    } else {
                        15.
                    };
                    p.text(
                        pos + vec2(offset, 0.),
                        Align2::CENTER_CENTER,
                        text,
                        FontId::proportional(13.),
                        *color,
                    );
                }
            }
            blocked.push(area);
            self.marks.push((area, i));
            if self.marks.len() >= limit {
                break;
            }
        }
    }
}

fn code(hpa: f32) -> String {
    format!("{:03}", (hpa * 10.).round() as u32 % 1000)
}

fn wind(ob: &SurfaceOb) -> String {
    match (ob.wspd_kt, ob.wdir_deg) {
        (None, _) => "—".into(),
        (Some(0.), _) => "Calm".into(),
        (Some(s), _) if ob.variable_wind => format!("VRB {s:.0} kt"),
        (Some(s), Some(d)) => format!("{} {s:.0} kt", geo::compass(d)),
        (Some(s), None) => format!("{s:.0} kt"),
    }
}

fn simple(ob: &SurfaceOb, field: usize, unit: TempUnit) -> Vec<(String, Color32)> {
    let mut labels = vec![];
    if field == 0 || field == 1 {
        if let Some(t) = ob.temp_c {
            labels.push((format!("{:.0}°", unit.from_c(t)), fs::GOLD));
        }
    }
    if field == 0 || field == 2 {
        if let Some(t) = ob.dewp_c {
            labels.push((format!("{:.0}°", unit.from_c(t)), fs::MINT));
        }
    }
    if field == 3 && ob.wspd_kt.is_some() {
        labels.push((wind(ob).replace(" kt", ""), fs::INK));
    }
    if field == 4 {
        if let Some(s) = ob.slp_mb {
            labels.push((format!("{s:.1}"), fs::ACCENT));
        }
    }
    labels
}

fn paint_station(p: &Painter, pos: Pos2, ob: &SurfaceOb, unit: TempUnit, heading: (f32, f32)) {
    let f = FontId::proportional(12.);
    for (t, y, c) in [(ob.temp_c, -13., fs::GOLD), (ob.dewp_c, 13., fs::MINT)] {
        if let Some(t) = t {
            p.text(
                pos + vec2(-31., y),
                Align2::CENTER_CENTER,
                format!("{:.0}", unit.from_c(t)),
                f.clone(),
                c,
            );
        }
    }
    if let Some(s) = ob.slp_mb {
        p.text(
            pos + vec2(31., -13.),
            Align2::CENTER_CENTER,
            code(s),
            f.clone(),
            fs::ACCENT,
        );
    }
    let stroke = Stroke::new(1.5, fs::INK);
    p.circle_stroke(pos, 3., stroke);
    match (ob.wspd_kt, ob.wdir_deg) {
        (None, _) => {
            p.text(
                pos + vec2(29., 13.),
                Align2::CENTER_CENTER,
                "—",
                f,
                fs::MUTED,
            );
        }
        (Some(0.), _) => {
            p.circle_stroke(pos, 6., stroke);
        }
        (Some(speed), Some(_)) => {
            let up = vec2(heading.0, heading.1);
            let right = vec2(-up.y, up.x);
            let project = |v: [f32; 2]| pos + up * (3. + v[1] * 14.) + right * v[0] * 14.;
            if speed < 2.5 {
                p.line_segment([project([0., 0.]), project([0., 1.])], stroke);
            }
            for (a, b) in metar::barb_segments(speed) {
                p.line_segment([project(a), project(b)], stroke);
            }
        }
        _ => {
            p.text(
                pos + vec2(29., 13.),
                Align2::CENTER_CENTER,
                if ob.variable_wind { "VRB" } else { "?" },
                f,
                fs::MUTED,
            );
        }
    }
}

impl HookEchoApp {
    pub(super) fn sync_layers_obs(&mut self, ctx: &egui::Context) {
        self.weather_layers.obs.paint_field = if self.monitor.is_some() { 1 } else {
            usize::from(self.layer_prefs().obs_field.min(4))
        };
        let at = self
            .layer_obs_on()
            .then(|| self.weather_reference_time())
            .flatten();
        let Some(at) = at else {
            let state = &mut self.weather_layers.obs;
            state.pending = None;
            state.frame = None;
            state.marks.clear();
            state.current.clear();
            return;
        };
        let bounds @ (w, s, e, n) = self.view_bounds();
        let world = e - w > 10. || n - s > 10. || w < -180. || e > 180.;
        let now = Utc::now();
        let archive = (now - at).num_hours() >= 24 || (world && (now - at).num_minutes() > 90);
        let st = &mut self.weather_layers.obs;
        if st
            .pending
            .as_ref()
            .is_some_and(|(q, _)| matches!(q, Query::Archive { .. }) != archive)
        {
            st.pending = None;
            st.last_attempt = None;
        }
        if let Some(result) = st.pending.as_ref().and_then(|(_, job)| job.result()) {
            let (query, _) = st.pending.take().unwrap();
            st.failed = result.is_err();
            if let Ok(mut reports) = result {
                if matches!(query, Query::World) {
                    // Keep older cache entries, so a newly posted observation cannot erase
                    // the last available pre-scan measurement for this airport.
                    reports.extend(
                        st.reports
                            .drain(..)
                            .filter(|o| o.obs_time.is_some_and(|t| t > now.timestamp() - 7200)),
                    );
                }
                reports.sort_by(|a, b| a.icao.cmp(&b.icao).then(b.obs_time.cmp(&a.obs_time)));
                reports.dedup_by(|a, b| a.icao == b.icao && a.obs_time == b.obs_time);
                st.reports = reports;
                st.frame = None;
                st.loaded = Some((query, Instant::now()));
            }
        }
        st.match_frame(at.timestamp());
        if st.pending.is_some() || self.gesture_live {
            return;
        }
        if st.loaded.is_some_and(|(query, start)| {
            matches!(query, Query::Archive { .. }) == archive
                && query.covers(bounds, at, world)
                && (archive
                    || start.elapsed().as_secs() < 90
                    || (!world && (now - at).num_minutes() > 15))
        }) {
            return;
        }
        if st
            .last_attempt
            .is_some_and(|t| t.elapsed().as_secs() < if st.failed { 60 } else { 6 })
        {
            return;
        }
        let query = if archive {
            // Clamp the query end to a whole minute. The IEM endpoint treats it
            // as exclusive. Filtering above always uses the exact scan second.
            let end =
                DateTime::from_timestamp(at.timestamp().div_euclid(60) * 60 + 30 * 60, 0).unwrap();
            Query::Archive { end }
        } else if world {
            Query::World
        } else {
            let dx = ((e - w) * 0.22).max(0.1);
            let dy = ((n - s) * 0.22).max(0.1);
            Query::Local {
                bounds: (
                    (w - dx).max(-180.),
                    (s - dy).max(-90.),
                    (e + dx).min(180.),
                    (n + dy).min(90.),
                ),
                end: now.min(at + chrono::Duration::minutes(65)),
            }
        };
        let http = self.http.clone();
        let job = self.environment_job(ctx, async move {
            match query {
                Query::Archive { end } => metar::fetch_archive(&http, end).await,
                Query::World => metar::fetch_latest(&http).await,
                Query::Local {
                    bounds: (w, s, e, n),
                    end,
                } => metar::fetch_history(&http, (s, w, n, e), end).await,
            }
        });
        let st = &mut self.weather_layers.obs;
        st.pending = Some((query, job));
        st.last_attempt = Some(Instant::now());
    }
}

impl HookEchoApp {
    pub(in crate::app) fn layers_obs_subtitle(&self) -> String {
        let st = &self.weather_layers.obs;
        if !self.layer_obs_on() {
            return "Temperature, dew point & wind".into();
        }
        if st.frame.is_none() {
            return "Waiting for a radar frame".into();
        }
        let n = st.in_view(self.view_bounds()).count();
        if st.failed && n == 0 {
            return "METARs unavailable · Retry".into();
        }
        if n == 0 {
            return if st.pending.is_some() {
                "Loading station reports…"
            } else {
                "No matching reports in view"
            }
            .into();
        }
        let mode = if self.layer_prefs().plots {
            "Station plots"
        } else {
            [
                "Temp + dew point",
                "Temperature",
                "Dew point",
                "Wind",
                "Pressure",
            ][usize::from(self.layer_prefs().obs_field.min(4))]
        };
        format!("{mode} · {n} in view")
    }

    pub(super) fn layers_obs_detail(&mut self, ui: &mut Ui) {
        let mut plots = self.layer_prefs().plots;
        // Keep the display controls stable while reports load or change.
        if let Some(tab) = fs::tabs(ui, &["Simple", "Station plots"], usize::from(plots)) {
            plots = tab == 1;
            self.layer_prefs_mut().plots = plots;
        }
        if !plots {
            choose_field(ui, &mut self.layer_prefs_mut().obs_field);
        }
        let unit = self.settings.temp_unit;
        let tz = self.active_tz();
        let metric = self.metric();
        let camera = self.views[self.active].camera;
        let (lon, lat) = world_to_lonlat(camera.center.0, camera.center.1);
        let bounds = self.view_bounds();
        let st = &mut self.weather_layers.obs;
        if st.failed {
            ui.colored_label(fs::GOLD, "Couldn’t load station reports.");
            if ui.button("Retry METARs").clicked() {
                st.last_attempt = None;
                st.failed = false;
                st.loaded = None;
                ui.ctx().request_repaint();
            }
        }
        let Some(frame) = st.frame else {
            fs::caption(
                ui,
                "Surface reports appear with a radar scan or an observed national mosaic.",
            );
            return;
        };
        let km = |r: &SurfaceOb| geo::great_circle([lon, lat], [r.lon, r.lat]).0;
        let mut nearby: Vec<_> = st.in_view(bounds).collect();
        let Some(ob) = nearby
            .iter()
            .copied()
            .find(|ob| Some(&ob.icao) == st.selected.as_ref())
            .or_else(|| {
                nearby
                    .iter()
                    .copied()
                    .min_by(|a, b| km(a).total_cmp(&km(b)))
            })
        else {
            if st.pending.is_some() {
                ui.spinner();
                fs::caption(ui, "Loading METARs…");
            } else if !st.failed {
                fs::caption(
                    ui,
                    "No matching reports in view within 90 minutes before this frame. Pan the map or choose a different reading.",
                );
            }
            return;
        };
        let has_old = nearby.iter().any(|r| frame - r.obs_time.unwrap() >= OLD);
        let mut picked = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("METAR").strong().size(14.).color(fs::ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("surface-station")
                    .width(96.)
                    .selected_text(&ob.icao)
                    .show_ui(ui, |ui| {
                        // Avoid laying out thousands of rows at national scale.
                        if nearby.len() > 100 {
                            nearby.select_nth_unstable_by(100, |a, b| km(a).total_cmp(&km(b)));
                            nearby.truncate(100);
                            if !nearby.iter().any(|r| r.icao == ob.icao) {
                                nearby.push(ob);
                            }
                            ui.weak("Nearest 100 stations");
                        }
                        nearby.sort_unstable_by_key(|r| &r.icao);
                        for r in nearby {
                            if ui
                                .selectable_label(
                                    ob.icao == r.icao,
                                    format!(
                                        "{}   ·   {}",
                                        r.icao,
                                        geo::fmt_distance(km(r), metric, 1)
                                    ),
                                )
                                .named(&format!("Select station {}", r.icao))
                                .clicked()
                            {
                                picked = Some(r.icao.clone());
                            }
                        }
                    })
                    .response
                    .named("Choose METAR station");
            });
        });
        let observed = ob.obs_time.unwrap();
        let age = frame - observed;
        if let Some(t) = DateTime::from_timestamp(observed, 0) {
            let age_label = if age == 0 {
                "At frame time".to_string()
            } else if age < 60 {
                "<1 min before frame".into()
            } else {
                format!("{} min before frame", age / 60)
            };
            ui.colored_label(
                if age >= OLD { fs::GOLD } else { fs::MUTED },
                format!("{} · {age_label}", crate::timefmt::fmt_date_clock(t, tz)),
            );
        }
        let temp = |c: Option<f32>| {
            c.map_or_else(
                || "—".into(),
                |c| format!("{:.0}{}", unit.from_c(c), unit.label()),
            )
        };
        let speed = |v: f32| {
            if plots {
                format!("{v:.0} kt")
            } else if metric {
                format!("{:.0} km/h", v * 1.852)
            } else {
                format!("{:.0} mph", v * 1.15078)
            }
        };
        let wind_label = match ob.wdir_deg.filter(|_| ob.wspd_kt.is_some_and(|s| s > 0.)) {
            Some(d) => format!("Wind from {}", geo::compass(d)),
            None if ob.variable_wind => "Variable wind".into(),
            None => "Wind".into(),
        };
        let wind_value = match ob.wspd_kt {
            None => "—".into(),
            Some(0.) => "Calm".into(),
            Some(v) => speed(v),
        };
        super::readings(
            ui,
            [
                ("Temperature", temp(ob.temp_c), fs::GOLD),
                ("Dew point", temp(ob.dewp_c), fs::MINT),
                (&wind_label, wind_value, fs::INK),
                (
                    "Sea-level pressure",
                    ob.slp_mb
                        .map_or_else(|| "—".into(), |v| format!("{v:.1} hPa")),
                    fs::ACCENT,
                ),
            ],
        );
        let mut extra = Vec::new();
        if ob.variable_wind {
            extra.push("Variable wind".into());
        } else if let Some(d) = ob.wdir_deg.filter(|_| ob.wspd_kt != Some(0.)) {
            extra.push(format!("Wind from {d:03.0}°"));
        } else if ob.wspd_kt.is_some_and(|v| v > 0.) {
            extra.push("Direction unavailable".into());
        }
        if let Some(g) = ob.wgst_kt {
            extra.push(format!("Gusts {}", speed(g)));
        }
        if let Some(a) = ob.altim_mb {
            extra.push(format!("Altimeter {:.2} inHg", a / 33.86389));
        }
        if !extra.is_empty() {
            fs::caption(ui, extra.join(" · "));
        }
        if has_old {
            fs::caption(
                ui,
                "Amber border · report at least 45 minutes before frame.",
            );
        }
        if plots {
            fs::caption(ui, "Upper right · Sea-level pressure code");
        }
        ui.push_id(&ob.icao, |ui| {
            if !ob.raw.is_empty() {
                ui.collapsing("Raw METAR", |ui| {
                    ui.monospace(&ob.raw);
                    if ui.button("Copy METAR").clicked() {
                        ui.ctx().copy_text(ob.raw.clone());
                    }
                });
            }
            let name = if ob.name.is_empty() {
                String::new()
            } else {
                format!("{} · ", ob.name)
            };
            fs::caption(
                ui,
                format!(
                    "{name}{} from map center",
                    geo::fmt_distance(km(ob), metric, 1)
                ),
            );
            ui.collapsing("Station history", |ui| {
                for r in st
                    .reports
                    .iter()
                    .filter(|r| r.icao == ob.icao && r.obs_time.is_some_and(|t| t <= frame))
                    .take(12)
                {
                    if let Some(t) = r
                        .obs_time
                        .and_then(|time| DateTime::from_timestamp(time, 0))
                    {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::timefmt::fmt_clock(t, tz, false));
                            ui.colored_label(fs::GOLD, temp(r.temp_c));
                            ui.colored_label(fs::MINT, temp(r.dewp_c));
                            ui.label(wind(r));
                        });
                    }
                }
            });
        });
        if plots {
            fs::caption(
                ui,
                format!(
                    "Temperature above dew point ({}) at left. Pressure uses the final three digits in tenths of hPa.",
                    unit.label()
                ),
            );
            fs::caption(
                ui,
                "Wind comes from the shaft end. Short barb 5 kt · Long 10 kt · Flag 50 kt · Double circle calm.",
            );
        }
        let source = if matches!(st.loaded, Some((Query::Archive { .. }, _))) {
            "Iowa Environmental Mesonet archive"
        } else {
            "NOAA Aviation Weather Center"
        };
        fs::caption(ui, format!("{source} · Tap a station to inspect."));
        if picked.is_some() {
            st.selected = picked;
        }
    }
}

fn choose_field(ui: &mut Ui, field: &mut u8) {
    *field = (*field).min(4);
    let choices = [
        "Temperature + dew point",
        "Temperature",
        "Dew point",
        "Wind from · kt",
        "Sea-level pressure · hPa",
    ];
    egui::ComboBox::from_id_salt("surface-field")
        .width(ui.available_width())
        .selected_text(choices[usize::from(*field)])
        .show_ui(ui, |ui| {
            for (i, label) in choices.iter().enumerate() {
                ui.selectable_value(field, i as u8, *label);
            }
        })
        .response
        .named("Surface reading shown on the map");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_covers_only_frames_with_a_complete_history_window() {
        let end = DateTime::from_timestamp(1_716_682_200, 0).unwrap();
        let q = Query::Archive { end };
        let bounds = (-99., 34., -96., 37.);
        assert!(q.covers(bounds, end - chrono::Duration::minutes(90), false));
        assert!(q.covers(bounds, end - chrono::Duration::seconds(1), true));
        assert!(!q.covers(bounds, end, false));
        assert!(!q.covers(bounds, end - chrono::Duration::minutes(91), false));
    }

    #[test]
    fn selecting_only_matches_drawn_station_in_active_pane() {
        let mut st = State {
            reports: metar::parse(r#"[{"icaoId":"KOKC","lat":35.4,"lon":-97.6}]"#),
            pane: 1,
            marks: vec![(
                Rect::from_center_size(Pos2::new(30., 30.), vec2(64., 26.)),
                0,
            )],
            ..Default::default()
        };
        assert!(st.station_at(0, Pos2::new(30., 30.)).is_none());
        assert!(st.station_at(1, Pos2::new(200., 30.)).is_none());
        let station = st.station_at(1, Pos2::new(30., 30.)).unwrap();
        st.marks.clear();
        st.select_station(station);
        assert_eq!(st.selected.as_deref(), Some("KOKC"));
    }

    #[test]
    fn frame_never_uses_future_or_stale_reports() {
        let mut state = State {
            reports: metar::parse(
                r#"[
                {"icaoId":"KA","lat":32,"lon":-96,"obsTime":8001,"wdir":0,"wspd":0},
                {"icaoId":"KA","lat":32,"lon":-96,"obsTime":7800,"wdir":"VRB","wspd":4},
                {"icaoId":"KB","lat":32,"lon":-96,"obsTime":2599},
                {"icaoId":"KC","lat":32,"lon":-96}
            ]"#,
            ),
            ..Default::default()
        };
        state.match_frame(8000);
        assert_eq!(state.current, [1]);
        assert!(state.marks.is_empty());
        assert_eq!(state.in_view((-180., -90., 180., 90.)).count(), 1);
        assert_eq!(state.in_view((30., 40., 32., 42.)).count(), 0);
        state.match_frame(8001);
        assert_eq!(state.current, [0]);
        state.match_frame(7700);
        assert_eq!(state.current, [2]);
        assert_eq!(wind(&state.reports[0]), "Calm");
        assert_eq!(wind(&state.reports[1]), "VRB 4 kt");
        assert_eq!(wind(&state.reports[2]), "—");
        assert_eq!(code(1002.2), "022");
        assert_eq!(code(995.3), "953");
    }
}
