use super::*;
use crate::timeline::{FrameStatus, Timeline};
use crate::ui::a11y::Named as _;
use wxdata::archive_warnings::{self, WarningEvent, WarningEventKind, WarningWindow};

type Bounds = (f64, f64, f64, f64);
type Span = (DateTime<Utc>, DateTime<Utc>);

pub(super) struct Marker {
    pub at: DateTime<Utc>,
    pub kind: WarningEventKind,
    pub color: egui::Color32,
    pub card: ui::warning_window::WarnCard,
}

#[derive(Default)]
pub(super) struct WarningTimeline {
    pub(super) generation: u64,
    visible: bool,
    cached: Option<(CacheKey, Arc<[Marker]>)>,
    seek: Option<MarkerSeek>,
    pub(super) show_activity: bool,
    activity: Option<((Span, Bounds, u64), Arc<ui::warning_window::WarningActivity>)>,
}

struct MarkerSeek {
    pane: usize,
    site: String,
    date: NaiveDate,
    moment: Moment,
    cut_playback: bool,
    frame: String,
    at: DateTime<Utc>,
    remaining: u8,
}

impl MarkerSeek {
    fn is_current(&self, active: usize, view: &MapView) -> bool {
        self.pane == active && view.site.as_deref() == Some(self.site.as_str())
            && view.timeline.date == self.date && view.moment == self.moment
            && view.timeline.cut_playback == self.cut_playback && !view.timeline.following && !view.timeline.playing
            && view.timeline.current().is_some_and(|frame| frame.name() == self.frame)
    }
}

#[derive(PartialEq)]
struct CacheKey {
    span: Span,
    bounds: Bounds,
    categories: [bool; 6],
    optional_events: Vec<String>,
    generation: u64,
}

impl HookEchoApp {
    pub(super) fn warning_activity_span(&self) -> Option<Span> {
        let end = match self.archive_warning_frame() {
            DisplayedOverlayFrame::Live => {
                let minute = Utc::now().timestamp().div_euclid(60) * 60;
                DateTime::from_timestamp(minute, 0)?
            }
            DisplayedOverlayFrame::Scan(scan) => DateTime::from_timestamp(scan, 0)?,
            DisplayedOverlayFrame::WaitingForScan => return None,
        };
        Some((end - chrono::Duration::hours(1), end))
    }

    pub(super) fn missing_warning_activity_windows(&self) -> Vec<i64> {
        let directory = self.warning_timeline.show_activity
            && matches!(self.warning_popup, Some(ui::warning_window::AlertMargin::Directory { .. }));
        if !directory && !self.history_open() { return Vec::new(); }
        let span = if directory { self.warning_activity_span() } else { self.history_span() };
        let Some(span) = span else { return Vec::new(); };
        let mut missing = activity_windows(span).filter_map(|(start, _, end)| {
            self.arch_warning_windows.peek(&start).is_none_or(|window| window.covered_until() < end).then_some(start)
        }).collect::<Vec<_>>();
        missing.reverse();
        missing
    }

    pub(super) fn warning_activity(&mut self, ctx: &egui::Context) -> Option<Arc<ui::warning_window::WarningActivity>> {
        if !self.warning_timeline.show_activity { return None; }
        if self.archive_warning_frame() == DisplayedOverlayFrame::Live {
            ctx.request_repaint_after(Duration::from_secs(60 - Utc::now().timestamp().rem_euclid(60) as u64));
        }
        let span = self.warning_activity_span();
        let key = (span.unwrap_or_default(), self.view_bounds(), self.warning_timeline.generation);
        if self.warning_timeline.activity.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let mut activity = ui::warning_window::WarningActivity::default();
            if let Some(span) = span {
                activity.span = Some(span);
                let mut windows = Vec::new();
                for (start, first, last) in activity_windows(span) {
                    let covered = if let Some(window) = self.arch_warning_windows.peek(&start) {
                        windows.push(window);
                        window.covered_until().max(first)
                    } else { first };
                    if covered < last {
                        activity.gaps.push((covered, last));
                    }
                }
                let marker_key = CacheKey { span, bounds: key.1, generation: key.2, categories: [true; 6], optional_events: Vec::new() };
                let events = windows.into_iter().flat_map(WarningWindow::events).filter(|event| {
                    event.at < span.1 && event.feature.alert.as_ref().is_some_and(|alert|
                        matches!(alert.event.as_str(), "Tornado Warning" | "Severe Thunderstorm Warning" | "Flash Flood Warning"))
                });
                activity.events = collect_markers(&marker_key, events).into_iter()
                    .map(|marker| (marker.at, marker.kind, marker.card)).collect();
            }
            self.warning_timeline.activity = Some((key, Arc::new(activity)));
        }
        self.warning_timeline.activity.as_ref().map(|(_, activity)| activity.clone())
    }

    fn warning_timeline_span(&self) -> Option<Span> {
        let view = self.views.get(self.active)?;
        if !view.show_radar || !self.filters.show_alerts || !self.filters.alert_areas[0]
            || DisplayedOverlayFrame::live_warning_head(view)
        {
            return None;
        }
        let (first, last) = view.timeline.loop_bounds()?;
        view.timeline.frames.get(first)?.date_time().zip(view.timeline.frames.get(last)?.date_time())
    }

    pub(super) fn missing_warning_timeline_windows(&mut self) -> Vec<i64> {
        // This sync runs before chrome, so use the transport's visibility from the last draw.
        if !std::mem::take(&mut self.warning_timeline.visible) || self.gesture_live { return Vec::new(); }
        let Some((first, last)) = self.warning_timeline_span() else { return Vec::new(); };
        let Some(selected) = self.views[self.active].timeline.selected_time() else { return Vec::new(); };
        nearby_windows((first, last), selected).into_iter()
            // The complete historical windows can be prefetched. The current one is refreshed
            // by the painted-scan path as newer observations arrive.
            .filter(|start| *start < archive_warnings::window_start(Utc::now().timestamp())
                && !self.arch_warning_windows.contains(start))
            .collect()
    }

    pub(super) fn warning_timeline_markers(&mut self) -> Arc<[Marker]> {
        self.warning_timeline.visible = true;
        let Some(span) = self.warning_timeline_span() else { return Arc::from([]); };
        let bounds = self.view_bounds();
        let generation = self.warning_timeline.generation;
        if let Some((key, markers)) = &self.warning_timeline.cached {
            if key.span == span && (self.gesture_live || key.bounds == bounds) && key.generation == generation
                && key.categories == self.filters.alert_cats && key.optional_events == self.settings.optional_alert_events
            {
                return markers.clone();
            }
        }
        let key = CacheKey { span, bounds, generation, categories: self.filters.alert_cats,
            optional_events: self.settings.optional_alert_events.clone() };
        let events = self.arch_warning_windows.iter().map(|(_, window)| window).flat_map(WarningWindow::events);
        let markers: Arc<[Marker]> = collect_markers(&key, events).into();
        self.warning_timeline.cached = Some((key, markers.clone()));
        markers
    }

    pub(super) fn open_warning_timeline_marker(&mut self, marker: &Marker, statuses: &[FrameStatus]) {
        self.warning_timeline.seek = None;
        let view = &self.views[self.active];
        let timeline = &view.timeline;
        let Some(index) = first_seek_index(timeline, marker.at, statuses, None, |frame| self.marker_observation(view, frame)) else {
            self.toast(ToastKind::Info, "No radar scan available after this warning change");
            return;
        };
        let Some(site) = view.site.clone() else { return; };
        self.warning_timeline.seek = Some(MarkerSeek {
            pane: self.active, site, date: timeline.date, moment: view.moment,
            cut_playback: timeline.cut_playback, frame: timeline.frames[index].name().to_owned(),
            at: marker.at, remaining: 3,
        });
        select_marker_frame(&mut self.views[self.active].timeline, index);
        self.open_warning_card(marker.card.clone(), false);
    }

    fn marker_observation(&self, view: &MapView, frame: &Identifier) -> Option<DateTime<Utc>> {
        let scan = self.scan_cache.peek(frame.name());
        view.archive_marker_observation(frame.name(), scan.map(Arc::as_ref))
    }

    pub(super) fn sync_warning_timeline_seek(&mut self) {
        let Some(mut seek) = self.warning_timeline.seek.take() else { return; };
        let view = &self.views[self.active];
        if !seek.is_current(self.active, view) { return; }
        let timeline = &view.timeline;
        let Some(current) = timeline.current() else { return; };
        if view.displays_frame(current) {
            if self.marker_observation(view, current).is_none_or(|time| time >= seek.at) { return; }
        } else if view.failed_frame.as_deref() != Some(seek.frame.as_str()) {
            self.warning_timeline.seek = Some(seek);
            return;
        }
        if seek.remaining > 0 {
            let statuses = self.timeline_frame_statuses();
            if let Some(next) = first_seek_index(timeline, seek.at, &statuses, Some(timeline.playhead),
                |frame| self.marker_observation(view, frame))
            {
                seek.remaining -= 1;
                seek.frame = timeline.frames[next].name().to_owned();
                self.warning_timeline.seek = Some(seek);
                select_marker_frame(&mut self.views[self.active].timeline, next);
                return;
            }
        }
        self.toast(ToastKind::Info, "No usable radar scan found after this warning change");
    }
}

pub(super) fn activity_windows((start, end): Span) -> impl Iterator<Item = (i64, DateTime<Utc>, DateTime<Utc>)> {
    let first = archive_warnings::window_start(start.timestamp());
    (first..end.timestamp()).step_by(30 * 60).filter_map(move |slot| {
        let from = DateTime::from_timestamp(slot, 0)?;
        let until = from + chrono::Duration::minutes(30);
        Some((slot, start.max(from), end.min(until)))
    })
}

fn nearby_windows(span: Span, selected: DateTime<Utc>) -> Vec<i64> {
    let first = archive_warnings::window_start(span.0.timestamp());
    let last = archive_warnings::window_start(span.1.timestamp());
    let center = archive_warnings::window_start(selected.clamp(span.0, span.1).timestamp());
    // shortcut: prefetch the five closest half-hour windows, revisit farther windows when the playhead moves.
    [0, -1800, 1800, -3600, 3600].into_iter().map(|delta| center + delta)
        .filter(|time| (first..=last).contains(time)).collect()
}

fn collect_markers<'a>(key: &CacheKey, events: impl Iterator<Item = WarningEvent<'a>>) -> Vec<Marker> {
    let mut seen = std::collections::HashMap::new();
    let mut markers: Vec<Marker> = Vec::new();
    let (vx0, vy0, vx1, vy1) = key.bounds;
    for event in events {
        let Some(alert) = &event.feature.alert else { continue; };
        if event.at < key.span.0 || event.at > key.span.1
            || !key.categories[alerts::category(&alert.event).index()]
            || !alerts::event_enabled(&alert.event, &key.optional_events)
            || !event.feature.bbox().is_some_and(|(x0, y0, x1, y1)|
                y1 >= vy0 && y0 <= vy1 && overlay::longitude_ranges_overlap(x0, x1, vx0, vx1))
        {
            continue;
        }
        let dedup_key = (&alert.id, event.at, event.kind);
        if let Some(&index) = seen.get(&dedup_key) {
            let marker: &mut Marker = &mut markers[index];
            marker.card.set_archive_event(&event);
        } else if let Some(mut card) = ui::warning_window::WarnCard::from_feature(event.feature) {
            card.set_archive_event(&event);
            seen.insert(dedup_key, markers.len());
            let [r, g, b, a] = event.feature.stroke;
            markers.push(Marker { at: event.at, kind: event.kind, color: egui::Color32::from_rgba_unmultiplied(r, g, b, a), card });
        }
    }
    markers.retain(|marker| marker.kind != WarningEventKind::Ended
        || ![WarningEventKind::Revised, WarningEventKind::Escalated, WarningEventKind::Upgraded, WarningEventKind::Cancelled, WarningEventKind::Expired].iter()
            .any(|kind| seen.contains_key(&(&marker.card.info.id, marker.at, *kind))));
    markers.sort_unstable_by(|a, b| a.at.cmp(&b.at).then(a.kind.cmp(&b.kind)).then(a.card.info.id.cmp(&b.card.info.id)));
    markers
}

fn first_seek_index(
    timeline: &Timeline, at: DateTime<Utc>, statuses: &[FrameStatus], after: Option<usize>,
    observation: impl Fn(&Identifier) -> Option<DateTime<Utc>>,
) -> Option<usize> {
    let (first, last) = timeline.loop_bounds()?;
    let first = first.max(after.map_or(0, |index| index + 1));
    (first..=last).find(|&index| {
        let frame = &timeline.frames[index];
        !frame.name().ends_with("_LIVE")
            && !matches!(statuses.get(index), Some(FrameStatus::Unavailable | FrameStatus::Skipped))
            && observation(frame).or_else(|| frame.date_time()).is_some_and(|time| time >= at)
    })
}

fn select_marker_frame(timeline: &mut Timeline, index: usize) {
    let replay = timeline.replay;
    timeline.scrub_to(index, 0.0);
    timeline.replay = replay;
    timeline.following = false;
}

pub(super) fn draw_markers(
    ui: &mut egui::Ui, painter: &egui::Painter, lane: egui::Rect, markers: &[Marker],
    x_at_time: impl Fn(DateTime<Utc>) -> Option<f32>, tz: Option<wxdata::tz::Tz>,
) -> Option<usize> {
    let button_width: f32 = if crate::app::chrome::compact(ui.ctx()) { 44.0 } else { 25.0 };
    let half_width = (button_width * 0.5).min(lane.width() * 0.5);
    let points: Vec<_> = markers.iter().enumerate().filter_map(|(index, marker)| {
        let tick = x_at_time(marker.at)?;
        Some((index, tick, tick.clamp(lane.left() + half_width, lane.right() - half_width)))
    }).collect();
    let marker_label = |marker: &Marker| format!("{} · {} · {}", marker.kind.label(),
        marker.card.info.event, crate::timefmt::fmt_date_clock(marker.at, tz));
    let mut start = 0;
    let mut selected = None;
    while start < points.len() {
        let (index, _, x) = points[start];
        let end = start + 1 + points[start + 1..].partition_point(|&(_, _, other)| other < x + button_width);
        for &(index, tick, _) in &points[start..end] {
            painter.line_segment([egui::pos2(tick, lane.bottom() - 4.0), egui::pos2(tick, lane.bottom() + 2.0)],
                egui::Stroke::new(1.1, markers[index].color));
        }
        let marker = &markers[index];
        let center = egui::pos2(x, lane.center().y - 1.0);
        let rect = egui::Rect::from_center_size(center, egui::vec2(button_width, lane.height())).intersect(lane);
        let group_count = end - start;
        let label = if group_count == 1 { marker_label(marker) } else { format!("{group_count} warning changes") };
        let response = ui.interact(rect, ui.id().with(("warning-timeline", marker.at, &marker.card.info.id, marker.kind)), egui::Sense::click())
            .named(&label).on_hover_text(&label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect.shrink(2.0), 5.0, ui.visuals().widgets.hovered.bg_fill);
        }
        if group_count > 1 {
            painter.text(center, egui::Align2::CENTER_CENTER, group_count,
                egui::FontId::proportional(12.0), marker.color);
            egui::Popup::menu(&response).show(|ui| {
                for &(index, _, _) in &points[start..end] {
                    if ui.button(marker_label(&markers[index])).clicked() {
                        selected = Some(index);
                        ui.close();
                    }
                }
            });
        } else {
            let size = 4.5;
            painter.add(egui::Shape::convex_polygon(vec![center + egui::vec2(0.0, -size),
                center + egui::vec2(size, 0.0), center + egui::vec2(0.0, size), center + egui::vec2(-size, 0.0)],
                marker.color, egui::Stroke::new(1.0, egui::Color32::BLACK)));
            if response.clicked() { selected = Some(index); }
        }
        start = end;
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_hour_activity_partitions_partial_windows_without_looking_ahead() {
        let start = "2026-12-05T22:14:23Z".parse::<DateTime<Utc>>().unwrap();
        let end = start + chrono::Duration::hours(1);
        let intervals = activity_windows((start, end)).collect::<Vec<_>>();
        assert_eq!(intervals.len(), 3);
        assert_eq!(intervals.first().unwrap().1, start);
        assert_eq!(intervals.last().unwrap().2, end);
        assert!(intervals.windows(2).all(|pair| pair[0].2 == pair[1].1));
    }

    #[test]
    fn warning_marker_seek_skips_missing_scans_without_leaving_the_replay_span() {
        let mut timeline = Timeline::default();
        timeline.frames = ["20130520_201229", "20130520_201643", "20130520_202058", "20130520_202511"]
            .into_iter().map(|time| Identifier::new(format!("KTLX{time}_V06"))).collect();
        timeline.following = false;
        timeline.replay = Some((0, 2));
        let statuses = [FrameStatus::Ready, FrameStatus::Unavailable, FrameStatus::Unloaded, FrameStatus::Ready];
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        assert_eq!(first_seek_index(&timeline, at("2013-05-20T20:15:00Z"), &statuses, None, |_| None), Some(2));
        assert_eq!(first_seek_index(&timeline, at("2013-05-20T20:22:00Z"), &statuses, None, |_| None), None);
    }

    #[test]
    fn marker_prefers_a_known_observation_and_moves_past_the_failed_candidate() {
        let mut timeline = Timeline::default();
        timeline.frames = ["20130520_201229", "20130520_201643", "20130520_202058"]
            .into_iter().map(|time| Identifier::new(format!("KTLX{time}_V06"))).collect();
        timeline.following = false;
        let at = "2013-05-20T20:13:00Z".parse().unwrap();
        let observation = |frame: &Identifier| frame.name().contains("_201229_")
            .then(|| "2013-05-20T20:13:05Z".parse().unwrap());
        let mut statuses = [FrameStatus::Ready, FrameStatus::Unloaded, FrameStatus::Ready];
        let choose = |statuses: &[FrameStatus], after| first_seek_index(&timeline, at, statuses, after, observation);
        assert_eq!(choose(&statuses, None), Some(0), "known acquisition is later than the file's start");
        assert_eq!(choose(&statuses, Some(0)), Some(1));
        statuses[1] = FrameStatus::Unavailable;
        assert_eq!(choose(&statuses, Some(1)), Some(2), "a failed fetch advances within the original range");
    }

    #[test]
    fn marker_prefetch_is_bounded_around_the_selected_window() {
        let at = |unix| DateTime::from_timestamp(unix, 0).unwrap();
        assert_eq!(nearby_windows((at(0), at(24_000)), at(9001)), [9000, 7200, 10800, 5400, 12600]);
        assert_eq!(nearby_windows((at(3601), at(5000)), at(4000)), [3600]);
    }

    #[test]
    fn timeline_dedupes_visible_parts_and_prefers_an_explicit_cancellation() {
        let feature = |west| {
            let json = serde_json::json!({"type":"Feature", "properties":{
                "id":"warning", "event":"Tornado Warning", "areaDesc":"Test"
            }, "geometry":{"type":"Polygon", "coordinates":[[[west,35.0], [west+1.0,35.0],
                [west+1.0,36.0], [west,35.0]]]}}).to_string();
            wxdata::alerts::parse_alerts(&json).unwrap().remove(0)
        };
        let offscreen = feature(-107.0);
        let visible = feature(-97.0);
        let second_part = feature(-96.5);
        let at = DateTime::from_timestamp(3600, 0).unwrap();
        let event = |kind, feature| WarningEvent { at, kind, feature, product_id: None };
        let key = CacheKey { span: (at, at), bounds: (-98.0, 34.0, -95.0, 37.0),
            categories: [true; 6], optional_events: Vec::new(), generation: 0 };
        let markers = collect_markers(&key, [event(WarningEventKind::Ended, &visible),
            event(WarningEventKind::Cancelled, &offscreen), event(WarningEventKind::Cancelled, &visible),
            event(WarningEventKind::Cancelled, &second_part)].into_iter());
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].kind, WarningEventKind::Cancelled);
        assert_eq!(markers[0].card.info.event, "Tornado Warning");
    }
}
