use super::*;
use crate::ui::warning_window::{
    history::{self, Row, View},
    WarnCard,
};
use wxdata::archive_warnings::WarningEventKind;

type Span = (DateTime<Utc>, DateTime<Utc>);

pub(super) struct History {
    event: String,
    live: bool,
    replay: Replay,
    cache: Option<(CacheKey, Arc<[Row]>, bool)>,
}

#[derive(PartialEq)]
struct CacheKey {
    span: Span,
    windows: u64,
    feed: u64,
    reports: u64,
    live: bool,
    last_detection: Option<DateTime<Utc>>,
}

impl History {
    fn matches(&self, card: &WarnCard, live: bool) -> bool {
        self.live == live && self.event == card.info.event_key()
    }
}

impl HookEchoApp {
    pub(in crate::app) fn history_open(&self) -> bool {
        self.warning_context
            .history
            .as_ref()
            .is_some_and(|history| {
                self.selected_context_card()
                    .is_some_and(|(card, live, _)| history.matches(card, live))
            })
    }

    pub(in crate::app) fn toggle_history(&mut self) {
        self.warning_context.history = if self.history_open() {
            None
        } else {
            self.selected_context_card().map(|(card, live, _)| History {
                event: card.info.event_key(),
                live,
                replay: Replay::default(),
                cache: None,
            })
        };
    }

    pub(in crate::app) fn history_span(&self) -> Option<Span> {
        let (card, live, _) = self.selected_context_card()?;
        // A bulletin may stay open as the user scrubs. The history clock
        // follows the actual painted scan, even for a live-origin bulletin.
        let at = match self.archive_warning_frame() {
            DisplayedOverlayFrame::Scan(seconds) => DateTime::from_timestamp(seconds, 0)?,
            DisplayedOverlayFrame::Live if live => return self.warning_activity_span(),
            DisplayedOverlayFrame::Live => card.archived_at()?,
            DisplayedOverlayFrame::WaitingForScan => return None,
        };
        Some((at - chrono::Duration::hours(1), at))
    }

    pub(in crate::app) fn replay_warning_event(&mut self, ctx: &egui::Context, at: DateTime<Utc>) {
        let Some(mut history) = self.warning_context.history.take() else {
            return;
        };
        history.replay = Replay {
            at: Some(at),
            ..Default::default()
        };
        self.start_report_search(ctx, &mut history.replay);
        self.warning_context.history = Some(history);
    }

    pub(super) fn storm_history(
        &mut self,
        ctx: &egui::Context,
        card: &WarnCard,
        live: bool,
        out: &mut ui::warning_window::BulletinContext,
    ) {
        let Some(mut history) = self.warning_context.history.take() else {
            return;
        };
        if !history.matches(card, live) || !history::supported(card) {
            return;
        }
        self.finish_report_search(&mut history.replay);
        let span = self.history_span();
        let live = live && self.archive_warning_frame() == DisplayedOverlayFrame::Live;
        let health = self.request_health(RequestLane::Feed(if live {
            "Storm reports"
        } else {
            "Archived storm reports"
        }));
        let mut reports_unavailable = true;
        if let Some(span) = span {
            if live {
                ctx.request_repaint_after(Duration::from_secs(
                    60 - Utc::now().timestamp().rem_euclid(60) as u64,
                ));
            }
            let key = CacheKey {
                span,
                windows: self.warning_timeline.generation,
                feed: self.overlay_gen,
                reports: health.successes,
                live,
                last_detection: self.warning_context.detections.back().map(|d| d.1),
            };
            let reports = if live {
                reports_unavailable = health.last_update_failed()
                    || health
                        .last_success
                        .is_none_or(|age| age > health.freshness_window);
                &self.storm_reports[..]
            } else {
                let bucket = self.arch_lsr.peek(&span.1.timestamp().div_euclid(1800));
                reports_unavailable = bucket.is_none();
                bucket.map_or(&[][..], Vec::as_slice)
            };
            if history.cache.as_ref().is_none_or(|(k, _, _)| k != &key) {
                let (rows, gaps) = self.history_rows(card, &history.event, live, span, reports);
                history.cache = Some((key, rows.into(), gaps));
            }
        } else {
            history.cache = None;
        }
        let (rows, gaps) = history
            .cache
            .as_ref()
            .map(|(_, rows, gaps)| (rows.clone(), *gaps))
            .unwrap_or_default();
        let replay = &history.replay;
        out.history = Some(View {
            end: span.map(|(_, end)| end),
            live,
            rows,
            gaps,
            reports_unavailable,
            status: replay.status.clone(),
            busy: replay.pending.is_some() || replay.paint.is_some(),
        });
        self.warning_context.history = Some(history);
    }

    fn history_rows(
        &self,
        card: &WarnCard,
        event: &str,
        live: bool,
        (start, end): Span,
        reports: &[StormReport],
    ) -> (Vec<Row>, bool) {
        let mut gaps = false;
        let mut notices = BTreeMap::new();
        for (slot, _, until) in warning_timeline::activity_windows((start, end)) {
            let Some(window) = self.arch_warning_windows.peek(&slot) else {
                gaps = true;
                continue;
            };
            gaps |= window.covered_until() < until;
            for change in window.events() {
                let Some(info) = change.feature.alert.as_ref() else {
                    continue;
                };
                if change.at < start || change.at > end || info.id != event {
                    continue;
                }
                let label = change.kind.label();
                let terminal = matches!(
                    change.kind,
                    WarningEventKind::Expired
                        | WarningEventKind::Ended
                        | WarningEventKind::Upgraded
                        | WarningEventKind::Cancelled
                );
                let row = Row {
                    at: change.at,
                    label,
                    detail: if terminal { String::new() } else { tags(info) },
                    observation: false,
                };
                // IEM can mark the old polygon as ended exactly when a new
                // polygon takes over. Keep the explicit update at that instant.
                if change.kind == WarningEventKind::Ended {
                    notices.entry(change.at).or_insert(row);
                } else {
                    notices.insert(change.at, row);
                }
            }
        }
        let previous = self
            .warning_context
            .previous
            .iter()
            .filter_map(|parts| parts.first()?.alert.as_ref())
            .filter(|_| live);
        for info in previous.chain(std::iter::once(&card.info)) {
            let Some(at) = info.sent_at.filter(|at| *at >= start && *at <= end) else {
                continue;
            };
            if info.event_key() != event {
                continue;
            }
            let detail = tags(info);
            let label = match info
                .vtec
                .as_deref()
                .and_then(wxdata::vtec::Vtec::parse)
                .map(|v| v.action)
            {
                Some(wxdata::vtec::Action::New) => "Warning issued",
                Some(wxdata::vtec::Action::Extended) => "Warning extended",
                _ => "Warning bulletin",
            };
            let entry = notices.entry(at).or_insert_with(|| Row {
                at,
                label,
                detail: String::new(),
                observation: false,
            });
            if !detail.is_empty() {
                entry.detail = detail;
            }
        }
        let mut rows = notices.into_values().collect::<Vec<_>>();
        for (key, at, site) in &self.warning_context.detections {
            if key == event && *at >= start && *at <= end {
                rows.push(Row {
                    at: *at,
                    label: "Radar debris signature",
                    detail: site.clone(),
                    observation: true,
                });
            }
        }
        let mut seen = BTreeSet::new();
        for report in reports {
            let Some(at) = report.valid_time else {
                continue;
            };
            if !eligible_report(report, &card.info.event, start, end, live)
                || !self.warning_at_point(event, at, report.lon, report.lat, live)
                || !seen.insert((
                    at,
                    report.kind.label(),
                    report.lon.to_bits(),
                    report.lat.to_bits(),
                ))
            {
                continue;
            }
            let label = match report.kind {
                ReportKind::Tornado => "Tornado report",
                ReportKind::Hail => "Hail report",
                ReportKind::Wind => "Wind report",
                ReportKind::Flood => "Flood report",
                ReportKind::Other => continue,
            };
            let detail = [
                report.location.as_str(),
                report.magnitude.as_str(),
                report.source.as_deref().unwrap_or(""),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            rows.push(Row {
                at,
                label,
                detail,
                observation: true,
            });
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.at));
        (rows, gaps)
    }

    pub(super) fn warning_at_point(
        &self,
        event: &str,
        at: DateTime<Utc>,
        lon: f64,
        lat: f64,
        live: bool,
    ) -> bool {
        if let Some(inside) = self
            .arch_warning_windows
            .peek(&archive_warnings::window_start(at.timestamp()))
            .and_then(|window| window.event_contains_at(event, at, lon, lat))
        {
            return inside;
        }
        if !live {
            return false;
        }
        let candidates = self
            .warning_context
            .retained_warning_features()
            .chain(&self.alert_features)
            .filter_map(|feature| Some((feature, feature.alert.as_ref()?)))
            .filter(|(_, info)| {
                info.sent_at.is_some_and(|issued| issued <= at) && info.event_key() == event
            });
        let latest = candidates
            .clone()
            .filter_map(|(_, info)| info.sent_at)
            .max();
        candidates.into_iter().any(|(feature, info)| {
            info.sent_at == latest
                && info.expires.is_some_and(|until| at < until)
                && feature.contains(lon, lat)
        })
    }
}

fn tags(info: &AlertInfo) -> String {
    [
        info.tornado_detection.as_deref(),
        info.damage_threat.as_deref(),
        info.max_wind.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

fn eligible_report(
    report: &StormReport,
    warning: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    live: bool,
) -> bool {
    if !report.valid_time.is_some_and(|at| start <= at && at <= end)
        || report.issued_at.is_some_and(|issued| issued > end)
        || !live && !report.known_at(end)
    {
        return false;
    }
    match report.kind {
        ReportKind::Flood => warning == "Flash Flood Warning",
        ReportKind::Wind | ReportKind::Hail | ReportKind::Tornado => {
            matches!(warning, "Severe Thunderstorm Warning" | "Tornado Warning")
        }
        ReportKind::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_history_never_uses_a_future_report_or_a_different_hazard() {
        let end = "2026-05-31T02:50:00Z".parse::<DateTime<Utc>>().unwrap();
        let start = end - chrono::Duration::hours(1);
        let mut report = StormReport {
            kind: ReportKind::Wind,
            lat: 35.,
            lon: -97.,
            valid_time: Some(start),
            issued_at: Some(end),
            product_id: None,
            source: None,
            wfo: None,
            qualifier: None,
            time: String::new(),
            magnitude: String::new(),
            location: String::new(),
            county: String::new(),
            state: String::new(),
            comments: String::new(),
        };
        let matches = |report: &StormReport| {
            eligible_report(report, "Severe Thunderstorm Warning", start, end, false)
        };
        assert!(matches(&report));
        report.kind = ReportKind::Flood;
        assert!(!matches(&report));
        assert!(eligible_report(
            &report,
            "Flash Flood Warning",
            start,
            end,
            false
        ));
        report.kind = ReportKind::Tornado;
        report.issued_at = Some(end + chrono::Duration::seconds(1));
        assert!(!matches(&report));
        report.issued_at = None;
        assert!(!matches(&report));
        report.valid_time = Some(start - chrono::Duration::seconds(1));
        assert!(!eligible_report(
            &report,
            "Tornado Warning",
            start,
            end,
            true
        ));
        report.valid_time = Some(end + chrono::Duration::seconds(1));
        assert!(!eligible_report(
            &report,
            "Tornado Warning",
            start,
            end,
            true
        ));
    }
}
