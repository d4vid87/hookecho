//! Map-anchored warning and storm-cell details and point arrival estimates.

use super::{DisplayedOverlayFrame, HookEchoApp, MapTool, PaneOverlay};
use crate::{
    geo::arrival_eta_min,
    render::mercator::{lonlat_to_world, Camera},
    timefmt::{fmt_clock, fmt_date_clock},
    ui::warning_window,
};
use chrono::{DateTime, Duration, Utc};
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use wxdata::{
    level3::Cell,
    overlay::{AlertInfo, FeatureKind},
};

#[derive(Default)]
pub(super) struct StormInspector {
    selection: Option<Selection>,
    picking: bool,
    target: Option<[f64; 2]>,
}

struct Selection {
    pane: usize,
    anchor: [f64; 2],
    source: Source,
}

enum Source {
    Warning(String),
    Cell { station: String, id: String },
}

impl StormInspector {
    pub(super) fn select_warning(&mut self, pane: usize, anchor: [f64; 2], info: &AlertInfo) {
        self.select(pane, anchor, Source::Warning(info.event_key()));
    }

    pub(super) fn select_cell(&mut self, pane: usize, station: &str, cell: &Cell) {
        self.select(
            pane,
            [cell.lon, cell.lat],
            Source::Cell {
                station: station.to_owned(),
                id: cell.id.clone(),
            },
        );
    }

    fn select(&mut self, pane: usize, anchor: [f64; 2], source: Source) {
        *self = Self {
            selection: Some(Selection {
                pane,
                anchor,
                source,
            }),
            ..Self::default()
        };
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    pub(super) fn is_picking(&self, pane: usize) -> bool {
        self.picking
            && self
                .selection
                .as_ref()
                .is_some_and(|selection| selection.pane == pane)
    }

    pub(super) fn cancel_pick(&mut self) -> bool {
        std::mem::take(&mut self.picking)
    }

    pub(super) fn place_target(&mut self, pane: usize, ll: [f64; 2]) -> bool {
        if !self.is_picking(pane) {
            return false;
        }
        self.picking = false;
        self.target = Some(ll);
        true
    }
}

struct Motion<'a> {
    at: Option<DateTime<Utc>>,
    direction: f32,
    speed: f32,
    origins: &'a [[f64; 2]],
    expires: Option<DateTime<Utc>>,
    source: &'static str,
}

fn estimate(
    motion: Motion<'_>,
    scan: Option<DateTime<Utc>>,
    target: [f64; 2],
) -> Result<(DateTime<Utc>, i64), &'static str> {
    let at = motion.at.ok_or("Motion observation time is unavailable.")?;
    let scan = scan.ok_or("Waiting for the displayed radar scan.")?;
    if at > scan {
        return Err("Motion was observed after this radar scan.");
    }
    if scan - at > Duration::minutes(15) {
        return Err("Motion is too old for this radar scan.");
    }
    if !motion.direction.is_finite()
        || !(0.0..360.0).contains(&motion.direction)
        || !motion.speed.is_finite()
        || motion.speed <= 1.0
    {
        return Err("Usable storm motion is unavailable.");
    }

    let valid_point = |point: &[f64; 2]| {
        (-180.0..=180.0).contains(&point[0]) && (-90.0..=90.0).contains(&point[1])
    };
    // Use the storm-cone geometry and the same 45-minute limit as rain-arrival estimates.
    let arrivals = motion
        .origins
        .iter()
        .filter(|point| valid_point(point))
        .filter_map(|point| {
            arrival_eta_min(
                *point,
                motion.direction,
                motion.speed,
                target,
                15.0,
                f64::from(crate::rain_arrival::MAX_MIN),
            )
            .map(|min| at + Duration::milliseconds((60_000.0 * min).round() as i64))
        });
    arrivals
        .filter(|arrival| *arrival >= scan && motion.expires.is_none_or(|end| *arrival < end))
        .min()
        .map(|arrival| (arrival, ((arrival - scan).num_seconds() + 59) / 60))
        .ok_or("Point is outside the projected path or its valid time.")
}

pub(super) fn cards_for_hits(
    hits: &[&wxdata::overlay::GeoFeature],
) -> Vec<warning_window::WarnCard> {
    let mut seen = std::collections::HashSet::new();
    let mut cards: Vec<_> = hits
        .iter()
        .filter(|f| f.alert.as_ref().is_some_and(|info| seen.insert(&info.id)))
        .filter_map(|f| warning_window::WarnCard::from_feature(f))
        .collect();
    warning_window::sort_cards(&mut cards);
    cards
}

impl HookEchoApp {
    pub(super) fn storm_inspector_available(&self, rect: Rect) -> bool {
        !self.embed && rect.width() >= 180.0 && rect.height() >= 220.0
    }

    pub(super) fn show_storm_inspector(
        &mut self,
        idx: usize,
        cam: Camera,
        rect: Rect,
        overlay: &PaneOverlay,
        painter: &egui::Painter,
    ) {
        if !self.storm_inspector_available(rect) {
            return;
        }
        let Some(selection) = self
            .storm_inspector
            .selection
            .as_ref()
            .filter(|s| s.pane == idx)
        else {
            return;
        };
        let view = &self.views[idx];
        let tz = self.settings.tz_for(view.site.as_deref());
        let time = |value| fmt_clock(value, tz, false);
        let mut bulletin = false;
        let mut cell_details = None;
        let mut close = false;
        let mut arm = false;
        let scan = view.presented_time();
        let live = overlay.key.frame == DisplayedOverlayFrame::Live;
        let picked = self.storm_inspector.target;
        let picking = self.storm_inspector.picking;
        let warning = match &selection.source {
            Source::Warning(key) => overlay.alerts.iter().find(|feature| {
                feature
                    .alert
                    .as_ref()
                    .is_some_and(|info| info.event_key() == *key)
            }),
            Source::Cell { .. } => None,
        };
        let cell = match &selection.source {
            Source::Cell { station, id }
                if self.filters.show_cells
                    && self.cells_site.as_deref() == Some(station)
                    && view.site.as_deref() == Some(station)
                    && view.displayed_station() == Some(station)
                    && live =>
            {
                self.storm_cells.iter().find(|cell| cell.id == *id)
            }
            _ => None,
        };
        if warning.is_none() && cell.is_none() && !picking && picked.is_none() {
            return;
        }
        let point = picked
            .or_else(|| cell.map(|c| [c.lon, c.lat]))
            .unwrap_or(selection.anchor);
        let (x, y) = cam.world_to_screen(
            lonlat_to_world(point[0], point[1]),
            (rect.width(), rect.height()),
        );
        let anchor = rect.min + Vec2::new(x, y);
        let ctx = painter.ctx();
        let compact = super::chrome::compact(ctx);
        let width = (rect.width() - 24.0).min(288.0);
        let max_height = (rect.height() * 0.42).clamp(90.0, 220.0);
        let card_at = if picking {
            rect.center_top() + Vec2::new(-width * 0.5, 92.0)
        } else {
            if !rect.contains(anchor) {
                return;
            }
            painter.circle_filled(anchor, 5.0, Color32::from_rgb(11, 23, 33));
            painter.circle_stroke(anchor, 5.0, Stroke::new(1.5, Color32::WHITE));
            let x = if anchor.x + width + 22.0 <= rect.right() {
                anchor.x + 12.0
            } else {
                (anchor.x - width - 12.0).max(rect.left() + 10.0)
            };
            let min_y = rect.top() + if compact { 142.0 } else { 54.0 };
            let max_y = (rect.bottom() - max_height - 50.0).max(min_y);
            Pos2::new(x, (anchor.y - 22.0).clamp(min_y, max_y))
        };

        let cell_origin = cell.map(|c| [c.lon, c.lat]);
        let motion = if let Some(feature) = warning.filter(|f| f.kind == FeatureKind::Warning) {
            feature.alert.as_ref().and_then(|info| {
                let m = info.motion.as_ref()?;
                Some(Motion {
                    at: m.observed_at,
                    direction: (m.deg + 180.0).rem_euclid(360.0),
                    speed: m.kt,
                    origins: &m.points,
                    expires: info.expires,
                    source: "Published warning motion",
                })
            })
        } else {
            cell.and_then(|c| {
                Some(Motion {
                    at: c.time,
                    direction: c.mvt_deg?,
                    speed: c.mvt_kt?,
                    origins: cell_origin.as_slice(),
                    expires: None,
                    source: "Radar storm-cell tracking (SCIT)",
                })
            })
        };
        let area = egui::Area::new(egui::Id::new(("storm_inspector", idx)))
            .order(egui::Order::Foreground)
            .constrain_to(rect)
            .fixed_pos(card_at);
        let response = area.show(ctx, |ui| {
            ui.set_max_width(width);
            crate::ui::style::window(ctx).show(ui, |ui| {
                let row = if compact { 38.0 } else { 26.0 };
                ui.horizontal(|ui| {
                    ui.strong(if picking || picked.is_some() {
                        "Storm arrival"
                    } else if let Some(info) = warning.and_then(|f| f.alert.as_ref()) {
                        &info.event
                    } else {
                        "Storm cell"
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_sized([row, row], egui::Button::new("×"))
                            .on_hover_text("Close storm details")
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .max_height(max_height - row)
                    .show(ui, |ui| {
                        if picking {
                            ui.label("Tap a point on this map to estimate storm arrival.");
                        } else if let Some(target) = picked {
                            if let Some(m) = motion {
                                let source = m.source;
                                let observed = m.at;
                                match estimate(m, scan, target) {
                                    Ok((arrival, minutes)) if !live || arrival >= Utc::now() => {
                                        ui.label(
                                            egui::RichText::new(format!("About {}", time(arrival)))
                                                .heading(),
                                        );
                                        ui.label(format!("{minutes} min from displayed scan"));
                                    }
                                    Ok(_) => {
                                        ui.label("The projected arrival time has passed.");
                                    }
                                    Err(reason) => {
                                        ui.label(reason);
                                    }
                                }
                                ui.small(observed.map_or_else(
                                    || source.to_owned(),
                                    |at| format!("{source} · {}", time(at)),
                                ));
                            } else {
                                ui.label("Storm motion is unavailable for this scan.");
                            }
                            arm = ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Choose another point"),
                                )
                                .clicked();
                        } else if let Some(feature) = warning {
                            let info = feature.alert.as_ref().expect("selected by alert key");
                            if !info.area.is_empty() {
                                ui.label(&info.area);
                            }
                            if let Some(end) = info.expires {
                                ui.label(format!("Until {}", fmt_date_clock(end, tz)));
                            }
                            for tag in [&info.tornado_detection, &info.damage_threat]
                                .into_iter()
                                .flatten()
                            {
                                ui.label(tag);
                            }
                            if let Some(size) = info.max_hail_in {
                                ui.label(format!("Hail up to {size:.2} in"));
                            }
                            if let Some(wind) = &info.max_wind {
                                ui.label(format!("Wind up to {wind}"));
                            }
                            if feature.kind == FeatureKind::Warning {
                                arm = ui
                                    .add_sized(
                                        [width - 30.0, row],
                                        egui::Button::new("Estimate arrival here"),
                                    )
                                    .clicked();
                            }
                            if ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new(if live {
                                        "Read official bulletin"
                                    } else {
                                        "Read archived details"
                                    }),
                                )
                                .clicked()
                            {
                                bulletin = true;
                            }
                        } else if let Some(cell) = cell {
                            ui.small(format!(
                                "Cell {} · Radar storm-cell tracking (SCIT)",
                                cell.id
                            ));
                            if let (Some(deg), Some(kt)) = (cell.mvt_deg, cell.mvt_kt) {
                                ui.label(format!(
                                    "Moving {} · {}",
                                    crate::geo::compass(deg),
                                    self.settings.priority_rules.format_track_speed(kt)
                                ));
                            }
                            if let Some(dbz) = cell.max_dbz {
                                ui.label(format!("Peak reflectivity {dbz:.0} dBZ"));
                            }
                            if let Some(size) = cell.hail_in {
                                ui.label(format!("Estimated hail {size:.2} in"));
                            }
                            if let Some(chance) = cell.poh {
                                ui.label(format!("Hail probability {chance}%"));
                            }
                            if let Some(chance) = cell.posh {
                                ui.label(format!("Severe hail probability {chance}%"));
                            }
                            arm = ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Estimate arrival here"),
                                )
                                .clicked();
                            if ui
                                .add_sized(
                                    [width - 30.0, row],
                                    egui::Button::new("Full cell details"),
                                )
                                .clicked()
                            {
                                cell_details = Some(cell.clone());
                            }
                        }
                    });
            });
        });
        self.mobile_occlusion.push(response.response.rect);
        if bulletin {
            let (before, after) = self.overlays.split_at(self.alert_overlay_index);
            let features = crate::field_atlas::Features([before, &overlay.alerts, after]);
            let [lon, lat] = selection.anchor;
            let cards = cards_for_hits(&wxdata::overlay::hit_all(features.iter(), lon, lat));
            let selected = warning
                .and_then(|f| f.alert.as_ref())
                .and_then(|info| cards.iter().position(|card| card.info.id == info.id));
            if let Some(card) = selected.and_then(|i| cards.get(i)) {
                self.active = idx;
                if live {
                    self.acknowledge_local_warning(&card.info.event_key());
                }
                self.warning_popup = Some(warning_window::AlertMargin::Bulletin(
                    warning_window::WarningPopup {
                        cards,
                        selected,
                        live,
                        ended: false,
                    },
                ));
                close = true;
            }
        }
        if let Some(cell) = cell_details {
            self.active = idx;
            self.cell_popup = Some(cell);
            close = true;
        }
        if close {
            self.storm_inspector = StormInspector::default();
        } else if arm {
            self.cancel_velocity_pin_pick();
            self.tool = MapTool::Interrogate;
            self.storm_inspector.picking = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrival_uses_motion_time_and_requires_a_forward_fresh_target() {
        let at = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let origin = [-97.0, 33.0];
        let toward = crate::geo::destination_point(origin, 90.0, 37.04);
        let off_track = crate::geo::destination_point(origin, 0.0, 37.04);
        let motion = |stamp, expires| Motion {
            at: stamp,
            direction: 90.0,
            speed: 60.0,
            origins: std::slice::from_ref(&origin),
            expires,
            source: "fixture",
        };
        let scan = at + Duration::minutes(5);
        assert_eq!(
            estimate(motion(Some(at), None), Some(scan), toward),
            Ok((at + Duration::minutes(20), 15))
        );
        assert!(estimate(motion(Some(at), None), Some(scan), off_track).is_err());
        assert_eq!(
            estimate(motion(None, None), Some(scan), toward),
            Err("Motion observation time is unavailable.")
        );
        assert!(estimate(
            motion(Some(at), Some(at + Duration::minutes(18))),
            Some(scan),
            toward
        )
        .is_err());
        assert!(estimate(
            motion(Some(at), None),
            Some(at + Duration::minutes(16)),
            toward
        )
        .is_err());
    }
}
