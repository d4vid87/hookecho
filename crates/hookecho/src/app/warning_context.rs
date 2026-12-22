use super::*;
use crate::ui::a11y::Named as _;
use i_overlay::{core::{fill_rule::FillRule, overlay_rule::OverlayRule}, float::single::SingleFloatOverlay};
use std::{collections::{BTreeMap, BTreeSet, VecDeque}, sync::mpsc};
use wxdata::{archive_warnings, overlay::AlertInfo, spc::{ReportKind, StormReport}};

mod watch;
mod history;

type Shape = Vec<Vec<[f64; 2]>>;

#[derive(Default)]
pub(super) struct WarningContext {
    previous: VecDeque<Vec<GeoFeature>>,
    selected_point: Option<(String, [f64; 2])>,
    changes: Option<RevisionChanges>,
    counties: CountyLookup,
    watch: Option<watch::Lookup>,
    history: Option<history::History>,
    detections: VecDeque<(String, DateTime<Utc>, String)>,
    report: Option<ReportDetail>,
    impact: Option<warning_impact::ImpactRequest>,
    impact_coverage: Option<ImpactCoverage>,
    impact_focus: Option<[f64; 2]>,
}

struct ImpactCoverage {
    revision: (String, Option<DateTime<Utc>>),
    live: bool,
    generation: u64,
    available: bool,
}

struct RevisionChanges {
    key: (String, Option<DateTime<Utc>>),
    pending: Option<mpsc::Receiver<Vec<GeoFeature>>>,
    shapes: Option<(Vec<Shape>, Vec<Shape>)>,
    current: Vec<GeoFeature>,
    terminal: bool,
}

#[derive(Default)]
struct CountyLookup {
    codes: Vec<String>,
    places: Vec<[f64; 2]>,
    result: Option<CountyNames>,
    pending: Option<mpsc::Receiver<CountyNames>>,
    retry: Option<Instant>,
}

#[derive(Default)]
struct CountyNames {
    names: BTreeMap<String, alerts::CountyDetails>,
    saved: BTreeSet<String>,
    failed: bool,
}

struct ReportDetail {
    report: StormReport,
    replay: Replay,
}

#[derive(Default)]
struct Replay {
    at: Option<DateTime<Utc>>,
    status: String,
    pending: Option<ReportRequest>,
    paint: Option<(usize, String, i64)>,
}

type ReportResult = (Vec<Identifier>, Identifier, Arc<wxdata::level2::Scan>, usize, i64);

struct ReportRequest {
    pane: usize,
    site: String,
    moment: Moment,
    tilt: usize,
    prior: Option<String>,
    receiver: mpsc::Receiver<Option<ReportResult>>,
    abort: futures_util::future::AbortHandle,
}

impl Drop for ReportRequest {
    fn drop(&mut self) { self.abort.abort(); }
}

fn previous_message(current: &AlertInfo, previous: &AlertInfo) -> bool {
    let different = current.id != previous.id || current.sent_at != previous.sent_at;
    different && current.sent_at.zip(previous.sent_at).is_some_and(|(new, old)| old <= new)
        && (current.references.iter().any(|id| id == alerts::cap_id(&previous.id))
            || current.event_key() == previous.event_key())
}

fn revision_key(card: &ui::warning_window::WarnCard) -> (String, Option<DateTime<Utc>>) {
    (card.info.id.clone(), card.info.sent_at)
}

fn parts<'a>(features: &'a [GeoFeature], info: &'a AlertInfo) -> impl Iterator<Item = &'a GeoFeature> {
    features.iter().filter(move |feature| feature.alert.as_ref().is_some_and(|candidate|
        candidate.id == info.id && candidate.sent_at == info.sent_at))
}

fn revision_difference(before: &[GeoFeature], after: &[GeoFeature]) -> (Vec<Shape>, Vec<Shape>) {
    let reference = after.first().or(before.first()).and_then(|feature| feature.rings.first())
        .and_then(|ring| ring.first()).map_or(0.0, |point| point[0]);
    let contours = |features: &[GeoFeature]| -> Vec<Shape> {
        features.iter().map(|feature| feature.rings.iter().map(|ring|
            overlay::continuous_longitudes(ring, reference).into_owned()).collect()).collect()
    };
    let before = contours(before);
    let after = contours(after);
    // Source polygons may come in either winding convention. Normalize each geometry
    // first, then use nonzero fill to keep overlaps between parts of the same revision.
    use i_overlay::float::simplify::SimplifyShape;
    let normalize = |polygons: Vec<Shape>| -> Vec<Shape> {
        polygons.into_iter().flat_map(|polygon| polygon.simplify_shape(FillRule::EvenOdd)).collect()
    };
    let before = normalize(before);
    let after = normalize(after);
    (after.overlay(&before, OverlayRule::Difference, FillRule::NonZero),
     before.overlay(&after, OverlayRule::Difference, FillRule::NonZero))
}

impl WarningContext {
    pub(super) fn retained_warning_features(&self) -> impl Iterator<Item = &GeoFeature> + Clone {
        self.previous.iter().flatten()
    }

    pub(super) fn warning_point(&mut self, info: &AlertInfo, coordinate: [f64; 2]) {
        self.selected_point = Some((info.event_key(), coordinate));
    }

    pub(super) fn clear_point(&mut self) {
        self.selected_point = None;
        self.impact_focus = None;
        self.impact = None;
    }

    pub(super) fn remember_revisions(&mut self, old: &[GeoFeature], next: &[GeoFeature]) {
        let mut seen = BTreeSet::new();
        for feature in old {
            let Some(info) = &feature.alert else { continue; };
            if feature.kind != overlay::FeatureKind::Warning || !seen.insert((info.id.clone(), info.sent_at))
                || parts(next, info).next().is_some()
            {
                continue;
            }
            self.previous.push_back(parts(old, info).cloned().collect());
            if self.previous.len() > 32 { self.previous.pop_front(); }
        }
    }

    fn previous_for(&self, current: &AlertInfo) -> Option<Vec<GeoFeature>> {
        self.previous.iter().filter_map(|features| {
            let info = features.first()?.alert.as_ref()?;
            previous_message(current, info).then_some((features, info))
        }).max_by_key(|(_, previous)|
            (current.references.iter().any(|r| r == alerts::cap_id(&previous.id)), previous.sent_at))
            .map(|(features, _)| features.clone())
    }
}

impl HookEchoApp {
    pub(super) fn request_warning_impact(&mut self, ctx: &egui::Context) {
        let Some((card, live, _)) = self.selected_context_card() else { return; };
        let features = self.context_footprint(card, live);
        let key = revision_key(card);
        let (sender, receiver) = mpsc::channel();
        self.warning_context.impact = Some(warning_impact::ImpactRequest { key, receiver: Some(receiver), result: None });
        let ctx = ctx.clone();
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let _ = sender.send(warning_impact::calculate(http, features).await);
            ctx.request_repaint();
        });
    }

    pub(super) fn focus_warning_facility(&mut self, point: [f64; 2]) {
        self.warning_context.impact_focus = Some(point);
        let view = &mut self.views[self.active];
        view.camera.center = crate::render::mercator::lonlat_to_world(point[0], point[1]);
        view.camera.zoom = view.camera.zoom.max(11.0);
        view.camera_motion.cancel();
        view.recenter_on_ready = false;
    }

    pub(super) fn paint_warning_facility(&self, pane: usize, painter: &egui::Painter, cam: &Camera, rect: egui::Rect) {
        if pane != self.active || self.selected_context_card().is_none() { return; }
        let Some([lon, lat]) = self.warning_context.impact_focus else { return; };
        let world = crate::render::mercator::lonlat_to_world(lon, lat);
        let vp = (rect.width(), rect.height());
        if !cam.point_visible(world, vp) { return; }
        let (x, y) = cam.world_to_screen(world, vp);
        let point = rect.left_top() + egui::vec2(x, y);
        painter.circle_stroke(point, 8.0, egui::Stroke::new(5.0, crate::field_atlas::INK));
        painter.circle_stroke(point, 8.0, egui::Stroke::new(2.0, egui::Color32::from_rgb(229, 247, 255)));
        painter.circle_filled(point, 3.0, egui::Color32::from_rgb(229, 247, 255));
    }

    fn bulletin_county_context(
        &mut self, ctx: &egui::Context, card: &ui::warning_window::WarnCard, live: bool,
        out: &mut ui::warning_window::BulletinContext,
    ) {
        let info = &card.info;
        let membership = card.is_watch() && live;
        let now = Utc::now();
        let watch = watch_number(info);
        let related = |record: &AlertInfo| record.expires.is_some_and(|end| end > now)
            && (info.id == record.id || watch.is_some_and(|watch| watch_number(record) == Some(watch)));
        let codes = if membership { active_watch_codes(info, &self.alert_features, now) } else { info.county_codes.clone() };
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if membership && (health.error.is_some() || !health.last_success.is_some_and(|age| age <= health.freshness_window)) {
            out.county_notice = Some("Current watch membership unavailable.");
            return;
        }
        if membership && codes.is_empty() {
            out.county_notice = Some("The active alert feed has no county codes for this watch.");
            return;
        }
        // County codes can also exist on alerts whose feed uses forecast zones for the footprint.
        let codes: Vec<_> = codes.into_iter().filter(|code| code.is_ascii() && code.len() == 6).collect();
        if codes.is_empty() { return; }
        let places = self.settings.markers.iter().filter(|marker| membership && self.alert_features.iter()
            .any(|f| f.alert.as_ref().is_some_and(&related) && f.contains(marker.lon, marker.lat)))
            .map(|marker| [marker.lon, marker.lat]).collect::<Vec<_>>();
        let lookup = &mut self.warning_context.counties;
        if lookup.codes != codes || lookup.places != places {
            *lookup = CountyLookup { codes: codes.clone(), places: places.clone(), ..Default::default() };
        }
        if let Some(rx) = &lookup.pending {
            match rx.try_recv() {
                Ok(result) => {
                    if result.failed { lookup.retry = Some(Instant::now() + Duration::from_secs(60)); }
                    lookup.result = Some(result);
                    lookup.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    lookup.pending = None;
                    lookup.retry = Some(Instant::now() + Duration::from_secs(60));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let retry_ready = lookup.retry.is_some_and(|at| at <= Instant::now());
        if lookup.pending.is_none() && (lookup.result.is_none() && lookup.retry.is_none() || retry_ready) {
            let (tx, rx) = mpsc::channel();
            lookup.pending = Some(rx);
            lookup.retry = None;
            let http = self.http.clone();
            let ctx = ctx.clone();
            self.spawner.spawn(async move {
                use futures_util::{stream, StreamExt};
                let county_places = stream::iter(places).map(|point| {
                    let http = &http;
                    async move { alerts::point_county(http, point[0], point[1]).await }
                }).buffer_unordered(4).collect::<Vec<_>>();
                let (names, places) = futures_util::join!(alerts::county_details(&http, &codes), county_places);
                let failed = names.is_err() || places.iter().any(Result::is_err);
                let result = CountyNames {
                    names: names.unwrap_or_default(),
                    saved: places.into_iter().filter_map(Result::ok).flatten().collect(),
                    failed,
                };
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if let Some(result) = &lookup.result {
            let expiry = |code: &str| {
                if membership {
                    self.alert_features.iter().filter_map(|f| f.alert.as_ref())
                        .filter(|record| related(record) && record.county_codes.iter().any(|county| county == code))
                        .filter_map(|record| record.expires).max().or(info.expires)
                } else { info.expires }
            };
            out.county_groups = group_county_details(&lookup.codes, result, expiry);
            if result.failed || result.names.len() != lookup.codes.len() {
                out.county_notice = Some("Some county names or local time zones are unavailable.");
            }
        } else {
            out.county_notice = Some(if lookup.pending.is_some() { "Loading county names…" } else { "County names unavailable." });
        }
    }

    pub(super) fn open_report_detail(&mut self, report: StormReport) {
        self.warning_context.report = Some(ReportDetail { report, replay: Replay::default() });
    }

    pub(super) fn show_report_detail(&mut self, ctx: &egui::Context) {
        if self.detail.is_some() || self.warning_popup.is_some() {
            self.warning_context.report = None;
            return;
        }
        let Some(mut state) = self.warning_context.report.take() else { return; };
        self.finish_report_search(&mut state.replay);
        let tz = self.active_tz();
        let fmt = |time| crate::timefmt::fmt_date_clock(time, tz);
        let mut open = true;
        let mut start = false;
        let report = &state.report;
        self.popovers.card(ctx, "storm_report", egui::Window::new("Storm report"))
            .open(&mut open).default_width(330.0).max_width(420.0).show(ctx, |ui| {
                ui.heading(format!("{} report", report.kind.label()));
                ui.label(format!("{}, {} · {}", report.location, report.state, report.county));
                if !report.magnitude.is_empty() { ui.label(&report.magnitude); }
                ui.label(report.valid_time.map_or_else(|| "Occurrence time unavailable".to_owned(), |time|
                    format!("Occurred {}", fmt(time))));
                ui.label(report.issued_at.map_or_else(|| "Bulletin issuance time unavailable".to_owned(), |time|
                    format!("Bulletin {}", fmt(time))));
                if let Some(wfo) = &report.wfo { ui.weak(format!("NWS {wfo} · Preliminary")); }
                ui.weak("Event history at the reported occurrence time");
                if let Some(source) = &report.source { ui.weak(format!("Source: {source}")); }
                if !report.comments.is_empty() { ui.add(egui::Label::new(&report.comments).wrap()); }
                if report.valid_time.is_some() && state.replay.pending.is_none() && state.replay.paint.is_none() {
                    start = ui.add(egui::Button::new("Replay at report time").min_size(egui::vec2(0.0, 44.0)))
                        .named("Replay at report time").clicked();
                }
                if !state.replay.status.is_empty() { ui.weak(&state.replay.status); }
            });
        if start { state.replay.at = report.valid_time; self.start_report_search(ctx, &mut state.replay); }
        if open { self.warning_context.report = Some(state); }
    }

    fn start_report_search(&mut self, ctx: &egui::Context, state: &mut Replay) {
        let Some(at) = state.at else { return; };
        let pane = self.active;
        let view = &self.views[pane];
        let Some(site) = view.site.clone().filter(|site| view.show_radar && view.custom_product.is_none() && matches!(wxdata::sites::network(site),
            wxdata::sites::Network::Nexrad | wxdata::sites::Network::Tdwr))
        else {
            state.status = "Choose a US radar station for replay.".into();
            return;
        };
        let moment = view.moment;
        let tilt = view.tilt;
        let prior = view.timeline.current().map(|frame| frame.name().to_owned());
        let (tx, receiver) = mpsc::channel();
        let http = self.http.clone();
        let ctx = ctx.clone();
        let station = site.clone();
        let current = view.timeline.frames.iter().filter(|id| !id.name().ends_with("_LIVE")
            && id.site() == Some(site.as_str())).cloned().collect::<Vec<_>>();
        let abort = self.spawner.spawn_abortable(async move {
            let result = wxdata::task::timeout(VOLUME_TIMEOUT,
                find_report_scan(&http, &station, at, moment, tilt, current)).await.ok().flatten();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        state.pending = Some(ReportRequest { pane, site, moment, tilt, prior, receiver, abort });
        state.status = "Finding the nearest usable radar scan…".into();
    }

    fn finish_report_search(&mut self, state: &mut Replay) {
        if let Some((pane, name, cut_end_ms)) = &state.paint {
            let view = self.views.get(*pane);
            if view.is_none_or(|view| view.timeline.current().is_none_or(|frame| frame.name() != name)
                || view.selected_cut_ms() != Some(*cut_end_ms))
            {
                state.paint = None;
                state.status = "Radar view changed.".into();
            } else if let Some(view) = view.filter(|view|
                view.painted_frame_details().is_some_and(|frame|
                    frame["object"].as_str() == Some(name.as_str())
                    && frame["selected_cut_end_ms"].as_i64() == Some(*cut_end_ms)))
            {
                if let (Some(at), Some(scan)) = (state.at, view.presented_time()) {
                    let delta = (scan - at).num_seconds();
                    state.status = if delta.abs() <= 300 {
                        format!("Radar scan offset {delta:+} seconds")
                    } else { "No matching radar sweep within five minutes.".into() };
                }
                state.paint = None;
            } else if view.is_some_and(|view| view.failed_frame.as_deref() == Some(name)) {
                state.paint = None;
                state.status = "The selected scan could not be painted.".into();
            }
        }
        let Some(request) = state.pending.take() else { return; };
        let view = &self.views[self.active];
        if request.pane != self.active || view.site.as_deref() != Some(request.site.as_str())
            || view.moment != request.moment || view.tilt != request.tilt
            || view.timeline.current().map(Identifier::name) != request.prior.as_deref()
        {
            state.status = "Radar view changed. Select replay to search again.".into();
            return;
        }
        let (frames, id, scan, tilt, cut_end_ms) = match request.receiver.try_recv() {
            Ok(Some(data)) => data,
            Err(mpsc::TryRecvError::Empty) => { state.pending = Some(request); return; }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                state.status = "No usable radar scan found within five minutes.".into();
                return;
            }
        };
        let Some(time) = id.date_time() else { return; };
        let view = &mut self.views[self.active];
        let name = id.name().to_owned();
        view.timeline.clear_temporary_loop();
        view.timeline.date = time.date_naive();
        view.timeline.following = false;
        view.timeline.playing = false;
        view.timeline.cut_playback = false;
        view.timeline.seek_target = None;
        view.timeline.set_frames(frames, (request.site.clone(), time.date_naive()));
        if let Some(index) = view.timeline.frames.iter().position(|frame| frame == &id) {
            view.timeline.scrub_to(index, 0.0);
        }
        view.timeline.following = false;
        view.tilt = tilt;
        view.recovery_cut = Some(crate::view::RecoveryCut {
            site: view.site.clone(),
            volume_ms: time.timestamp_millis(),
            selection: (cut_end_ms, request.moment, tilt),
        });
        self.scan_cache.put(name.clone(), Arc::clone(&scan));
        view.show_volume(scan, name.clone(), time);
        view.clamp_tilt_to_moment();
        view.refresh_moments();
        self.pane_upload_tokens.insert(self.active, 0);
        state.paint = Some((self.active, name, cut_end_ms));
        state.status = "Waiting for the matching radar scan to draw…".into();
    }

    fn selected_context_card(&self) -> Option<(&ui::warning_window::WarnCard, bool, bool)> {
        let Some(ui::warning_window::AlertMargin::Bulletin(popup)) = &self.warning_popup else { return None; };
        popup.selected.and_then(|i| popup.cards.get(i)).map(|card| (card, popup.live, popup.ended))
    }

    pub(super) fn warning_evidence_open(&self) -> bool {
        self.history_open() || self.selected_context_card().is_some_and(|(card, _, _)| card.selected_for_evidence())
    }

    fn context_footprint(&self, card: &ui::warning_window::WarnCard, live: bool) -> Vec<GeoFeature> {
        if live {
            return parts(&self.alert_features, &card.info).cloned().collect();
        }
        let Some(sent) = card.info.sent_at else { return Vec::new(); };
        self.arch_warning_windows.peek(&archive_warnings::window_start(sent.timestamp()))
            .and_then(|window| window.features_at(sent))
            .map_or_else(Vec::new, |features| parts(&features, &card.info).cloned().collect())
    }

    pub(super) fn warning_bulletin_context(&mut self, ctx: &egui::Context) -> ui::warning_window::BulletinContext {
        let Some((card, live, ended)) = self.selected_context_card() else {
            self.warning_context.changes = None;
            self.warning_context.history = None;
            self.warning_context.impact = None;
            self.warning_context.impact_focus = None;
            return Default::default();
        };
        let card = card.clone();
        if self.warning_context.impact.as_ref().is_some_and(|impact| impact.key != revision_key(&card)) {
            self.warning_context.impact = None;
            self.warning_context.impact_focus = None;
        }
        if self.warning_context.changes.as_ref().is_some_and(|changes| changes.key != revision_key(&card)) {
            self.warning_context.changes = None;
        }
        let mut out = ui::warning_window::BulletinContext {
            cached: live && self.alert_coverage.nws_backup && card.info.nws_inline,
            ..Default::default()
        };
        if alerts::is_map_backup(&card.info) {
            // The map layer lacks the bulletin identifiers needed to query revision history.
            return out;
        }
        if card.is_warning() && !ended && !card.archive_ended() {
            let key = revision_key(&card);
            let generation = if live { self.overlay_gen } else { self.archive_warning_generation };
            if let Some(cached) = self.warning_context.impact_coverage.as_ref().filter(|cache|
                cache.revision == key && cache.live == live && cache.generation == generation)
            {
                out.impact_available = cached.available;
            } else {
                out.impact_available = warning_impact::covers(&self.context_footprint(&card, live));
                self.warning_context.impact_coverage = Some(ImpactCoverage {
                    revision: key, live, generation, available: out.impact_available,
                });
            }
        }
        if let Some(impact) = &mut self.warning_context.impact {
            if let Some(receiver) = &impact.receiver {
                match receiver.try_recv() {
                    Ok(result) => { impact.result = Some(result.map(Arc::new)); impact.receiver = None; }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        impact.result = Some(Err("Warning exposure calculation unavailable."));
                        impact.receiver = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            out.impact_pending = impact.receiver.is_some();
            out.impact = impact.result.clone();
        }
        if card.selected_for_evidence() {
            self.collect_warning_evidence(&card, live, ended, &mut out);
        }
        self.storm_history(ctx, &card, live, &mut out);
        if live && card.is_watch() && !ended && card.info.expires.is_some_and(|end| end > Utc::now()) {
            out.watch = self.watch_summary(&card.info, ctx);
        }
        if live && card.is_watch() || !card.info.county_codes.is_empty() {
            self.bulletin_county_context(ctx, &card, live, &mut out);
        }
        if let Some(changes) = &mut self.warning_context.changes {
            out.changes_on = true;
            if let Some(receiver) = &changes.pending {
                match receiver.try_recv() {
                    Ok(before) => {
                        changes.shapes = (!before.is_empty() && (changes.terminal || !changes.current.is_empty()))
                            .then(|| revision_difference(&before, &changes.current));
                        changes.pending = None;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => changes.pending = None,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            out.change_lines = match &changes.shapes {
                Some((added, removed)) if added.is_empty() && removed.is_empty() =>
                    vec!["The footprint stayed the same.".into()],
                Some((added, removed)) => {
                    let labels = self.vlabel_cache[self.active].as_ref().map(|(_, labels)| labels.as_ref());
                    [("Added", added), ("Removed", removed)].into_iter().filter(|(_, shapes)| !shapes.is_empty())
                        .map(|(heading, shapes)| changed_towns(heading, shapes, labels)).collect()
                }
                None if changes.pending.is_some() => vec!["Loading the previous footprint…".into()],
                None => vec!["Previous footprint unavailable.".into()],
            };
        }
        out
    }

    fn collect_warning_evidence(
        &mut self, card: &ui::warning_window::WarnCard, live: bool, ended: bool,
        out: &mut ui::warning_window::BulletinContext,
    ) {
        let info = &card.info;
        let tz = self.active_tz();
        let fmt = |time| crate::timefmt::fmt_date_clock(time, tz);
        let live = live && self.archive_warning_frame() == DisplayedOverlayFrame::Live;
        let at = match self.archive_warning_frame() {
            DisplayedOverlayFrame::Live if live => Some(Utc::now()),
            DisplayedOverlayFrame::Live => card.archived_at(),
            DisplayedOverlayFrame::Scan(seconds) => DateTime::from_timestamp(seconds, 0),
            DisplayedOverlayFrame::WaitingForScan => None,
        };
        let Some(at) = at else { return; };
        let event = info.event_key();
        if info.sent_at.is_some_and(|sent| sent <= at) {
            let issued = info.sent_at.map(fmt).unwrap_or_default();
            out.evidence.push(format!("Issued NWS detection · {} · {issued}",
                info.tornado_detection.as_deref().filter(|tag| !tag.is_empty()).unwrap_or("Tag unavailable")));
        }
        self.collect_debris_evidence(&event, live, at, &mut out.evidence);
        let reports = if live { &self.storm_reports[..] } else {
            self.arch_lsr.peek(&at.timestamp().div_euclid(1800)).map_or(&[][..], Vec::as_slice)
        };
        let mut related = reports.iter().filter(|report| {
            let Some(occurred) = report.valid_time else { return false; };
            if report.kind != ReportKind::Tornado || occurred > at || (!live && !report.known_at(at)) {
                return false;
            }
            self.warning_at_point(&event, occurred, report.lon, report.lat, live)
        }).collect::<Vec<_>>();
        related.sort_by_key(|report| std::cmp::Reverse(report.valid_time));
        let mut seen = BTreeSet::new();
        for report in related.into_iter().filter(|report| {
            seen.insert((report.valid_time, report.lon.to_bits(), report.lat.to_bits()))
        }).take(6) {
            let source = report.source.as_deref().unwrap_or("Source unavailable");
            let occurred = report.valid_time.map(fmt).unwrap_or_default();
            let published = report.issued_at.map(fmt).unwrap_or_else(|| "Issuance time unavailable".into());
            let office = report.wfo.as_deref().unwrap_or("NWS");
            out.evidence.push(format!("Preliminary tornado report · {} · {source} · {office}\nOccurred {occurred} · Bulletin {published}", report.location));
        }
        if live && (ended || info.expires.is_some_and(|end| end <= at)) {
            self.remaining_warning_hazards(info, at, out);
        }
    }

    fn collect_debris_evidence(&mut self, event: &str, live: bool, at: DateTime<Utc>, evidence: &mut Vec<String>) {
        let idx = self.active;
        let pane = &self.views[idx];
        let Some(volume) = &pane.volume else { return; };
        if pane.painted_frame_details().and_then(|frame| frame["object"].as_str()) != Some(volume.name.as_str()) {
            return;
        }
        let products = [Moment::Reflectivity, Moment::Velocity, Moment::CorrelationCoefficient];
        let Some((first, last)) = products.into_iter().try_fold((i64::MAX, i64::MIN), |(first, last), moment| {
            let sample = volume.observation_time(moment, 0, None)?.newest_radial_ms;
            Some((first.min(sample), last.max(sample)))
        }) else { return; };
        let Some(detected) = DateTime::from_timestamp_millis(last) else { return; };
        if last - first > 120_000 || detected > at || at - detected > chrono::Duration::minutes(10) { return; }
        let site = pane.site.clone().unwrap_or_default();
        let hits = self.compute_tds(idx, false);
        if hits.iter().any(|hit| self.warning_at_point(event, detected, hit.lon, hit.lat, live)) {
            let detection = (event.to_owned(), detected, site.clone());
            let detections = &mut self.warning_context.detections;
            if !detections.contains(&detection) {
                detections.push_back(detection);
                if detections.len() > 24 { detections.pop_front(); }
            }
            let time = crate::timefmt::fmt_date_clock(detected, self.active_tz());
            evidence.push(format!("Radar debris signature · {site} · {time}"));
        }
    }

    fn remaining_warning_hazards(&self, info: &AlertInfo, at: DateTime<Utc>, out: &mut ui::warning_window::BulletinContext) {
        let event = info.event_key();
        let point = self.warning_context.selected_point.as_ref()
            .filter(|(key, _)| *key == event).map(|(_, point)| *point)
            .or_else(|| {
                let old = self.warning_context.previous.iter().flatten().chain(&self.alert_features)
                    .filter(|feature| feature.alert.as_ref().is_some_and(|candidate| candidate.event_key() == event));
                self.settings.markers.iter().find(|marker| old.clone().any(|f| f.contains(marker.lon, marker.lat)))
                    .map(|marker| [marker.lon, marker.lat])
            });
        let Some([lon, lat]) = point else {
            out.remaining_notice = Some("Select a point inside the warning to check other hazards.".into());
            return;
        };
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if let Some(notice) = ui::alert_panel::feed_notice(health.last_success, health.freshness_window,
            health.error.is_some(), self.alert_coverage.covers((lon, lat, lon, lat)))
        {
            out.remaining_notice = Some(notice);
            return;
        }
        out.remaining_hazards = remaining_hazards_at(&self.alert_features, &event, [lon, lat], at);
        if out.remaining_hazards.is_empty() {
            out.remaining_notice = Some("No other active alerts at the selected place.".into());
        }
    }

    pub(super) fn toggle_warning_changes(&mut self, ctx: &egui::Context) {
        let Some((card, live, _)) = self.selected_context_card() else { return; };
        let card = card.clone();
        let key = revision_key(&card);
        if self.warning_context.changes.as_ref().is_some_and(|changes| changes.key == key) {
            self.warning_context.changes = None;
            return;
        }
        let terminal = card.archive_ended();
        let current = if terminal { Vec::new() } else { self.context_footprint(&card, live) };
        let mut changes = RevisionChanges { key, pending: None, shapes: None, current, terminal };
        let prior = if live {
            self.warning_context.previous_for(&card.info)
        } else {
            card.archived_at().or(card.info.sent_at).and_then(|at| {
                let before = at - chrono::Duration::seconds(1);
                let window = self.arch_warning_windows.peek(&archive_warnings::window_start(before.timestamp()))?;
                let mut features = window.features_at(before)?;
                features.retain(|feature| feature.alert.as_ref().is_some_and(|info|
                    previous_message(&card.info, info) || terminal && info.event_key() == card.info.event_key()));
                (!features.is_empty()).then_some(features)
            })
        };
        let can_compare = terminal || !changes.current.is_empty();
        let has_references = !card.info.references.is_empty();
        let exact_prior = prior.as_ref().is_some_and(|features| features.first().and_then(|f| f.alert.as_ref())
            .is_some_and(|previous| card.info.references.iter().any(|id| id == alerts::cap_id(&previous.id))));
        if let Some(prior) = prior.as_ref().filter(|_| can_compare && (!has_references || exact_prior)) {
            changes.shapes = Some(revision_difference(prior, &changes.current));
        } else if let Some(sent) = card.archived_at().or(card.info.sent_at).filter(|_| can_compare) {
            let (tx, rx) = mpsc::channel();
            let http = self.http.clone();
            let ctx = ctx.clone();
            let info = card.info.clone();
            self.spawner.spawn(async move {
                let before = if live {
                    let mut newest = None;
                    for id in info.references.iter().take(4) {
                        let Ok(features) = alerts::fetch_cap_footprint(&http, id).await else { continue; };
                        let Some(previous) = features.first().and_then(|feature| feature.alert.as_ref()) else { continue; };
                        if previous_message(&info, previous) && newest.as_ref().is_none_or(|(time, _)| previous.sent_at > *time) {
                            newest = Some((previous.sent_at, features));
                        }
                    }
                    newest.map_or_else(|| prior.unwrap_or_default(), |(_, features)| features)
                } else {
                    let before = sent - chrono::Duration::seconds(1);
                    archive_warnings::fetch(&http, &before.format("%Y-%m-%dT%H:%M:%SZ").to_string()).await.unwrap_or_default()
                        .into_iter().filter(|f| f.alert.as_ref().is_some_and(|alert|
                            previous_message(&info, alert) || terminal && info.event_key() == alert.event_key())).collect()
                };
                let _ = tx.send(before);
                ctx.request_repaint();
            });
            changes.pending = Some(rx);
        }
        self.warning_context.changes = Some(changes);
    }

    pub(super) fn paint_warning_changes(&self, pane: usize, painter: &egui::Painter, cam: &Camera, rect: egui::Rect) {
        if pane != self.active || self.warning_popup.is_none() { return; }
        let Some((added, removed)) = self.warning_context.changes.as_ref().and_then(|changes| changes.shapes.as_ref()) else { return; };
        for (shapes, color) in [(added, egui::Color32::from_rgb(92, 232, 164)), (removed, egui::Color32::from_rgb(225, 192, 105))] {
            for ring in shapes.iter().flatten() {
                let points = ring.iter().map(|&[lon, lat]| {
                    let (x, y) = cam.world_to_screen(crate::render::mercator::lonlat_to_world(lon, lat), (rect.width(), rect.height()));
                    rect.left_top() + egui::vec2(x, y)
                }).collect();
                painter.add(egui::Shape::closed_line(points, egui::Stroke::new(3.0, color)));
            }
        }
    }
}

fn watch_number(info: &AlertInfo) -> Option<(&str, u16)> {
    if let Some(vtec) = info.vtec.as_deref().and_then(wxdata::vtec::Vtec::parse) {
        if vtec.significance == "A" {
            return match vtec.phenomenon.as_str() {
                "TO" => Some(("TO", vtec.etn)),
                "SV" => Some(("SV", vtec.etn)),
                _ => None,
            };
        }
    }
    let name = info.id.strip_prefix("spc-watch-")?;
    let (kind, number) = name.rsplit_once('-')?;
    match kind {
        "Tornado Watch" => Some(("TO", number.parse().ok()?)),
        "Severe Thunderstorm Watch" => Some(("SV", number.parse().ok()?)),
        _ => None,
    }
}

fn active_watch_codes(info: &AlertInfo, features: &[GeoFeature], now: DateTime<Utc>) -> Vec<String> {
    let watch = watch_number(info);
    features.iter().filter_map(|feature| feature.alert.as_ref())
        .filter(|record| record.expires.is_some_and(|end| end > now)
            && (record.id == info.id || watch.is_some_and(|watch| watch_number(record) == Some(watch))))
        .flat_map(|record| record.county_codes.iter().cloned())
        .collect::<BTreeSet<_>>().into_iter().collect()
}

fn group_county_details(
    codes: &[String], result: &CountyNames, expiry: impl Fn(&str) -> Option<DateTime<Utc>>,
) -> Vec<(String, Vec<String>)> {
    let mut groups = BTreeMap::<String, Vec<(bool, String)>>::new();
    for code in codes {
        let Some(state) = code.get(..2) else { continue; };
        let details = result.names.get(code);
        let name = details.map_or(code.as_str(), |county| county.name.as_str());
        let saved = result.saved.contains(code);
        let mut line = format!("{name}{}", if saved { " · Saved place" } else { "" });
        if let Some(at) = expiry(code) {
            let times = details.into_iter().flat_map(|county| county.zones.iter())
                .map(|&zone| crate::timefmt::fmt_date_clock(at, Some(zone))).collect::<BTreeSet<_>>();
            if times.is_empty() {
                line.push_str(&format!(" · Until {} · local zone unavailable", crate::timefmt::fmt_date_clock(at, None)));
            } else {
                line.push_str(&format!(" · Until {}", times.into_iter().collect::<Vec<_>>().join(" / ")));
            }
        }
        groups.entry(state.to_owned()).or_default().push((!saved, line));
    }
    groups.into_iter().map(|(state, mut counties)| {
        counties.sort_unstable();
        (state, counties.into_iter().map(|(_, line)| line).collect())
    }).collect()
}

fn remaining_hazards_at(
    features: &[GeoFeature], event: &str, [lon, lat]: [f64; 2], at: DateTime<Utc>,
) -> Vec<(String, String, Option<DateTime<Utc>>)> {
    let mut seen = BTreeSet::new();
    features.iter().filter_map(|feature| {
        let record = feature.alert.as_ref()?;
        (record.event_key() != event && record.expires.is_some_and(|end| end > at)
            && feature.contains(lon, lat) && seen.insert(record.id.clone()))
        .then(|| (record.id.clone(), record.event.clone(), record.expires))
    }).collect()
}

async fn find_report_scan(
    http: &reqwest::Client, site: &str, at: DateTime<Utc>, moment: Moment, tilt: usize,
    mut frames: Vec<Identifier>,
) -> Option<ReportResult> {
    use wxdata::sites::Network;
    let network = wxdata::sites::network(site);
    let earliest = at - chrono::Duration::minutes(12);
    let latest = at + chrono::Duration::minutes(5);
    let mut day = earliest.date_naive();
    while day <= latest.date_naive() {
        let history = if network == Network::Tdwr {
            let first = if day == earliest.date_naive() { chrono::Timelike::hour(&earliest) } else { 0 };
            let last = if day == latest.date_naive() { chrono::Timelike::hour(&latest) } else { 23 };
            let hours = (first..=last).fold(0, |mask, hour| mask | (1 << hour));
            wxdata::tdwr::list_archive_hours(http, site, day, hours).await.map(|listing| listing.frames)
        } else {
            level2::list_volumes(site, day).await
        };
        frames.extend(history.unwrap_or_default());
        day = day.succ_opt()?;
    }
    frames.sort_by(|a, b| a.date_time().cmp(&b.date_time()).then(a.name().cmp(b.name())));
    frames.dedup();
    let mut candidates = frames.iter().filter_map(|id| id.date_time().filter(|time| earliest <= *time && *time <= latest)
        .map(|time| (id, time))).collect::<Vec<_>>();
    candidates.sort_by_key(|(_, time)| ((at - *time).num_milliseconds().abs(), *time));
    type RankedCut = ((u64, i64), Identifier, Arc<Scan>, usize, i64);
    let mut best: Option<RankedCut> = None;
    for (id, _) in candidates.into_iter().take(6) {
        let result = if network == Network::Tdwr {
            crate::volume::prefetch_tdwr_archive(http, id).await
        } else {
            crate::volume::fetch(id.clone(), crate::paths::cache_dir()).await
        };
        let Ok(scan) = result else { continue; };
        let elevations = level2::elevation_angles(&scan);
        let tilt = tilt.min(elevations.len().saturating_sub(1));
        let Some(&angle) = elevations.get(tilt) else { continue; };
        let cuts = level2::cut_chronology(&scan).into_iter()
            .filter(|cut| (angle - cut.elevation_deg).abs() < 0.15 && level2::cut_has_moment(&scan, *cut, moment))
            .filter_map(|cut| {
                let time = level2::observation_time_at(&scan, moment, tilt, Some(cut.ended_at_ms))?;
                Some((cut.ended_at_ms, time.newest_radial_ms))
            });
        let Some((cut_end_ms, time)) = closest_report_cut(cuts, at.timestamp_millis()) else { continue; };
        let rank = (time.abs_diff(at.timestamp_millis()), time);
        if best.as_ref().is_none_or(|(previous, ..)| rank < *previous) {
            best = Some((rank, id.clone(), Arc::new(scan), tilt, cut_end_ms));
            if rank.0 == 0 { break; }
        }
    }
    let (_, id, scan, tilt, cut_end_ms) = best?;
    let day = id.date_time()?.date_naive();
    frames.retain(|id| id.date_time().is_some_and(|time| time.date_naive() == day));
    Some((frames, id, scan, tilt, cut_end_ms))
}

fn closest_report_cut(cuts: impl Iterator<Item = (i64, i64)>, at_ms: i64) -> Option<(i64, i64)> {
    cuts.filter(|&(_, time)| time.abs_diff(at_ms) <= 300_000)
        .min_by_key(|&(_, time)| (time.abs_diff(at_ms), time))
}

fn changed_towns(heading: &str, shapes: &[Shape], labels: Option<&crate::labelplace::BasemapLabels>) -> String {
    let towns: BTreeSet<_> = labels.into_iter().flat_map(crate::labelplace::BasemapLabels::draw_order)
        .map(|(_, label, _)| label).filter(|label| label.city && label.shield == crate::vector_tiles::RoadShield::None)
        .filter(|label| {
            let (lon, lat) = crate::render::mercator::world_to_lonlat(label.world[0], label.world[1]);
            shapes.iter().any(|polygon| {
                let Some(first) = polygon.first().and_then(|ring| ring.first()) else { return false; };
                let lon = overlay::longitude_near(lon, first[0]);
                polygon.iter().filter(|ring| overlay::point_in_ring(ring, lon, lat)).count() % 2 == 1
            })
        }).map(|label| label.name.as_str()).collect();
    if towns.is_empty() { return format!("{heading} area outlined on the map"); }
    format!("{heading} · {}", towns.into_iter().take(14).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counties_group_by_state_and_show_each_official_local_expiration() {
        let expire = "2026-12-05T23:03:00Z".parse::<DateTime<Utc>>().unwrap();
        let codes = ["OKC033".to_owned(), "TXC485".to_owned()];
        let result = CountyNames { names: [
            (codes[0].clone(), alerts::CountyDetails { name: "Cotton".into(), zones: vec!["America/Chicago".parse().unwrap()] }),
            (codes[1].clone(), alerts::CountyDetails { name: "Wichita".into(), zones: vec![
                "America/Chicago".parse().unwrap(), "America/Denver".parse().unwrap()] }),
        ].into_iter().collect(), saved: [codes[1].clone()].into_iter().collect(), failed: false };
        let groups = group_county_details(&codes, &result, |code| {
            Some(if code == "TXC485" { expire + chrono::Duration::hours(1) } else { expire })
        });
        assert_eq!((&groups[0].0[..], &groups[1].0[..]), ("OK", "TX"));
        assert!(groups[0].1[0].contains("5:03 PM CST"));
        assert!(groups[1].1[0].contains("Saved place"));
        assert!(groups[1].1[0].contains("6:03 PM CST") && groups[1].1[0].contains("5:03 PM MST"));
    }

    #[test]
    fn report_replay_picks_the_closest_low_cut_even_when_the_newest_is_too_late() {
        let at = 1_796_511_780_000;
        let first = (1_796_511_800_224, 1_796_511_800_224);
        let newer = (1_796_511_999_035, 1_796_511_999_035);
        let newest = (1_796_512_122_184, 1_796_512_122_184);
        assert_eq!(closest_report_cut([newest, newer, first].into_iter(), at), Some(first));
        assert_eq!(closest_report_cut([newest].into_iter(), at), None);
    }

    fn feature(id: &str, event: &str, west: f64, counties: &[&str], vtec: &str) -> GeoFeature {
        let json = serde_json::json!({"type":"FeatureCollection","features":[{
            "type":"Feature", "properties":{
                "id":id,"event":event,"status":"Actual","sent":"2026-12-05T23:03:00Z","expires":"2026-12-06T00:00:00Z",
                "parameters":{"VTEC":[vtec]}, "geocode":{"UGC":counties}
            }, "geometry":{"type":"Polygon","coordinates":[[
                [west,34.0],[west+1.0,34.0],[west+1.0,35.0],[west,35.0],[west,34.0]
            ]]}
        }]});
        alerts::parse_alerts(&json.to_string()).unwrap().remove(0)
    }

    #[test]
    fn revision_expansion_contraction_and_cancellation_preserve_footprint_sides() {
        let before = [feature("old", "Tornado Warning", -99.0, &[], "")];
        let after = [feature("new", "Tornado Warning", -98.5, &[], "")];
        let (added, removed) = revision_difference(&before, &after);
        assert!(overlay::point_in_ring(&added[0][0], -97.75, 34.5));
        assert!(overlay::point_in_ring(&removed[0][0], -98.75, 34.5));
        assert!(!overlay::point_in_ring(&added[0][0], -98.25, 34.5));
        let (added, removed) = revision_difference(&before, &[]);
        assert!(added.is_empty());
        assert!(overlay::point_in_ring(&removed[0][0], -98.75, 34.5));
    }

    #[test]
    fn watch_counties_follow_current_official_membership_and_ignore_forecast_zones() {
        let at = "2026-12-05T23:25:00Z".parse().unwrap();
        let before = feature("watch-old", "Tornado Watch", -99.0, &["TXC085", "TXC121", "TXZ102"],
            "/O.NEW.KFWD.TO.A.0708.261205T2000Z-261206T0000Z/");
        let after = feature("watch-new", "Tornado Watch", -99.0, &["TXC121"],
            "/O.CON.KFWD.TO.A.0708.261205T2000Z-261206T0000Z/");
        let selected = before.alert.as_ref().unwrap();
        assert_eq!(active_watch_codes(selected, std::slice::from_ref(&before), at), ["TXC085", "TXC121"]);
        assert_eq!(active_watch_codes(selected, &[after], at), ["TXC121"]);
    }

    #[test]
    fn remaining_hazards_apply_at_the_selected_place_and_time() {
        let at = "2026-12-05T23:25:00Z".parse().unwrap();
        let tornado = feature("tornado", "Tornado Warning", -99.0, &[], "");
        let wind = feature("wind", "Severe Thunderstorm Warning", -99.0, &[], "");
        let distant = feature("elsewhere", "Flood Warning", -88.0, &[], "");
        let feats = [tornado, wind, distant];
        let hazards = remaining_hazards_at(&feats, "tornado", [-98.5, 34.5], at);
        assert_eq!(hazards.len(), 1);
        assert_eq!(hazards[0].0, "wind");
        assert!(remaining_hazards_at(&feats, "tornado", [-98.5, 34.5], at + chrono::Duration::hours(1)).is_empty());
    }
}
