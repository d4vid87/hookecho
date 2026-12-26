use super::*;
use crate::{
    app::warning_tones::within_radius,
    geo::{great_circle, KM_PER_MILE},
    render::mercator::world_to_lonlat,
    timefmt::fmt_clock,
};
use wxdata::overlay::FeatureKind;

impl HookEchoApp {
    pub(super) fn storm_ranking(
        &self,
        ui: &mut Ui,
        cells: &[&Cell],
        now: DateTime<Utc>,
        selected: Option<&Cell>,
    ) -> Option<Cell> {
        let id = ui.id().with("storm-sort");
        let mut order = ui.data(|d| d.get_temp::<u8>(id)).unwrap_or_default();
        let places = &self.settings.markers;
        if places.is_empty() && order == 1 {
            order = 0;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut order, 0, "In view");
            ui.add_enabled_ui(!places.is_empty(), |ui| {
                ui.selectable_value(&mut order, 1, "My places");
            });
            ui.selectable_value(&mut order, 2, "Peak dBZ");
        });
        ui.data_mut(|d| d.insert_temp(id, order));
        let frame = self.archive_warning_frame();
        let at = frame.warning_time();
        let warnings: Vec<_> = self
            .active_alert_features()
            .iter()
            .filter_map(|f| {
                let a = f.alert.as_ref()?;
                (f.kind == FeatureKind::Warning
                    && a.expires? > at
                    && a.sent_at.is_none_or(|t| t <= at))
                .then_some((f, f.bbox()?))
            })
            .collect();
        let center = self.views[self.active].camera.center;
        let (lon, lat) = world_to_lonlat(center.0, center.1);
        let origin = self.analysis_pin.unwrap_or([lon, lat]);
        let (w, s, e, n) = self.view_bounds();
        let tz = self.settings.tz_for(Some(&self.weather_layers.storm.site));
        let mut rows = Vec::new();
        for &c in cells {
            if order == 0
                && (!(s..=n).contains(&c.lat)
                    || !wxdata::overlay::longitude_ranges_overlap(w, e, c.lon, c.lon))
            {
                continue;
            }
            let p = [c.lon, c.lat];
            let mut distance = great_circle(p, origin).0;
            let mut entry = None;
            let warned = warnings.iter().any(|(f, b)| {
                crate::app::lean_modes::national_warning_priority(f, at).is_some()
                    && within_radius(f, *b, (c.lon, c.lat), 0.)
            });
            let mut reason = if warned {
                "Inside warning polygon".into()
            } else {
                format!(
                    "{:.0} mi from {}",
                    distance / KM_PER_MILE,
                    if self.analysis_pin.is_some() {
                        "pin"
                    } else {
                        "center"
                    }
                )
            };
            if order == 1 {
                let track = arrivals::Track::new(c, &self.settings.priority_rules, now);
                let Some((when, d, m)) = places
                    .iter()
                    .map(|m| {
                        let point = [m.lon, m.lat];
                        (
                            track
                                .as_ref()
                                .and_then(|t| t.entry(point, m.alert_radius_mi, now)),
                            great_circle(p, point).0,
                            m,
                        )
                    })
                    .min_by(|a, b| {
                        a.0.is_none()
                            .cmp(&b.0.is_none())
                            .then(a.0.cmp(&b.0))
                            .then(a.1.total_cmp(&b.1))
                    })
                else {
                    continue;
                };
                distance = d;
                entry = when;
                let coverage = |r| {
                    warnings
                        .iter()
                        .any(|(f, b)| within_radius(f, *b, (m.lon, m.lat), r))
                };
                let alert = if coverage(0.) {
                    "Warning at pin"
                } else if coverage(m.alert_radius_mi) {
                    "Warning overlaps radius"
                } else {
                    "No loaded warning match"
                };
                let text = match (track, when) {
                    (Some(t), Some(time)) => {
                        let (a, b) = t.window(time);
                        if time == now {
                            "Inside radius".to_string()
                        } else {
                            format!(
                                "{} {}–{}",
                                if m.alert_radius_mi > 0. {
                                    "Est. entry"
                                } else {
                                    "Near pin"
                                },
                                fmt_clock(a.max(now), tz, false),
                                fmt_clock(b, tz, false)
                            )
                        }
                    }
                    _ => format!("{:.0} mi · No entry estimate", distance / KM_PER_MILE),
                };
                reason = format!("{} · {text}\n{alert}", m.name);
            }
            rows.push((c, entry, distance, warned, reason));
        }
        if order == 1 {
            rows.sort_by(|a, b| {
                a.1.is_none()
                    .cmp(&b.1.is_none())
                    .then(a.1.cmp(&b.1))
                    .then(a.2.total_cmp(&b.2))
            });
        }
        if order == 0 {
            rows.sort_by(|a, b| b.3.cmp(&a.3).then(a.2.total_cmp(&b.2)));
        }
        if rows.is_empty() {
            fs::caption(
                ui,
                "No matching cells in view. Peak dBZ lists the whole station.",
            );
        }
        if order == 1 {
            fs::caption(ui,"If motion holds · projected track only. Warning coverage depends on loaded polygons.");
        }
        if let Some(notice) = self.archive_warning_notice(frame) {
            fs::caption(ui, notice);
        }
        let mut choice = None;
        egui::ScrollArea::vertical()
            .id_salt("ranked")
            .max_height(166.)
            .show(ui, |ui| {
                for (c, _, _, _, reason) in rows {
                    let active = selected.is_some_and(|v| v.id == c.id);
                    let label = format!(
                        "{}   ·   {:.0} dBZ\n{}",
                        c.id,
                        c.max_dbz.unwrap_or_default(),
                        reason
                    );
                    let r = ui
                        .push_id(&c.id, |ui| {
                            ui.add_sized(
                                [ui.available_width(), 44.],
                                egui::Button::selectable(active, label).wrap(),
                            )
                            .named(&format!("Select cell {}", c.id))
                        })
                        .inner;
                    if r.clicked() {
                        choice = Some(c.clone());
                    }
                }
            });
        choice
    }
}
