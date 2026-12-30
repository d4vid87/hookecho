//! An opt-in, live-only presentation. The same polling, alert filters and
//! notification rules stay in force. No settings are written by this view.
use super::*;
use crate::render::mercator::{lonlat_to_world, Camera};
use crate::ui::forecast_style as fs;
use egui::{vec2, Align2, Color32, Frame, Rect, RichText, Stroke, Ui};
use egui_phosphor::regular as ph;
use wxdata::overlay::FeatureKind;

type Bounds = (f64, f64, f64, f64);
struct Card {
    id: String,
    title: String,
    area: String,
    until: Option<DateTime<Utc>>,
    center: (f64, f64),
    color: Color32,
    group: usize,
}

pub(in crate::app) struct Monitor {
    camera: Camera,
    was_playing: bool,
    was_looping: bool,
    pub(in crate::app) temperature: bool,
    follow: Option<Bounds>,
    focused: Option<(f64, f64)>,
    key: Option<(u64, Bounds, i64, bool)>,
    cards: Vec<Card>,
    counts: [usize; 3],
    index: usize,
    advance: Instant,
    paused: bool,
}

fn group(kind: FeatureKind) -> Option<usize> {
    match kind {
        FeatureKind::Warning => Some(0),
        FeatureKind::Watch | FeatureKind::WatchBox => Some(1),
        FeatureKind::Advisory => Some(2),
        _ => None,
    }
}

fn panel() -> Frame {
    Frame::new()
        .fill(fs::BASE)
        .corner_radius(13)
        .inner_margin(10)
        .stroke(Stroke::new(1., fs::EDGE))
}

impl Monitor {
    fn rotate(&mut self, now: Instant) {
        if self.cards.is_empty() {
            self.index = 0;
            return;
        }
        if !self.paused && now.duration_since(self.advance) >= Duration::from_secs(10) {
            self.index = (self.index + 1) % self.cards.len();
            self.advance = now;
        }
    }

    fn refresh(&mut self, app: &HookEchoApp, now: DateTime<Utc>) {
        // Freeze the search area when following so a moving camera never
        // drops the other polygons from the rotation.
        let bounds = self.follow.unwrap_or_else(|| app.view_bounds());
        let key = (
            app.overlay_gen,
            bounds,
            now.timestamp() / 5,
            app.filters.show_alerts,
        );
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let current = self.cards.get(self.index).map(|a| a.id.clone());
        self.cards.clear();
        self.counts = [0; 3];
        self.index = 0;
        if !app.filters.show_alerts {
            return;
        }
        for row in ui::alert_panel::rows_in_view(&app.alert_features, bounds) {
            let Some(group) = group(row.kind) else {
                continue;
            };
            let a = row.info;
            if a.expires.is_some_and(|e| e <= now)
                || !app.filters.shows_alert_area(row.kind)
                || !app.filters.alert_cats[alerts::category(&a.event).index()]
                || !alerts::event_enabled(&a.event, &app.settings.optional_alert_events)
            {
                continue;
            }
            self.counts[group] += 1;
            let [r, g, b, _] = row.color;
            if current.as_deref() == Some(&a.id) {
                self.index = self.cards.len();
            }
            self.cards.push(Card {
                id: a.id.clone(),
                title: a.event.clone(),
                area: a.area.clone(),
                until: a.expires,
                center: row.center,
                color: Color32::from_rgb(r, g, b),
                group,
            });
        }
    }

    fn ticker(
        &mut self,
        ui: &mut Ui,
        tz: Option<wxdata::tz::Tz>,
        health: &str,
        short: bool,
    ) -> (Option<String>, bool) {
        let mut open = None;
        let mut directory = false;
        let [warn, watch, adv] = self.counts;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            for (i, (n, label, color)) in [
                (warn, "Warnings", Color32::from_rgb(255, 148, 134)),
                (watch, "Watches", fs::GOLD),
                (adv, "Advisories", fs::ACCENT),
            ]
            .into_iter()
            .enumerate()
            {
                let text = RichText::new(format!("{n} {label}"))
                    .size(12.5)
                    .strong()
                    .color(if n > 0 { color } else { fs::MUTED });
                if ui
                    .add_enabled(n > 0, egui::Button::new(text).frame(false))
                    .named(&format!("Show first {label} card"))
                    .clicked()
                {
                    self.index = self.cards.iter().position(|a| a.group == i).unwrap_or(0);
                    self.advance = Instant::now();
                }
            }
            if !short || health != "Alerts current" {
                ui.label(
                    RichText::new(health)
                        .size(12.)
                        .color(if health == "Alerts current" {
                            fs::ACCENT
                        } else {
                            fs::GOLD
                        }),
                );
            }
        });
        if let Some(card) = self.cards.get(self.index) {
            ui.separator();
            let tint = card.color.lerp_to_gamma(fs::INK, 0.32);
            let title = RichText::new(format!("{}  {}", card.title, ph::ARROW_UP_RIGHT))
                .size(if short { 16. } else { 20. })
                .strong()
                .color(tint);
            if ui
                .add(egui::Button::new(title).frame(false).wrap())
                .named("Open monitor bulletin")
                .clicked()
            {
                open = Some(card.id.clone());
            }
            let end = card
                .until
                .map(|at| format!("Until {}", crate::timefmt::fmt_clock(at, tz, false)))
                .unwrap_or_default();
            let area = if card.area.is_empty() {
                "See bulletin for area"
            } else {
                &card.area
            };
            ui.add(egui::Label::new(RichText::new(area).size(14.).color(fs::INK)).truncate())
                .on_hover_text(area);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                fs::caption(
                    ui,
                    format!("{} / {}   {end}", self.index + 1, self.cards.len()),
                );
                let (icon, label) = if self.paused {
                    (ph::PLAY, "Resume cards")
                } else {
                    (ph::PAUSE, "Pause cards")
                };
                if ui
                    .add_sized([36., 32.], egui::Button::new(icon))
                    .named(label)
                    .on_hover_text(label)
                    .clicked()
                {
                    self.paused = !self.paused;
                    self.advance = Instant::now();
                }
                if ui
                    .add_sized([36., 32.], egui::Button::new(ph::SKIP_FORWARD))
                    .named("Next alert")
                    .clicked()
                {
                    self.index = (self.index + 1) % self.cards.len();
                    self.advance = Instant::now();
                }
                if ui.button("All alerts").clicked() {
                    directory = true;
                }
            });
        } else if health == "Alerts current" {
            fs::caption(ui, "No matching alerts in this area.");
        }
        (open, directory)
    }
}

impl HookEchoApp {
    pub(super) fn can_monitor(&self) -> bool {
        let v = &self.views[self.active];
        !self.analyst_open
            && self.views.len() == 1
            && !self.comparing_forecast()
            && self.archive_warning_frame() == DisplayedOverlayFrame::Live
            && if self.lean_national_active() {
                !self.national_forecast() && !self.national_timeline.previewing()
            } else {
                v.timeline.following
                    && v.show_radar
                    && v.site.is_some()
                    && !self.radar_hidden_by_layer(self.active)
            }
    }

    pub(super) fn start_monitor(&mut self) {
        if !self.can_monitor() {
            return;
        }
        self.finish_map_tools();
        self.weather_layers.open = false;
        let national = self.lean_national_active();
        let temperature = self.layer_obs_on();
        let v = &mut self.views[self.active];
        self.monitor = Some(Monitor {
            camera: v.camera,
            was_playing: v.timeline.playing,
            was_looping: v.timeline.loop_enabled,
            temperature,
            follow: None,
            focused: None,
            key: None,
            cards: vec![],
            counts: [0; 3],
            index: 0,
            advance: Instant::now(),
            paused: false,
        });
        if !national {
            self.autoplay_pending = false;
            v.timeline.loop_enabled = true;
            if !v.timeline.playing {
                v.timeline.toggle_play();
            }
        }
    }

    pub(super) fn monitor_mode(&mut self, ctx: &egui::Context, map: Rect) -> bool {
        let Some(mut m) = self.monitor.take() else {
            return false;
        };
        let national = self.lean_national_active();
        let now = Utc::now();
        let short = map.width() < 640.;
        let mut exit = !self.can_monitor()
            || self.map_margin_open()
            || self.drawer.is_open()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut open = None;
        let mut directory = false;
        if !exit {
            let health = self.warnings_health_label();
            let view = &self.views[self.active];
            if m.focused.is_some_and(|c| view.camera.center != c) {
                m.follow = None;
                m.focused = None;
            }
            m.refresh(self, now);
            m.rotate(Instant::now());
            let site = if national {
                "MRMS"
            } else {
                view.painted_frame_details()
                    .and_then(|details| details["site"].as_str())
                    .or_else(|| view.displayed_station())
                    .or(view.site.as_deref())
                    .unwrap_or("Radar")
            };
            let tz = if national {
                self.active_tz()
            } else {
                self.settings.tz_for(Some(site))
            };
            let stamp = if national {
                self.weather_reference_time()
            } else {
                view.presented_time()
            };
            let delayed = if national {
                stamp.is_some_and(|t| (now - t).num_minutes() >= 15)
            } else {
                self.interrupted_station()
            };
            let clock = crate::timefmt::fmt_clock(now, tz, true);
            let clock = if short { clock } else { format!("Now {clock}") };
            let scan = stamp
                .map(|s| crate::timefmt::fmt_clock(s, tz, !short))
                .unwrap_or_else(|| "Waiting…".into());
            let position = if national { 12. } else { 29. };
            let top = egui::Area::new("monitor_clock".into())
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(Align2::CENTER_TOP, vec2(0., position))
                .show(ctx, |ui| {
                    panel().show(ui, |ui| {
                        fs::apply(ui);
                        ui.set_width((map.width() - 45.).clamp(200., 656.));
                        ui.spacing_mut().item_spacing = vec2(5., 3.);
                        ui.horizontal_wrapped(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("{site}   ·   {clock}"))
                                        .size(if short { 14. } else { 17. })
                                        .strong()
                                        .color(fs::INK),
                                );
                                let label = if stamp.is_none() {
                                    "Radar"
                                } else if delayed {
                                    "Delayed"
                                } else {
                                    "Scan"
                                };
                                ui.label(
                                    RichText::new(format!("{label}  {scan}"))
                                        .size(13.)
                                        .color(if delayed { fs::GOLD } else { fs::MUTED }),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let btn = |icon, label| {
                                        egui::Button::new(
                                            RichText::new(if short { icon } else { label })
                                                .size(if short { 18. } else { 14. }),
                                        )
                                        .min_size(vec2(36., 40.))
                                    };
                                    if ui
                                        .add(btn(ph::X, "Exit"))
                                        .named("Exit monitor")
                                        .on_hover_text("Exit monitor")
                                        .clicked()
                                    {
                                        exit = true;
                                    }
                                    if ui
                                        .add(
                                            btn(ph::THERMOMETER, "Temperature")
                                                .selected(m.temperature),
                                        )
                                        .named_toggle("Monitor temperature", m.temperature)
                                        .on_hover_text("Station temperatures")
                                        .clicked()
                                    {
                                        m.temperature = !m.temperature;
                                    }
                                    let follow = m.follow.is_some();
                                    if ui
                                        .add_enabled(
                                            follow || !m.cards.is_empty(),
                                            btn(ph::CROSSHAIR, "Follow").selected(follow),
                                        )
                                        .named_toggle("Follow alerts", follow)
                                        .on_hover_text("Center the map on each alert in this area")
                                        .clicked()
                                    {
                                        m.follow = (!follow).then(|| self.view_bounds());
                                        m.focused = None;
                                    }
                                },
                            );
                        });
                    })
                });
            self.mobile_occlusion.push(top.response.rect);
            let bottom = egui::Area::new("monitor_ticker".into())
                .order(egui::Order::Foreground)
                .constrain_to(map)
                .anchor(Align2::CENTER_BOTTOM, vec2(0., -12.))
                .show(ctx, |ui| {
                    panel().show(ui, |ui| {
                        fs::apply(ui);
                        ui.set_width((map.width() - 45.).clamp(200., 656.));
                        ui.spacing_mut().item_spacing = vec2(6., 4.);
                        egui::ScrollArea::vertical()
                            .max_height((map.bottom() - top.response.rect.bottom() - 44.).max(64.))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                (open, directory) = m.ticker(ui, tz, health, short);
                            });
                    })
                });
            self.mobile_occlusion.push(bottom.response.rect);
            exit |= open.is_some() || directory;
            if !exit && m.follow.is_some() && health == "Alerts current" {
                if let Some(card) = m.cards.get(m.index) {
                    let center = lonlat_to_world(card.center.0, card.center.1);
                    if m.focused != Some(center) {
                        let v = &mut self.views[self.active];
                        v.camera_motion.cancel();
                        v.camera.center = center;
                        v.recenter_on_ready = false;
                        m.focused = Some(center);
                    }
                }
            }
        }
        if exit {
            if self.views.len() == 1 && !self.analyst_open {
                let view = &mut self.views[self.active];
                view.camera_motion.cancel();
                view.camera = m.camera;
                view.timeline.loop_enabled = m.was_looping;
                if !national && view.timeline.following && view.timeline.playing != m.was_playing {
                    view.timeline.toggle_play();
                    if !m.was_playing {
                        view.timeline.go_head();
                    }
                }
            }
            if let Some(id) = open {
                self.open_alert_popup(&id);
            }
            if directory {
                self.open_station_alerts();
            }
            ctx.request_repaint();
            return false;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.monitor = Some(m);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ticker_respects_pause_interval_and_empty_area() {
        let start = Instant::now();
        let mut monitor = Monitor {
            camera: Camera::at_lonlat(-97., 35., 8.),
            was_playing: false,
            was_looping: false,
            temperature: false,
            follow: None,
            focused: None,
            key: None,
            cards: ["a", "b"]
                .map(|id| Card {
                    id: id.into(),
                    title: "Wind Advisory".into(),
                    area: String::new(),
                    until: None,
                    center: (-97., 35.),
                    color: Color32::WHITE,
                    group: 2,
                })
                .into(),
            counts: [0, 0, 2],
            index: 0,
            advance: start,
            paused: false,
        };
        monitor.rotate(start + Duration::from_secs(9));
        assert_eq!(monitor.index, 0);
        monitor.rotate(start + Duration::from_secs(10));
        assert_eq!(monitor.index, 1);
        monitor.paused = true;
        monitor.rotate(start + Duration::from_secs(24));
        assert_eq!(monitor.index, 1);
        monitor.paused = false;
        monitor.rotate(start + Duration::from_secs(25));
        assert_eq!(monitor.index, 0);
        monitor.index = 1;
        monitor.cards.clear();
        monitor.rotate(start + Duration::from_secs(35));
        assert_eq!(monitor.index, 0);
    }

    #[test]
    fn only_bulletins_count_in_monitor() {
        assert_eq!(group(FeatureKind::Warning), Some(0));
        assert_eq!(group(FeatureKind::Watch), Some(1));
        assert_eq!(group(FeatureKind::WatchBox), Some(1));
        assert_eq!(group(FeatureKind::Advisory), Some(2));
        assert_eq!(group(FeatureKind::ProbSevere), None);
        assert_eq!(group(FeatureKind::Statement), None);
    }
}
