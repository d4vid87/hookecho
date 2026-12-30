//! Scan-relative estimates for the same SCIT polyline that the user sees.
//! Only the selected storm loads map detail. Saved locations never leave the device.
use super::{
    fs, lonlat_to_world, ph, priority, Cell, DateTime, HookEchoApp, PriorityRules, Ui, Utc,
};
use crate::{
    app::{
        forecast_briefing::{spawn, Job},
        storm_inspector::storm_track_tools::{track_places, TrackPoint},
    },
    geo::{fmt_distance, great_circle},
    render::mercator::world_to_lonlat,
    timefmt::fmt_clock,
    ui::{a11y::Named as _, cell_window::error_km},
    vector_tiles::PlaceLabel,
};
use chrono::Duration;
use egui::{vec2, Button, FontId, RichText, TextFormat};
use wxdata::tz::Tz;

type Time = DateTime<Utc>;

#[derive(Clone, PartialEq)]
pub(super) struct Track {
    points: Vec<TrackPoint>,
    radius_km: f64,
    margin: Duration,
}

impl Track {
    pub(super) fn new(cell: &Cell, rules: &PriorityRules, now: Time) -> Option<Self> {
        let start = cell.time?;
        let speed = f64::from(cell.mvt_kt?);
        if !rules.track_line
            || !priority::track_visible(cell, rules, now)
            || speed <= 1.
            || start > now
            || now - start > Duration::minutes(15)
            || cell.lat.abs() > 85.
        {
            return None;
        }
        let mut points = vec![TrackPoint {
            point: [cell.lon, cell.lat],
            at: start,
        }];
        for step in cell
            .track
            .iter()
            .take_while(|p| p.minutes <= rules.track_horizon_min.clamp(15, 60))
        {
            let point = [step.lon, step.lat];
            let at = start.checked_add_signed(Duration::minutes(step.minutes.into()))?;
            let prev = points.last()?;
            if !(-180.0..=180.0).contains(&step.lon)
                || !(-85.0..=85.0).contains(&step.lat)
                || at <= prev.at
                || (step.lon - prev.point[0]).abs() >= 180.
                || great_circle(prev.point, point).0 > 3. + 3. * (at - prev.at).num_minutes() as f64
            {
                return None;
            }
            points.push(TrackPoint { point, at });
        }
        if points.last()?.at <= now
            || points
                .windows(2)
                .all(|w| great_circle(w[0].point, w[1].point).0 < 0.01)
        {
            return None;
        }
        // Floor the proximity search at 2 km to include town centers near the
        // line. The time margin is positional error divided by speed, rounded
        // outward to whole minutes, with a three-minute minimum.
        let error = error_km(cell)?;
        let margin = Duration::minutes(((error * 60. / (speed * 1.852)).ceil() as i64).max(3));
        Some(Self {
            points,
            radius_km: error.max(2.),
            margin,
        })
    }

    // Signed along-track and cross-track distances on each short SCIT leg.
    // Clip both ends so a past passage cannot appear as a future arrival.
    pub(super) fn entry(&self, p: [f64; 2], miles: f64, now: Time) -> Option<Time> {
        if !miles.is_finite()
            || miles < 0.
            || !(-180.0..=180.).contains(&p[0])
            || !(-85.0..=85.).contains(&p[1])
        {
            return None;
        }
        if miles == 0. {
            return self.nearest(p).filter(|t| *t >= now);
        }
        let radius = miles * crate::geo::KM_PER_MILE;
        self.points.windows(2).find_map(|leg| {
            let (a, b) = (&leg[0], &leg[1]);
            if b.at < now {
                return None;
            }
            let (len, dir) = great_circle(a.point, b.point);
            let (dist, brg) = great_circle(a.point, p);
            if len < 1e-6 {
                return (dist <= radius).then_some(now.max(a.at));
            }
            let angle = (brg - dir).to_radians();
            let half2 = radius.powi(2) - (dist * angle.sin()).powi(2);
            if half2 < -1e-8 {
                return None;
            }
            let half = half2.max(0.).sqrt();
            let center = dist * angle.cos();
            let span = (b.at - a.at).num_milliseconds() as f64;
            let start = (center - half)
                .max(0.)
                .max(len * (now - a.at).num_milliseconds() as f64 / span);
            (start <= len.min(center + half) + 1e-8)
                .then(|| a.at + Duration::milliseconds((span * start / len).round() as i64))
        })
    }

    pub(super) fn window(&self, at: Time) -> (Time, Time) {
        let first = self.points[0].at;
        let last = self.points.last().unwrap().at;
        (
            at.checked_sub_signed(self.margin)
                .unwrap_or(first)
                .max(first),
            at.checked_add_signed(self.margin).unwrap_or(last).min(last),
        )
    }

    // Project onto each timed leg. Ignore points behind the start or past
    // the end instead of snapping them to the first or last time.
    fn nearest(&self, point: [f64; 2]) -> Option<Time> {
        if !(-180.0..=180.0).contains(&point[0]) || !(-85.0..=85.0).contains(&point[1]) {
            return None;
        }
        self.points
            .windows(2)
            .filter_map(|pair| {
                let (km, heading) = great_circle(pair[0].point, pair[1].point);
                if km < 0.01 {
                    return None;
                }
                let (distance, bearing) = great_circle(pair[0].point, point);
                let angle = (bearing - heading).to_radians();
                let ratio = distance * angle.cos() / km;
                let miss = distance * angle.sin().abs();
                if !(0.0..=1.0).contains(&ratio) || miss > self.radius_km {
                    return None;
                }
                let dt = (pair[1].at - pair[0].at).num_milliseconds() as f64 * ratio;
                Some((miss, pair[0].at + Duration::milliseconds(dt.round() as i64)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at)| at)
    }
}

struct Stop {
    name: String,
    icon: &'static str,
    point: [f64; 2],
    at: Time,
}

fn arrival_row(ui: &mut Ui, stop: &Stop, track: &Track, tz: Option<Tz>) -> bool {
    let (start, end) = track.window(stop.at);
    let when = format!(
        "{} – {}",
        fmt_clock(start, tz, false),
        fmt_clock(end, tz, false)
    );
    let ink = match stop.icon {
        ph::MAP_PIN => crate::workspace_style::NEON_GREEN,
        ph::ROAD_HORIZON => fs::GOLD,
        _ => fs::ACCENT,
    };
    let mut label = egui::text::LayoutJob::default();
    label.append(
        &stop.name,
        0.,
        TextFormat::simple(FontId::proportional(14.), fs::INK),
    );
    label.append(
        &format!("\n{when}"),
        0.,
        TextFormat::simple(FontId::proportional(12.5), fs::MUTED),
    );
    let width = ui.available_width();
    label.wrap.max_width = (width - 72.).max(48.);
    let text = ui.painter().layout_job(label);
    let height = (text.size().y + 12.).max(44.);
    let button = Button::new((
        RichText::new(stop.icon).size(19.).color(ink),
        egui::WidgetText::from(text),
    ))
    .right_text(ph::CROSSHAIR)
    .frame_when_inactive(false)
    .wrap();
    ui.add_sized(vec2(width, height), button)
        .named(&format!("Center on {} · {when}", stop.name))
        .clicked()
}

fn towns_on_track(track: &Track, towns: Vec<PlaceLabel>) -> Vec<Stop> {
    let mut rows: Vec<Stop> = Vec::new();
    for label in towns.into_iter().filter(|l| l.city || l.min_zoom <= 8.5) {
        let (lon, lat) = world_to_lonlat(label.world[0], label.world[1]);
        let point = [lon, lat];
        let Some(at) = track.nearest(point) else {
            continue;
        };
        if rows
            .iter()
            .any(|r| r.name == label.name && great_circle(r.point, point).0 < 1.)
        {
            continue;
        }
        rows.push(Stop {
            name: label.name,
            icon: ph::BUILDINGS,
            point,
            at,
        });
    }
    rows
}

type MapStops = (Vec<Stop>, bool);

// Keep a short loop's results with their own scan, even at playback speeds
// faster than a tile request. A single in-flight job bounds network usage.
#[derive(Default)]
pub(super) struct Timeline {
    id: String,
    pending: Option<(Track, Job<MapStops>)>,
    recent: Vec<(Track, Vec<Stop>, bool)>,
}

impl Timeline {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    fn show(&mut self, app: &HookEchoApp, ui: &mut Ui, cell: &Cell, now: Time) -> Option<[f64; 2]> {
        if self.id != cell.id {
            *self = Self {
                id: cell.id.clone(),
                ..Self::default()
            };
        }
        let Some(track) = Track::new(cell, &app.settings.priority_rules, now) else {
            fs::caption(
                ui,
                "Arrival estimates need a fresh, moving track that passes the quality filters.",
            );
            return None;
        };
        if let Some(result) = self.pending.as_ref().and_then(|(_, job)| job.take()) {
            let (path, _) = self.pending.take().unwrap();
            let (rows, complete) = result.unwrap_or_default();
            self.recent.insert(0, (path, rows, complete));
            self.recent.truncate(24);
        }
        let saved: Vec<_> = app
            .settings
            .markers
            .iter()
            .filter_map(|m| {
                let point = [m.lon, m.lat];
                let at = track.entry(point, m.alert_radius_mi, now)?;
                Some(Stop {
                    name: if m.alert_radius_mi > 0. {
                        format!(
                            "{} · {:.0} mi {}",
                            m.name,
                            m.alert_radius_mi,
                            if at == now { "inside" } else { "entry" }
                        )
                    } else {
                        m.name.clone()
                    },
                    icon: ph::MAP_PIN,
                    at,
                    point,
                })
            })
            .collect();
        let tz = app.settings.tz_for(Some(&app.weather_layers.storm.site));
        let mut rows: Vec<_> = saved.iter().collect();
        let index = self.recent.iter().position(|(path, _, _)| *path == track);
        let mut partial = false;
        if let Some(i) = index {
            let (_, detail, complete) = &self.recent[i];
            rows.extend(detail);
            partial = !complete;
        } else if self.pending.is_none() {
            let http = app.http.clone();
            let template = app.pane_vtiles[app.active].offline_template();
            let path = track.clone();
            let job = spawn(app, ui.ctx(), async move {
                let (roads, towns, complete) =
                    track_places(&http, template, &path.points, path.radius_km).await?;
                let mut rows = towns_on_track(&path, towns);
                for road in roads {
                    let name = match road.junction {
                        Some(junction) => format!("{} near {junction}", road.name),
                        None => road.name,
                    };
                    rows.push(Stop {
                        name,
                        icon: ph::ROAD_HORIZON,
                        at: road.at,
                        point: road.point,
                    });
                }
                Ok((rows, complete))
            });
            self.pending = Some((track.clone(), job));
        }
        rows.retain(|r| track.window(r.at).1 >= now);
        rows.sort_by_key(|r| r.at);
        fs::section(ui, ph::CLOCK, "Estimated arrivals");
        let mut focus = None;
        if !rows.is_empty() {
            fs::card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut list = |ui: &mut Ui, items: &[&Stop]| {
                    for row in items {
                        if arrival_row(ui, row, &track, tz) {
                            focus = Some(row.point);
                        }
                    }
                };
                let (first, rest) = rows.split_at(4.min(rows.len()));
                list(ui, first);
                if !rest.is_empty() {
                    ui.collapsing(format!("{} more stops", rest.len()), |ui| list(ui, rest));
                }
            });
        } else if index.is_some() && !partial {
            fs::caption(
                ui,
                "No upcoming saved places, towns or named crossings found along this track.",
            );
        }
        match index {
            None => fs::caption(ui, "Checking towns and highways…"),
            Some(i) if partial => {
                ui.horizontal_wrapped(|ui| {
                    fs::caption(ui, "Map data may be incomplete.");
                    if ui.button("Retry").named("Retry arrival map data").clicked() {
                        self.recent.remove(i);
                        ui.ctx().request_repaint();
                    }
                });
            }
            Some(_) => {}
        }
        let view = &app.views[app.active];
        let clock = if view.presented_as_live() && !view.timeline.playing {
            "Scan"
        } else {
            "Playback"
        };
        fs::caption(ui, format!(
            "{clock} {} · Places within {} of the projected center path. Windows use track error and speed. Storms can change direction.",
            crate::timefmt::fmt_date_clock(track.points[0].at, tz), fmt_distance(track.radius_km, app.metric(), 1)
        ));
        focus
    }
}

impl HookEchoApp {
    pub(super) fn show_cell_arrivals(&mut self, ui: &mut Ui, cell: &Cell, now: Time) {
        let mut timeline = std::mem::take(&mut self.weather_layers.storm.arrivals);
        let point = timeline.show(self, ui, cell, now);
        self.weather_layers.storm.arrivals = timeline;
        if let Some([lon, lat]) = point {
            self.follow_cell = None;
            let view = &mut self.views[self.active];
            view.camera_motion.cancel();
            view.camera_placed = true;
            view.recenter_on_ready = false;
            view.camera.center = lonlat_to_world(lon, lat);
            view.camera.zoom = view.camera.zoom.max(9.);
            self.weather_layers.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell() -> Cell {
        Cell {
            time: Some(Time::UNIX_EPOCH),
            lon: -96.,
            lat: 33.,
            max_dbz: Some(57.),
            mvt_deg: Some(90.),
            mvt_kt: Some(30.),
            fcst_err_nm: Some(2.),
            track: vec![
                wxdata::level3::TrackPoint {
                    lon: -95.85,
                    lat: 33.,
                    minutes: 15,
                },
                wxdata::level3::TrackPoint {
                    lon: -95.85,
                    lat: 33.15,
                    minutes: 30,
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn arrivals_follow_the_scan_polyline_and_clip_error_windows_to_its_bounds() {
        let t = Time::UNIX_EPOCH;
        let track = Track::new(&cell(), &PriorityRules::default(), t).unwrap();
        assert_eq!(
            track.nearest([-95.85, 33.075]),
            Some(t + Duration::seconds(1350))
        );
        for outside in [[-96.1, 33.], [-95.85, 33.25], [-96.5, 35.], [f64::NAN, 33.]] {
            assert_eq!(track.nearest(outside), None);
        }
        assert_eq!(track.margin, Duration::minutes(4));
        assert_eq!(
            track.window(t + Duration::minutes(2)),
            (t, t + Duration::minutes(6))
        );
        assert_eq!(
            track.window(t + Duration::minutes(29)),
            (t + Duration::minutes(25), t + Duration::minutes(30))
        );
    }

    #[test]
    fn radius_crossing_is_clipped_to_the_future() {
        let t = Time::UNIX_EPOCH;
        let track = Track::new(&cell(), &PriorityRules::default(), t).unwrap();
        let end = [-95.85, 33.];
        let halfway = great_circle([-96., 33.], end).0 / 2. / crate::geo::KM_PER_MILE;
        assert_eq!(
            track.entry(end, halfway, t),
            Some(t + Duration::seconds(450))
        );
        assert_eq!(track.entry(end, 20., t), Some(t));
        assert_eq!(track.entry(end, 0., t), Some(t + Duration::minutes(15)));
        assert_eq!(
            track.entry([-96., 33.], 1., t + Duration::minutes(10)),
            None
        );
        assert_eq!(track.entry(end, 20., t + Duration::minutes(31)), None);
        assert_eq!(track.entry(end, f64::NAN, t), None);
    }

    #[test]
    fn arrivals_obey_display_filters_and_reject_stale_or_invalid_scans() {
        let t = Time::UNIX_EPOCH;
        let mut rules = PriorityRules {
            track_horizon_min: 15,
            ..Default::default()
        };
        let mut storm = cell();
        assert!(Track::new(&storm, &rules, t)
            .unwrap()
            .nearest([-95.85, 33.075])
            .is_none());
        rules.track_line = false;
        assert!(Track::new(&storm, &rules, t).is_none());
        rules = PriorityRules::default();
        for now in [t - Duration::seconds(1), t + Duration::minutes(16)] {
            assert!(Track::new(&storm, &rules, now).is_none());
        }
        for invalid in [
            Cell {
                mvt_kt: Some(0.),
                ..cell()
            },
            Cell {
                fcst_err_nm: None,
                ..cell()
            },
            Cell {
                fcst_err_nm: Some(8.),
                ..cell()
            },
            Cell {
                track: vec![],
                ..cell()
            },
            Cell {
                max_dbz: Some(49.),
                ..cell()
            },
        ] {
            assert!(Track::new(&invalid, &rules, t).is_none());
        }
        storm.track[1].minutes = 15;
        assert!(Track::new(&storm, &rules, t).is_none());
        storm.track[1].minutes = 30;
        storm.track[1].lon = -50.;
        assert!(Track::new(&storm, &rules, t).is_none());
    }

    #[test]
    fn nearby_towns_are_deduplicated_and_long_arrival_names_fit_on_a_phone() {
        let track = Track::new(&cell(), &PriorityRules::default(), Time::UNIX_EPOCH).unwrap();
        let town = |lon| PlaceLabel {
            world: lonlat_to_world(lon, 33.).into(),
            name: "A very long town name for testing".into(),
            city: true,
            rank: 1,
            min_zoom: 6.,
            shield: crate::vector_tiles::RoadShield::None,
        };
        let towns = towns_on_track(&track, vec![town(-95.95), town(-95.9501), town(-97.)]);
        assert_eq!(towns.len(), 1);
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let panel = ui.scope(|ui| {
                ui.set_width(220.);
                fs::apply(ui);
                fs::card(ui, |ui| {
                    arrival_row(ui, &towns[0], &track, wxdata::tz::site_tz("KFWS"));
                });
            });
            assert!(
                panel.response.rect.width() <= 221.,
                "{:?}",
                panel.response.rect
            );
        });
    }
}
