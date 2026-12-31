//! Dispatch shares the warning directory's viewport, severity order and bulletin
//! reader. A replay always uses the warning frame painted on the active pane.
use super::*;
use crate::timefmt::{fmt_clock, fmt_date_clock};
use crate::ui::warning_window::WarnCard;
use egui::{pos2, vec2, Align, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use egui_phosphor::regular as ph;
use wxdata::{overlay::AlertInfo, tz::Tz, vtec::Vtec};

const PAPER: Color32 = Color32::from_rgb(33, 30, 32);
const TYPE: Color32 = Color32::from_rgb(255, 247, 233);
const MUTED: Color32 = Color32::from_rgb(207, 197, 190);
const AMBER: Color32 = Color32::from_rgb(255, 182, 118);
const HIGHLIGHT: Color32 = Color32::from_rgb(63, 49, 44);
const RULE: Color32 = Color32::from_rgb(118, 103, 92);

struct Entry {
    key: String,
    id: String,
    event: String,
    area: String,
    #[cfg(target_arch = "wasm32")]
    issuer: String,
    #[cfg(target_arch = "wasm32")]
    expires: Option<DateTime<Utc>>,
    kind: overlay::FeatureKind,
    color: Color32,
}

// Avoid walking every polygon and re-parsing the severity of every bulletin
// on every repaint. The body and geometry stay in the existing feed.
struct Index {
    frame: DisplayedOverlayFrame,
    generation: u64,
    bounds: (f64, f64, f64, f64),
    next_change: Option<DateTime<Utc>>,
    entries: Vec<Entry>,
}

impl HookEchoApp {
    fn dispatch_index(&self, ui: &egui::Context, id: egui::Id, frame: DisplayedOverlayFrame) -> Arc<Index> {
        let id = id.with("dispatch index");
        let bounds = self.view_bounds();
        let generation = if frame == DisplayedOverlayFrame::Live {
            self.overlay_gen
        } else {
            self.archive_warning_generation
        };
        let at = frame.warning_time();
        if let Some(index) = ui.data(|d| d.get_temp::<Arc<Index>>(id)) {
            if index.frame == frame
                && index.generation == generation
                && index.bounds == bounds
                && index.next_change.is_none_or(|t| t > at)
            {
                return index;
            }
        }
        let mut next_change = None;
        let mut entries = Vec::new();
        for row in ui::alert_panel::rows_in_view(self.active_alert_features(), bounds) {
            let a = row.info;
            if a.expires.is_some_and(|end| end <= at) {
                continue;
            }
            if let Some(t) = a.sent_at.filter(|t| *t > at).or(a.expires) {
                next_change = Some(t.min(next_change.unwrap_or(t)));
            }
            if a.sent_at.is_some_and(|start| start > at) {
                continue;
            }
            let [r, g, b, _] = row.color;
            entries.push(Entry {
                key: a.event_key(),
                id: a.id.clone(),
                event: a.event.clone(),
                area: a.area.clone(),
                #[cfg(target_arch = "wasm32")]
                issuer: a.provenance.as_ref().and_then(|p| p.issuer.clone()).unwrap_or_default(),
                #[cfg(target_arch = "wasm32")]
                expires: a.expires,
                kind: row.kind,
                color: Color32::from_rgb(r, g, b),
            });
        }
        let index = Arc::new(Index {
            frame,
            generation,
            bounds,
            next_change,
            entries,
        });
        ui.data_mut(|d| d.insert_temp(id, index.clone()));
        index
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn dock_bulletins(&self, ctx: &egui::Context) -> (usize, Vec<serde_json::Value>) {
        let feed = self.dispatch_index(ctx, egui::Id::new("dock alerts"), self.archive_warning_frame());
        let tz = self.active_tz();
        // The full directory remains available from Warnings. Only send the
        // most urgent rows to the dock, keeping the total independent of this cap.
        let rows = feed.entries.iter().take(12).map(|e| serde_json::json!([
            e.id, e.event, e.area, [e.color.r(), e.color.g(), e.color.b()],
            e.issuer, e.expires.map(|at| fmt_date_clock(at, tz)), e.key
        ])).collect();
        (feed.entries.len(), rows)
    }

    pub(super) fn warning_strip(&mut self, ui: &mut Ui) {
        let frame = self.archive_warning_frame();
        let live = frame == DisplayedOverlayFrame::Live;
        let feed = self.dispatch_index(ui.ctx(), ui.id(), frame);
        let key = egui::Id::new(("desktop bulletin", live));
        let chosen = ui.data(|d| d.get_temp::<String>(key));
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(format!("{}  All warnings", ph::WARNING)).clicked() {
                    self.open_station_alerts();
                }
                for (i, row) in feed.entries.iter().enumerate() {
                    let on = chosen.as_ref().map_or(i == 0, |k| k == &row.key);
                    if ui.selectable_label(on, egui::RichText::new(&row.event).color(row.color))
                        .named_toggle_hint(&row.event, on, &row.area).clicked() {
                        ui.data_mut(|d| d.insert_temp(key, row.key.clone()));
                        self.open_alert_popup(&row.id);
                    }
                }
            });
        });
    }

    pub(super) fn dispatch_panel(&mut self, ui: &mut Ui, compact: bool) {
        let full = ui.max_rect();
        // A landscape phone can use a narrow side panel instead of a top strip.
        let compact = compact && full.height() < 240.;
        ui.shrink_clip_rect(full);
        ui.painter().rect_filled(full, 0, PAPER);
        ui.painter().line_segment(
            [
                if compact {
                    full.left_bottom()
                } else {
                    full.right_top()
                },
                full.right_bottom(),
            ],
            Stroke::new(1., Color32::from_white_alpha(32)),
        );
        let rect = full.shrink2(if compact {
            vec2(12., 7.)
        } else {
            vec2(22., 18.)
        });
        if !rect.is_positive() {
            return;
        }
        let frame = self.archive_warning_frame();
        let live = frame == DisplayedOverlayFrame::Live;
        let feed = self.dispatch_index(ui.ctx(), ui.id(), frame);
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        let notice = if live {
            ui::alert_panel::feed_notice(
                health.last_success,
                health.freshness_window,
                health.last_update_failed(),
                self.alert_coverage.covers(feed.bounds),
            )
        } else {
            self.archive_warning_notice(frame).map(str::to_owned)
        };
        let source = if live { "LIVE" } else { "ARCHIVE" };
        let key = if self.settings.radar_layout.template().is_some() {
            egui::Id::new(("desktop bulletin", live))
        } else {
            ui.id().with(("dispatch event", live))
        };
        let chosen = ui.data(|d| d.get_temp::<String>(key));
        let current = feed
            .entries
            .iter()
            .find(|row| Some(&row.key) == chosen.as_ref())
            .or_else(|| feed.entries.first());
        let Some(entry) = current else {
            let status = if live {
                health
                    .last_success
                    .map(|age| format!("Last update  ·  {} ago", humanize(age.as_secs() as i64)))
            } else if let DisplayedOverlayFrame::Scan(_) = frame {
                Some(fmt_date_clock(frame.warning_time(), self.active_tz()))
            } else {
                None
            };
            if empty(
                ui,
                rect,
                compact,
                source,
                notice.as_deref(),
                status.as_deref(),
            ) {
                self.open_station_alerts();
                self.warning_timeline.show_activity = true;
            }
            return;
        };
        // Use VTEC event identity for selection. A continued warning has a new CAP id.
        let selected = picker(ui, rect, entry, &feed.entries, source, compact);
        if let Some(menu) = selected {
            self.mobile_occlusion.push(menu.response.rect);
            if let Some(event) = menu.inner {
                ui.data_mut(|d| d.insert_temp(key, event));
                ui.ctx().request_repaint();
                return;
            }
        }
        let markers = if live {
            Arc::from([])
        } else {
            self.warning_timeline_markers()
        };
        let Some(alert) = self
            .active_alert_features()
            .iter()
            .filter_map(|f| f.alert.as_ref())
            .find(|a| a.id == entry.id)
        else {
            return;
        };
        let mut rows = updates(
            self.warning_context.retained_warning_features(),
            alert,
            live,
            &markers,
        );
        let tz = self.active_tz();
        let mut area =
            ui::alert_facts::statement_subject(alert).unwrap_or_else(|| alert.area.clone());
        if area.trim().is_empty() {
            area = "See bulletin for coverage".into();
        }
        let hidden = !self.filters.show_alerts
            || !self.filters.shows_alert_area(entry.kind)
            || !self.filters.alert_cats[alerts::category(&entry.event).index()];
        let message = notice
            .as_deref()
            .or(hidden.then_some("This alert is hidden on the map"));
        let action = if compact {
            rect.with_min_x(rect.right() - 111.)
                .with_max_y(rect.top() + 41.)
        } else {
            rect.with_min_y(rect.bottom() - 46.)
        };
        let mut top = rect.top() + 42.;
        let tiny = !compact && rect.height() < 390.;
        if !compact && !tiny {
            let issuer = alert
                .provenance
                .as_ref()
                .and_then(|p| p.issuer.as_deref())
                .unwrap_or(if live {
                    "Weather bulletin"
                } else {
                    "IEM archive"
                });
            let office = match alert.vtec.as_deref().and_then(Vtec::parse) {
                Some(v) => format!("{}  ·  #{:04}", issuer.to_uppercase(), v.etn),
                None => issuer.to_uppercase(),
            };
            top += lines(ui, rect.with_min_y(top + 10.), &office, 12., AMBER, 1) + 23.;
        }
        let short = !compact && rect.height() < 500.;
        let size = if compact {
            19.
        } else if tiny {
            24.
        } else if short {
            29.
        } else if alert.event.len() > 24 {
            32.
        } else {
            42.
        };
        top += lines(
            ui,
            rect.with_min_y(top),
            &alert.event,
            size,
            TYPE,
            if compact {
                1
            } else if short {
                2
            } else {
                3
            },
        );
        top += if compact { 1. } else { 9. };
        let detail = if compact {
            message.unwrap_or(&area)
        } else {
            &area
        };
        top += lines(
            ui,
            rect.with_min_y(top),
            detail,
            if compact { 12. } else { 14. },
            if compact && message.is_some() {
                AMBER
            } else {
                MUTED
            },
            if compact || tiny {
                1
            } else if short {
                2
            } else {
                3
            },
        );
        if !compact {
            if let Some(message) = message {
                top += lines(ui, rect.with_min_y(top + 6.), message, 13., AMBER, 2) + 6.;
            }
        }
        let mut range = rect.with_min_y(
            top + if compact {
                2.
            } else if tiny {
                8.
            } else {
                19.
            },
        );
        if !compact {
            range.max.y = action.top() - 14.;
        }
        let picked = timeline(ui, range, &rows, tz, compact, &entry.key);
        let read = button(
            ui,
            action,
            ph::FILE_TEXT,
            if compact { "Bulletin" } else { "Read bulletin" },
        );
        let current_marker = markers
            .iter()
            .find(|m| m.card.info.id == entry.id && Some(m.at) == alert.sent_at);
        match picked.map(|i| rows.swap_remove(i).target) {
            Some(Target::Replay(i)) => {
                self.open_warning_timeline_marker(&markers[i], &self.timeline_frame_statuses())
            }
            Some(Target::Previous(feature)) => {
                if let Some(card) = WarnCard::from_feature(feature) {
                    self.open_warning_card(card, false);
                }
            }
            Some(Target::Locate([lon, lat])) => {
                let zoom = self.views[self.active].camera.zoom.max(8.);
                self.center_lean_location(lon, lat, zoom);
            }
            _ if read => {
                if let Some(marker) = current_marker {
                    self.open_warning_card(marker.card.clone(), false);
                } else {
                    self.open_alert_popup(&entry.id);
                }
            }
            _ => {}
        }
    }
}

enum Target<'a> {
    Replay(usize),
    Previous(&'a GeoFeature),
    Locate([f64; 2]),
    None,
}
struct Update<'a> {
    at: Option<DateTime<Utc>>,
    label: &'static str,
    detail: String,
    current: bool,
    target: Target<'a>,
}

fn updates<'a>(
    retained: impl Iterator<Item = &'a GeoFeature>,
    a: &AlertInfo,
    live: bool,
    markers: &[warning_timeline::Marker],
) -> Vec<Update<'a>> {
    let mut rows = Vec::new();
    if live {
        let key = a.event_key();
        for f in retained {
            let Some(old) = f.alert.as_ref() else {
                continue;
            };
            if old.sent_at.is_some() && old.sent_at < a.sent_at && old.event_key() == key {
                rows.push(Update {
                    at: old.sent_at,
                    label: "Earlier bulletin",
                    detail: old.area.clone(),
                    current: false,
                    target: Target::Previous(f),
                });
            }
        }
        rows.sort_by_key(|r| r.at);
        rows.dedup_by_key(|r| r.at);
    } else {
        for (i, m) in markers.iter().enumerate() {
            if m.card.info.id == a.id && Some(m.at) != a.sent_at {
                rows.push(Update {
                    at: Some(m.at),
                    label: m.kind.label(),
                    detail: "Replay this update".into(),
                    current: false,
                    target: Target::Replay(i),
                });
            }
        }
    }
    let current = markers
        .iter()
        .find(|m| m.card.info.id == a.id && Some(m.at) == a.sent_at);
    let label = if let Some(m) = current {
        m.kind.label()
    } else {
        use wxdata::vtec::Action;
        match a.vtec.as_deref().and_then(Vtec::parse).map(|v| v.action) {
            Some(Action::Extended) => "Bulletin extended",
            Some(Action::Continued) => "Bulletin updated",
            _ => "Bulletin issued",
        }
    };
    rows.push(Update {
        at: a.sent_at,
        label,
        detail: if live {
            "Latest bulletin"
        } else {
            "At this scan"
        }
        .into(),
        current: true,
        target: Target::None,
    });
    if let Some(motion) = &a.motion {
        let position = motion
            .points
            .iter()
            .copied()
            .find(|[lon, lat]| (-180.0..=180.0).contains(lon) && (-90.0..=90.0).contains(lat));
        rows.push(Update {
            at: motion.observed_at,
            label: "Reported motion",
            detail: lean_warnings::motion_summary(a),
            current: false,
            target: Target::None,
        });
        if let Some([lon, lat]) = position {
            rows.push(Update {
                at: motion.observed_at,
                label: "Locate reported position",
                detail: format!("{lat:.3}°, {lon:.3}°"),
                current: false,
                target: Target::Locate([lon, lat]),
            });
        }
    }
    let timing = a.timing.as_ref();
    for (at, label) in [
        (timing.and_then(|t| t.onset), "Hazard starts"),
        (timing.map_or(a.expires, |t| t.expires), "Bulletin expires"),
        (timing.and_then(|t| t.ends), "Hazard ends"),
    ] {
        if at.is_some()
            && !rows
                .iter()
                .any(|r| r.at == at && matches!(r.target, Target::Replay(_)))
        {
            rows.push(Update {
                at,
                label,
                detail: String::new(),
                current: false,
                target: Target::None,
            });
        }
    }
    rows.sort_by_key(|r| r.at);
    rows
}

fn lines(ui: &Ui, rect: Rect, text: &str, size: f32, ink: Color32, limit: usize) -> f32 {
    let mut job = egui::text::LayoutJob::simple(
        text.into(),
        FontId::proportional(size),
        ink,
        rect.width().max(1.),
    );
    job.wrap.max_rows = limit;
    job.wrap.break_anywhere = limit == 1;
    if size >= 30. {
        job.sections[0].format.extra_letter_spacing = -1.2;
    }
    let text = ui.painter().layout_job(job);
    let height = text.size().y;
    ui.painter_at(rect).galley(rect.min, text, ink);
    height
}

fn button(ui: &Ui, r: Rect, icon: &str, label: &str) -> bool {
    let res = ui
        .interact(r, ui.id().with(label), Sense::click())
        .named(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        r,
        9,
        if res.hovered() || res.has_focus() {
            AMBER
        } else {
            Color32::from_rgb(255, 227, 188)
        },
    );
    ui.painter_at(r).text(
        r.center(),
        Align2::CENTER_CENTER,
        format!("{icon}  {label}"),
        FontId::proportional(14.),
        PAPER,
    );
    res.clicked()
}

fn picker(
    ui: &Ui,
    rect: Rect,
    entry: &Entry,
    entries: &[Entry],
    source: &str,
    compact: bool,
) -> Option<egui::InnerResponse<Option<String>>> {
    let mut r = rect.with_max_y(rect.top() + 39.);
    if compact {
        r.max.x -= 118.;
    }
    let res = ui
        .interact(r, ui.id().with("select alert"), Sense::click())
        .named("Select an alert in this view")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = res.hovered() || res.has_focus();
    ui.painter().rect_filled(
        r,
        9,
        if hot {
            HIGHLIGHT
        } else {
            Color32::from_white_alpha(10)
        },
    );
    let p = ui.painter_at(r);
    p.text(
        r.left_center() + vec2(16., 0.),
        Align2::CENTER_CENTER,
        ph::BROADCAST,
        FontId::proportional(17.),
        AMBER,
    );
    let label = format!(
        "{source}  ·  {} {}",
        entries.len(),
        if entries.len() == 1 {
            "ALERT"
        } else {
            "ALERTS"
        }
    );
    let label = if r.width() < 184. {
        format!("{source}  ·  {}", entries.len())
    } else {
        label
    };
    p.text(
        r.left_center() + vec2(33., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::monospace(11.),
        AMBER,
    );
    p.text(
        r.right_center() - vec2(15., 0.),
        Align2::CENTER_CENTER,
        ph::CARET_DOWN,
        FontId::proportional(15.),
        MUTED,
    );
    let width = rect.width().min(338.);
    let max = (ui.ctx().content_rect().bottom() - r.bottom() - 24.).clamp(66., 390.);
    egui::Popup::from_toggle_button_response(&res)
        .width(width)
        .gap(5.)
        .frame(
            egui::Frame::new()
                .fill(PAPER)
                .corner_radius(11)
                .stroke(Stroke::new(1., RULE))
                .inner_margin(6),
        )
        .show(|ui| {
            let mut pick = None;
            ui.set_width(width - 12.);
            egui::ScrollArea::vertical().max_height(max).show_rows(
                ui,
                54.,
                entries.len(),
                |ui, range| {
                    for row in &entries[range] {
                        let (r, hit) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::click());
                        let active = row.id == entry.id;
                        let hit = hit
                            .named_toggle(&format!("{} · {}", row.event, row.area), active)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if active || hit.hovered() || hit.has_focus() {
                            ui.painter().rect_filled(r, 7, HIGHLIGHT);
                        }
                        ui.painter()
                            .circle_filled(r.left_center() + vec2(13., 0.), 4., row.color);
                        let bounds = r.shrink2(vec2(6., 5.)).with_min_x(r.left() + 26.);
                        lines(ui, bounds, &row.event, 15., TYPE, 1);
                        lines(
                            ui,
                            bounds.with_min_y(bounds.top() + 22.),
                            &row.area,
                            12.,
                            MUTED,
                            1,
                        );
                        if hit.clicked() {
                            pick = Some(row.key.clone());
                            ui.close();
                        }
                    }
                },
            );
            pick
        })
}

fn timeline(
    ui: &mut Ui,
    r: Rect,
    rows: &[Update<'_>],
    tz: Option<Tz>,
    compact: bool,
    key: &str,
) -> Option<usize> {
    if !r.is_positive() {
        return None;
    }
    let layout = if compact {
        egui::Layout::left_to_right(Align::Center)
    } else {
        egui::Layout::top_down(Align::Min)
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
    child.shrink_clip_rect(r);
    child.spacing_mut().item_spacing = vec2(6., 0.);
    let mut click = None;
    let scroll = if compact {
        egui::ScrollArea::horizontal()
    } else {
        egui::ScrollArea::vertical()
    };
    scroll
        .id_salt(("dispatch updates", key))
        .min_scrolled_height(0.)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let height = (r.height() / rows.len().max(1) as f32).clamp(54., 80.);
            for (i, row) in rows.iter().enumerate() {
                let actionable = !matches!(row.target, Target::None);
                let size = if compact {
                    vec2(158., r.height().min(62.))
                } else {
                    vec2(ui.available_width(), height)
                };
                let (slot, hit) = ui.allocate_exact_size(
                    size,
                    if actionable {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if row.current {
                    let id = ui.id().with("show latest update");
                    let revision = (key.to_owned(), row.at, compact);
                    if ui.data(|d| d.get_temp(id)) != Some(revision.clone()) {
                        ui.data_mut(|d| d.insert_temp(id, revision));
                        hit.scroll_to_me_animation(
                            Some(Align::Center),
                            egui::style::ScrollAnimation::none(),
                        );
                    }
                }
                let hot = actionable && (hit.hovered() || hit.has_focus());
                let color = if row.current || hot { AMBER } else { TYPE };
                let p = ui.painter();
                if compact || hot || row.current {
                    p.rect_filled(
                        slot.shrink2(vec2(0., 1.)),
                        9,
                        if hot || row.current {
                            HIGHLIGHT
                        } else {
                            Color32::from_white_alpha(10)
                        },
                    );
                }
                let clock = row
                    .at
                    .map(|t| fmt_clock(t, tz, false))
                    .unwrap_or_else(|| "—".into());
                let title = if compact {
                    p.text(
                        slot.left_top() + vec2(10., 3.),
                        Align2::LEFT_TOP,
                        &clock,
                        FontId::monospace(11.),
                        color,
                    );
                    slot.shrink2(vec2(10., 0.)).with_min_y(slot.top() + 18.)
                } else {
                    let mid = slot.center().y;
                    let dot = pos2(slot.left() + 76., mid);
                    let y0 = if i == 0 { mid } else { slot.top() };
                    let y1 = if i + 1 == rows.len() {
                        mid
                    } else {
                        slot.bottom()
                    };
                    p.vline(dot.x, y0..=y1, Stroke::new(1., RULE));
                    if row.current {
                        p.circle_filled(
                            dot,
                            9.,
                            Color32::from_rgba_unmultiplied(255, 182, 118, 45),
                        );
                    }
                    p.circle(
                        dot,
                        4.5,
                        if row.current { AMBER } else { PAPER },
                        Stroke::new(1.5, if row.current { AMBER } else { RULE }),
                    );
                    let (time, zone) = clock.rsplit_once(' ').unwrap_or((&clock, ""));
                    p.text(
                        pos2(dot.x - 15., mid - if zone.is_empty() { 0. } else { 7. }),
                        Align2::RIGHT_CENTER,
                        time,
                        FontId::monospace(12.),
                        color,
                    );
                    p.text(
                        pos2(dot.x - 15., mid + 9.),
                        Align2::RIGHT_CENTER,
                        zone,
                        FontId::monospace(10.),
                        MUTED,
                    );
                    slot.with_min_x(dot.x + 18.)
                        .with_min_y(mid - if row.detail.is_empty() { 9. } else { 18. })
                        .with_max_x(slot.right() - 5.)
                };
                lines(
                    ui,
                    title,
                    row.label,
                    if compact { 12.5 } else { 14. },
                    color,
                    1,
                );
                if !row.detail.is_empty() && (!compact || slot.height() >= 48.) {
                    lines(
                        ui,
                        title.with_min_y(title.top() + if compact { 15. } else { 20. }),
                        &row.detail,
                        11.5,
                        MUTED,
                        1,
                    );
                }
                let when = row.at.map(|at| fmt_date_clock(at, tz)).unwrap_or_default();
                let name = format!("{} · {}  {}", row.label, when, row.detail);
                if actionable {
                    if hit
                        .named(&name)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        click = Some(i);
                    }
                } else {
                    hit.on_hover_text(name);
                }
            }
        });
    click
}

fn empty(
    ui: &Ui,
    rect: Rect,
    compact: bool,
    source: &str,
    notice: Option<&str>,
    status: Option<&str>,
) -> bool {
    let action = rect.with_min_y(rect.bottom() - 42.);
    let p = ui.painter();
    p.text(
        rect.min + vec2(0., 5.),
        Align2::LEFT_TOP,
        format!("{}  {source}  ·  WEATHER ALERTS", ph::BROADCAST),
        FontId::proportional(12.),
        AMBER,
    );
    let title = if notice.is_some() {
        "Alert status"
    } else {
        "No alerts in view"
    };
    let detail = notice
        .or(status)
        .unwrap_or("Move the map to check another area.");
    let top = rect.top() + if compact { 24. } else { 54. };
    let h = lines(
        ui,
        rect.with_min_y(top),
        title,
        if compact { 22. } else { 38. },
        TYPE,
        2,
    );
    let y = top + h + if compact { 2. } else { 16. };
    lines(
        ui,
        rect.with_min_y(y).with_max_y(action.top() - 2.),
        detail,
        if compact { 12. } else { 15. },
        MUTED,
        2,
    );
    if !compact && action.top() > y + 230. {
        let center = pos2(rect.center().x, (action.top() + y + 16.) * 0.5);
        for n in 1..=3 {
            p.circle_stroke(
                center,
                n as f32 * 25.,
                Stroke::new(1., Color32::from_white_alpha(40)),
            );
        }
        p.circle_filled(center, 24., HIGHLIGHT);
        p.text(
            center,
            Align2::CENTER_CENTER,
            ph::BROADCAST,
            FontId::proportional(25.),
            AMBER,
        );
        p.circle_filled(center + vec2(40., -30.), 3., AMBER);
        p.circle_filled(center + vec2(-60., 45.), 3., RULE);
    }
    button(
        ui,
        action,
        ph::CLOCK_COUNTER_CLOCKWISE,
        "Past hour of warnings",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert() -> GeoFeature {
        alerts::parse_alerts(r#"{
          "type":"FeatureCollection","features":[{"type":"Feature",
            "geometry":{"type":"Polygon","coordinates":[[[-98,35],[-97,35],[-97,36],[-98,35]]]},
            "properties":{"id":"second","event":"Tornado Warning",
            "sent":"2013-05-20T20:23:00Z","expires":"2013-05-20T20:45:00Z",
            "parameters":{"VTEC":["/O.CON.KOUN.TO.W.0026.000000T0000Z-130520T2045Z/"],
              "eventMotionDescription":["2013-05-20T20:20:00Z...storm...254DEG...18KT...3530,9745"]}}
          }]}
        "#).unwrap().remove(0)
    }

    #[test]
    fn dispatch_groups_live_revisions_and_rejects_other_events() {
        let latest = alert();
        let info = latest.alert.as_ref().unwrap();
        let mut previous = latest.clone();
        let old = previous.alert.as_mut().unwrap();
        old.id = "first".into();
        old.vtec = Some("/O.NEW.KOUN.TO.W.0026.130520T2001Z-130520T2045Z/".into());
        old.sent_at = Some("2013-05-20T20:01:00Z".parse().unwrap());
        let mut other = previous.clone();
        other.alert.as_mut().unwrap().vtec = None;
        let revisions = [previous.clone(), previous, other, latest.clone()];
        let rows = updates(revisions.iter(), info, true, &[]);
        assert_eq!(rows.iter().filter(|row| row.current).count(), 1);
        assert_eq!(
            rows.iter()
                .filter(|r| matches!(r.target, Target::Previous(_)))
                .count(),
            1
        );
        assert!(rows.windows(2).all(|pair| pair[0].at <= pair[1].at));
        assert!(rows
            .iter()
            .any(|r| matches!(r.target, Target::Locate(p) if p == [-97.45,35.3])));
        let archived = updates(revisions.iter(), info, false, &[]);
        assert!(!archived
            .iter()
            .any(|r| matches!(r.target, Target::Previous(_))));
    }

    #[test]
    fn dispatch_replay_uses_the_painted_revision_and_deduplicates_expiry() {
        use wxdata::archive_warnings::WarningEventKind;
        let feature = alert();
        let info = feature.alert.as_ref().unwrap();
        let marker = |at, kind| warning_timeline::Marker {
            at,
            kind,
            color: AMBER,
            card: WarnCard::from_feature(&feature).unwrap(),
        };
        let markers = [
            marker(info.sent_at.unwrap(), WarningEventKind::Revised),
            marker(info.expires.unwrap(), WarningEventKind::Ended),
        ];
        let rows = updates(std::iter::empty(), info, false, &markers);
        let selected = rows.iter().find(|r| r.current).unwrap();
        assert_eq!(selected.label, "Warning revised");
        assert_eq!(rows.iter().filter(|r| r.at == info.expires).count(), 1);
        assert!(matches!(rows.last().unwrap().target, Target::Replay(1)));
    }
}
