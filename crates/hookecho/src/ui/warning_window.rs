//! Map Margin places the bulletin beside the radar on desktop and at the bottom on phones.

use egui::{Color32, Frame, Margin, RichText, Ui};
use egui_phosphor::regular as ph;
use chrono::{DateTime, Utc};
use wxdata::archive_warnings::WarningEventKind;
use wxdata::overlay::{AlertInfo, FeatureKind, GeoFeature};
use wxdata::tz::Tz;

use crate::ui::a11y::Named as _;

type Bounds = (f64, f64, f64, f64);

#[derive(Clone)]
pub struct WarnCard {
    pub info: AlertInfo,
    bounds: Option<Bounds>,
    kind: FeatureKind,
    archive: Option<ArchivedBulletin>,
}

#[derive(Clone)]
struct ArchivedBulletin {
    kind: wxdata::archive_warnings::WarningEventKind,
    at: chrono::DateTime<chrono::Utc>,
    product: Option<String>,
}

impl WarnCard {
    pub(crate) fn selected_for_evidence(&self) -> bool {
        self.kind == FeatureKind::Warning && self.info.event == "Tornado Warning"
    }

    pub(crate) fn is_warning(&self) -> bool {
        self.kind == FeatureKind::Warning
    }

    pub(crate) fn is_watch(&self) -> bool {
        matches!(self.kind, FeatureKind::Watch | FeatureKind::WatchBox)
    }

    pub(crate) fn archived_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.archive.as_ref().map(|event| event.at)
    }

    pub(crate) fn archive_ended(&self) -> bool {
        use wxdata::archive_warnings::WarningEventKind::{Cancelled, Ended, Expired, Upgraded};
        self.archive.as_ref().is_some_and(|event| matches!(event.kind, Cancelled | Ended | Expired | Upgraded))
    }

    pub(crate) fn from_feature(feature: &GeoFeature) -> Option<Self> {
        Some(Self {
            info: feature.alert.as_ref()?.clone(),
            bounds: feature.bbox(),
            kind: feature.kind,
            archive: None,
        })
    }

    /// A bulletin can have disjoint polygons. Fit every part, including the one
    /// at a saved place, on the same copy of the world as the first polygon.
    pub(crate) fn for_id(features: &[GeoFeature], id: &str, live: bool) -> Option<Self> {
        let now = Utc::now();
        let mut parts = features.iter().filter(|f| f.alert.as_ref().is_some_and(|a|
            a.id == id && (!live || a.expires.is_none_or(|at| at > now))));
        let mut card = Self::from_feature(parts.next()?)?;
        for (w, s, e, n) in parts.filter_map(GeoFeature::bbox) {
            card.bounds = Some(match card.bounds {
                None => (w, s, e, n),
                Some((west, south, east, north)) => {
                    let x = wxdata::overlay::longitude_near(w, west);
                    (west.min(x), south.min(s), east.max(x + (e - w)), north.max(n))
                }
            });
        }
        Some(card)
    }

    pub(crate) fn bounds(&self) -> Option<Bounds> { self.bounds }

    pub(crate) fn set_archive_event(&mut self, event: &wxdata::archive_warnings::WarningEvent<'_>) {
        let archive = self.archive.get_or_insert(ArchivedBulletin { kind: event.kind, at: event.at, product: None });
        if archive.product.is_none() {
            archive.product = event.product_id.map(str::to_owned);
        }
    }
}

pub(crate) enum AlertMargin {
    Directory { just_opened: bool },
    Bulletin(WarningPopup),
}

pub struct WarningPopup {
    pub cards: Vec<WarnCard>,
    pub selected: Option<usize>,
    pub(crate) live: bool,
    pub(crate) ended: bool,
    // Capture the original tap before the panel resizes the map.
    pub(crate) cell: Option<Box<wxdata::level3::Cell>>,
    pub(crate) station: Option<String>,
}

impl WarningPopup {
    pub(crate) fn new(cards: Vec<WarnCard>, live: bool) -> Self {
        Self { cards, selected: Some(0), live, ended: false, cell: None, station: None }
    }
}

impl Drop for WarningPopup {
    fn drop(&mut self) {
        crate::speech::stop_bulletin();
    }
}

pub fn sort_cards(cards: &mut [WarnCard]) {
    cards.sort_by_key(|card| {
        std::cmp::Reverse((
            crate::ui::alert_panel::severity_rank(&card.info.event),
            wxdata::alerts::escalation(&card.info),
        ))
    });
}

pub(crate) fn cards_for_hits(hits: &[&GeoFeature]) -> Vec<WarnCard> {
    let mut seen = std::collections::HashSet::new();
    let mut cards: Vec<_> = hits
        .iter()
        .filter(|f| f.alert.as_ref().is_some_and(|info| seen.insert(&info.id)))
        .filter_map(|f| WarnCard::from_feature(f))
        .collect();
    sort_cards(&mut cards);
    cards
}

#[derive(Default)]
pub(crate) enum MarginAction {
    #[default]
    None,
    Close,
    AllAlerts,
    ShowArea(Bounds),
    LocateAlert(String),
    OpenPlaces,
    OpenBulletin(String),
    InspectCell,
    InspectStation,
    EstimateArrival(String),
    UseMotion(f32, f32, Option<DateTime<Utc>>, Option<DateTime<Utc>>, bool),
    AlertControls,
    WarningChanges,
    StormHistory,
    ReplayEvent(DateTime<Utc>),
    WarningActivity,
    OpenArchiveBulletin(Box<WarnCard>),
    WarningImpact,
    ShowWarningFacility([f64; 2]),
}

#[derive(Default)]
pub(crate) struct BulletinContext {
    pub cached: bool,
    pub watch: Option<watch::Watch>,
    pub history: Option<history::View>,
    pub evidence: Vec<String>,
    pub county_groups: Vec<(String, Vec<String>)>,
    pub county_notice: Option<&'static str>,
    pub remaining_hazards: Vec<(String, String, Option<chrono::DateTime<chrono::Utc>>)>,
    pub remaining_notice: Option<String>,
    pub changes_on: bool,
    pub change_lines: Vec<String>,
    pub impact_available: bool,
    pub impact_pending: bool,
    pub impact: Option<Result<std::sync::Arc<crate::app::warning_impact::Exposure>, &'static str>>,
}

#[derive(Default)]
pub(crate) struct WarningActivity {
    pub span: Option<(DateTime<Utc>, DateTime<Utc>)>,
    pub gaps: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    pub events: Vec<(DateTime<Utc>, WarningEventKind, WarnCard)>,
}

pub(crate) fn show(
    root: &mut Ui,
    popup: &mut WarningPopup,
    tz: Option<Tz>,
    context: &BulletinContext,
) -> (MarginAction, Option<egui::Rect>) {
    surface(root, |ui| content(ui, popup, tz, context))
}

pub(crate) struct AlertListEntry {
    id: String,
    event: String,
    subject: Option<String>,
    area: String,
    expires: Option<chrono::DateTime<chrono::Utc>>,
    place: Option<(String, bool)>,
    on_map: bool,
    states: Vec<[u8; 2]>,
    message: Option<String>,
    color: [u8; 4],
    kind: FeatureKind,
}

impl AlertListEntry {
    pub(crate) fn new(
        row: crate::ui::alert_panel::Row<'_>,
        place: Option<&crate::settings::Marker>,
        cue: Option<&str>,
    ) -> Self {
        let home = place.is_some_and(|marker| marker.home);
        let message = if row.radius_only {
            Some("Within watch radius. The warning does not cover this place.")
        } else {
            cue.or_else(|| (home && row.kind == FeatureKind::Warning)
                .then(|| row.info.instruction.split("\n\n").next().unwrap_or_default().trim())
                .filter(|text| !text.is_empty() && text.chars().count() <= 160))
        };
        Self {
            id: row.info.id.clone(),
            event: row.info.event.clone(),
            subject: crate::ui::alert_facts::statement_subject(row.info),
            area: row.info.area.clone(),
            expires: row.info.expires,
            place: place.map(|marker| (marker.name.clone(), marker.home)),
            on_map: row.on_map,
            states: directory::states(&row.info.county_codes),
            message: message.map(str::to_owned),
            color: row.color,
            kind: row.kind,
        }
    }
}

mod directory;
mod timeline;
#[cfg(target_arch = "wasm32")]
pub(crate) use timeline::reading_text;
pub(crate) mod watch;
pub(crate) mod history;
pub(crate) use directory::{directory, DirectoryContext};

fn warning_activity(ui: &mut Ui, activity: &WarningActivity, tz: Option<Tz>) -> Option<WarnCard> {
    let Some((start, end)) = activity.span else {
        ui.weak("Waiting for a radar scan to set the activity time.");
        return None;
    };
    let clock = |at| crate::timefmt::fmt_clock(at, tz, false);
    ui.strong("Warning activity in this view");
    ui.weak(format!("{} – {} · NWS storm-based warnings via IEM", clock(start), clock(end)));
    let lanes = ["Tornado Warning", "Severe Thunderstorm Warning", "Flash Flood Warning"];
    let colors = [Color32::from_rgb(255, 95, 99), Color32::from_rgb(252, 207, 89), Color32::from_rgb(116, 214, 111)];
    let (rect, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), 87.0), egui::Sense::hover());
    let x = |at: DateTime<Utc>| egui::lerp(rect.rect.x_range(), (at - start).num_milliseconds() as f32 / 3_600_000.0);
    for &(lo, hi) in &activity.gaps {
        let band = egui::Rect::from_min_max(egui::pos2(x(lo), rect.rect.top()), egui::pos2(x(hi), rect.rect.bottom()));
        painter.rect_filled(band, 0.0, ui.visuals().faint_bg_color);
    }
    for (index, lane) in lanes.iter().enumerate() {
        let y = rect.rect.top() + 16.0 + index as f32 * 27.0;
        painter.hline(rect.rect.x_range(), y, egui::Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.35)));
        for (at, kind, _) in activity.events.iter().filter(|(_, _, card)| card.info.event == *lane) {
            let point = egui::pos2(x(*at), y);
            let color = colors[index];
            match kind {
                WarningEventKind::Issued => { painter.circle_filled(point, 4.0, color); }
                WarningEventKind::Escalated | WarningEventKind::Upgraded => {
                    painter.add(egui::Shape::convex_polygon([egui::vec2(0.0, -6.0), egui::vec2(6.0, 0.0),
                        egui::vec2(0.0, 6.0), egui::vec2(-6.0, 0.0)].map(|offset| point + offset).to_vec(), color, egui::Stroke::NONE));
                }
                WarningEventKind::Revised => { painter.circle_stroke(point, 3.0, egui::Stroke::new(1.5, color)); }
                _ => {
                    for sign in [-1.0, 1.0] {
                        let offset = egui::vec2(4.0, 4.0 * sign);
                        painter.line_segment([point - offset, point + offset], egui::Stroke::new(1.5, color));
                    }
                }
            }
        }
    }
    ui.weak("Top to bottom · Tornado, severe thunderstorm, flash flood");
    ui.weak("● Issued · ◆ Upgrade · ○ Revision · × Ended");
    for &(lo, hi) in &activity.gaps {
        ui.weak(format!("Archive coverage unavailable {} – {}", clock(lo), clock(hi)));
    }
    if activity.events.is_empty() && activity.gaps.is_empty() { ui.weak("No warning activity in this hour and view."); }
    let mut selected = None;
    egui::ScrollArea::vertical().id_salt("warning_activity").show(ui, |ui| {
        for (at, kind, card) in activity.events.iter().rev() {
            let identity = card.archive.as_ref().and_then(|event| event.product.as_deref()).unwrap_or(&card.info.id);
            let title = format!("{} · {}\n{}", clock(*at), card.info.event, kind.label());
            if ui.button(&title).named(&title).clicked() { selected = Some(card.clone()); }
            ui.weak(identity);
        }
    });
    selected
}

fn surface(
    root: &mut Ui,
    mut contents: impl FnMut(&mut Ui) -> MarginAction,
) -> (MarginAction, Option<egui::Rect>) {
    let ctx = root.ctx().clone();
    let field = root.available_rect_before_wrap();
    let theme = root.visuals();
    let surface = theme.panel_fill.to_opaque();
    let border = theme.window_stroke;
    let mut action = MarginAction::None;
    let mut body = |ui: &mut Ui| {
        action = contents(ui);
    };
    #[cfg(target_arch = "wasm32")]
    if let Some(rect) = crate::app::dock_region("Warnings panel") {
        egui::Area::new(egui::Id::new("map_margin_docked"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(rect.min)
            .show(&ctx, |ui| {
                ui.set_clip_rect(rect);
                Frame::new().fill(surface).show(ui, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    body(ui);
                });
            });
        return (action, Some(rect));
    }
    if ctx.content_rect().width() < 600.0 {
        let height = (field.height() * 0.64).ceil();
        let response = egui::Area::new(egui::Id::new("map_margin_sheet"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(egui::pos2(field.left(), field.bottom() - height))
            .show(&ctx, |ui| {
                Frame::new()
                    .fill(surface)
                    .stroke(border)
                    .corner_radius(egui::CornerRadius {
                        nw: 14,
                        ne: 14,
                        sw: 0,
                        se: 0,
                    })
                    .show(ui, |ui| {
                        ui.set_width((field.width() - 2.0 * border.width).max(0.0));
                        ui.set_height((height - 2.0 * border.width).max(0.0));
                        body(ui);
                    });
            });
        (action, Some(response.response.rect))
    } else {
        let width = (field.width() * 0.29).clamp(300.0, 404.0);
        egui::Panel::right("map_margin")
            .exact_size(width)
            .resizable(false)
            .frame(Frame::new().fill(surface).stroke(border))
            .show(root, body);
        (action, None)
    }
}

fn group_label(kind: FeatureKind) -> (&'static str, &'static str) {
    match kind {
        FeatureKind::Warning => ("WARNING", ph::WARNING),
        FeatureKind::Watch | FeatureKind::WatchBox => ("WATCH", ph::CLOCK),
        FeatureKind::Advisory => ("ADVISORY", ph::INFO),
        FeatureKind::Statement => ("STATEMENT", ph::FILE_TEXT),
        _ => ("BULLETIN", ph::INFO),
    }
}

/// Use the map's category colors in the Timeline panel.
pub(crate) fn alert_accent(ui: &Ui, kind: FeatureKind) -> Color32 {
    let color = match kind {
        FeatureKind::Warning => Color32::from_rgb(255, 137, 118),
        FeatureKind::Watch | FeatureKind::WatchBox => Color32::from_rgb(255, 202, 111),
        FeatureKind::Advisory => Color32::from_rgb(134, 203, 255),
        _ => Color32::from_rgb(193, 183, 255),
    };
    if ui.visuals().dark_mode { color } else { color.lerp_to_gamma(Color32::BLACK, 0.52) }
}

fn category_color(ui: &Ui, color: [u8; 4]) -> Color32 {
    let color = Color32::from_rgb(color[0], color[1], color[2]);
    if ui.visuals().dark_mode {
        color.lerp_to_gamma(Color32::WHITE, 0.55)
    } else {
        color.lerp_to_gamma(Color32::BLACK, 0.65)
    }
}

fn content(ui: &mut Ui, popup: &mut WarningPopup, tz: Option<Tz>, context: &BulletinContext) -> MarginAction {
    let selected = popup.selected.and_then(|i| popup.cards.get(i));
    let compact = ui.ctx().content_rect().width() < 600.0;
    let minimum = if compact { 44.0 } else { 34.0 };
    let inset = if compact { 14 } else { 20 };
    let ended = popup.ended || selected.is_some_and(|card| card.info.expires
        .is_some_and(|expiry| expiry <= Utc::now()));
    let active = popup.live && !ended;
    ui.spacing_mut().item_spacing.y = 0.0;
    let backup = selected.is_some_and(|card| wxdata::alerts::is_map_backup(&card.info));
    let mut action = timeline::navigation(ui, popup.live, ended, backup || context.cached, minimum, inset);
    if let Some(card) = selected {
        if active && card.info.expires.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(15));
        }
        if let Some(bounds) = timeline::actions(ui, card, inset, minimum.max(41.0)) {
            action = MarginAction::ShowArea(bounds);
        }
        egui::ScrollArea::vertical()
            .id_salt((&card.info.id, "map_margin"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(inset, 13))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width().max(1.0));
                        if popup.cards.len() > 1
                            && ui
                                .button(format!("{} overlapping alerts", popup.cards.len()))
                                .clicked()
                        {
                            crate::speech::stop_bulletin();
                            popup.selected = None;
                        }
                        if context.cached {
                            ui.label("Last received bulletin. Check weather.gov for updates while the alert feed reconnects.");
                            ui.add_space(8.);
                        }
                        timeline::body(ui, card, popup.live, ended, tz, context.watch.as_ref());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if popup.cell.is_some() || popup.station.is_some() {
                            ui.separator();
                            ui.strong("Layers at this point");
                            ui.horizontal_wrapped(|ui| {
                                let button = |text| egui::Button::new(text).min_size(egui::vec2(0., minimum));
                                if let Some(cell) = &popup.cell {
                                    if ui.add(button(format!("Cell {}", cell.id))).named("Inspect storm under alert").clicked() {
                                        action = MarginAction::InspectCell;
                                    }
                                }
                                if let Some(station) = &popup.station {
                                    if ui.add(button(format!("Surface obs · {station}"))).named("Inspect station under alert").clicked() {
                                        action = MarginAction::InspectStation;
                                    }
                                }
                            });
                        }
                        official_bulletin(ui, &card.info, card.archive.as_ref(), minimum);
                        if backup { return; }
                        if history::supported(card) {
                            if let Some(selected) = history::show(ui, context.history.as_ref(), minimum, tz) {
                                action = selected;
                            }
                        }
                        if card.selected_for_evidence() {
                            ui.separator();
                            ui.strong("Evidence");
                            for item in &context.evidence { ui.label(item); }
                        }
                        if card.is_watch() || !context.county_groups.is_empty() || context.county_notice.is_some() {
                            ui.separator();
                            ui.strong(if card.is_watch() { "Counties in this watch" } else { "Affected counties" });
                            if let Some(notice) = context.county_notice { ui.weak(notice); }
                            for (state, counties) in &context.county_groups {
                                ui.strong(state);
                                for line in counties { ui.label(line); }
                            }
                        }
                        if card.kind == FeatureKind::Warning && (card.info.sent_at.is_some() || context.changes_on) {
                            let text = if context.changes_on { "Hide changes" } else { "Show changes" };
                            if timeline::disclosure(ui, ph::CLOCK_COUNTER_CLOCKWISE, text, context.changes_on, minimum).clicked() {
                                action = MarginAction::WarningChanges;
                            }
                            for line in &context.change_lines {
                                let color = if line.starts_with("Added ") {
                                    Color32::from_rgb(92, 232, 164)
                                } else if line.starts_with("Removed ") {
                                    Color32::from_rgb(225, 192, 105)
                                } else { ui.visuals().text_color() };
                                ui.label(RichText::new(line).color(color)).named(line);
                            }
                        }
                        if context.remaining_notice.is_some() || !context.remaining_hazards.is_empty() {
                            ui.separator();
                            ui.strong("Other active hazards");
                            if let Some(notice) = &context.remaining_notice { ui.weak(notice); }
                            for (id, event, expiry) in &context.remaining_hazards {
                                let expiry = expiry.map_or_else(|| "Expiration unavailable".to_owned(), |time|
                                    format!("Until {}", crate::timefmt::fmt_date_clock(time, tz)));
                                if ui.add(egui::Button::new(format!("{event} · {expiry}")).min_size(egui::vec2(0.0, minimum)))
                                    .named(event).clicked()
                                {
                                    action = MarginAction::OpenBulletin(id.clone());
                                }
                            }
                        }
                        if card.kind == FeatureKind::Warning && !card.archive_ended() && !popup.ended {
                            if let Some(m) = &card.info.motion {
                                if ui.add(egui::Button::new("Use warning motion").min_size(egui::vec2(0., minimum)))
                                    .named("Use warning motion").clicked() {
                                    action = MarginAction::UseMotion((m.deg + 180.).rem_euclid(360.), m.kt,
                                        m.observed_at, card.info.expires, popup.live);
                                }
                            }
                            let picked = warning_impact(ui, context, minimum);
                            if !matches!(picked, MarginAction::None) { action = picked; }
                        }
                        if popup.live
                            && !popup.ended
                            && card.kind == FeatureKind::Warning
                            && card.info.motion.is_some()
                            && card.info.expires.is_none_or(|expires| expires > chrono::Utc::now())
                            && ui
                                .add(egui::Button::new("Estimate arrival here").min_size(egui::vec2(0.0, minimum)))
                                .named("Estimate arrival here")
                                .clicked()
                        {
                            action = MarginAction::EstimateArrival(card.info.event_key());
                        }
                    });
            });
    } else {
        egui::ScrollArea::vertical()
            .id_salt("overlapping_alerts")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading("Alerts at this point");
                for (i, card) in popup.cards.iter().enumerate() {
                    let timing = if popup.live {
                        countdown(&card.info)
                    } else {
                        card.info.expires.map_or_else(|| "Expiry unavailable".to_owned(), |at|
                            crate::timefmt::fmt_date_clock(at, tz))
                    };
                    let title = crate::ui::alert_facts::statement_subject(&card.info)
                        .map(|topic| format!("{}\n{topic}", card.info.event))
                        .unwrap_or_else(|| card.info.event.clone());
                    let text = format!("{title}\n{timing}");
                    if ui
                        .add_sized([ui.available_width(), 50.0], egui::Button::new(text).wrap())
                        .named(&card.info.event)
                        .clicked()
                    {
                        popup.selected = Some(i);
                    }
                }
            });
    }
    action
}

fn warning_impact(ui: &mut Ui, context: &BulletinContext, minimum: f32) -> MarginAction {
    use crate::app::warning_impact::COVERAGE;
    let Some(result) = &context.impact else {
        if context.impact_pending { ui.weak("Estimating warning exposure…"); }
        else if context.impact_available && ui.add(egui::Button::new("Estimate warning exposure").min_size(egui::vec2(0.0, minimum)))
            .named("Estimate warning exposure").clicked() { return MarginAction::WarningImpact; }
        return MarginAction::None;
    };
    ui.separator();
    ui.strong("Warning exposure");
    ui.weak(COVERAGE);
    let exposure = match result {
        Ok(exposure) => exposure,
        Err(message) => { ui.weak(*message); return MarginAction::None; }
    };
    if exposure.partial { ui.weak("Partial coverage. Estimates and facilities cover the bundled region only."); }
    ui.label(format!("About {} residents · range {}–{}", exposure.estimate, exposure.lower, exposure.upper));
    ui.weak(format!("{} · Area-weighted estimate for partial blocks. The range includes none to all residents of those blocks.",
        exposure.population_vintage));
    if exposure.unmatched_hospitals > 0 {
        ui.weak(format!("{} regional CMS address(es) could not be matched. Hospital coverage may be incomplete.", exposure.unmatched_hospitals));
    }
    let mut action = MarginAction::None;
    for (label, vintage, facilities) in [("Public schools", &exposure.school_vintage, &exposure.schools),
        ("Hospitals", &exposure.hospital_vintage, &exposure.hospitals)]
    {
        egui::CollapsingHeader::new(format!("{label} ({})", facilities.len())).show(ui, |ui| {
            ui.weak(vintage);
            if facilities.is_empty() { ui.weak("No matching locations in the covered footprint."); }
            for (name, point) in facilities {
                let target = format!("Show {name} on map");
                if ui.add_sized([ui.available_width(), minimum], egui::Button::new(format!("{} {name}", ph::MAP_PIN)).wrap())
                    .named(&target).clicked() { action = MarginAction::ShowWarningFacility(*point); }
            }
        });
    }
    action
}

fn official_bulletin(ui: &mut Ui, alert: &AlertInfo, archive: Option<&ArchivedBulletin>, minimum: f32) {
    if wxdata::alerts::is_map_backup(alert) {
        ui.label("NOAA’s backup map can lag behind the alert feed. Full bulletin text is unavailable.");
        let link = ui.hyperlink_to("Check alerts at weather.gov", "https://www.weather.gov/");
        crate::ui::a11y::record_target(&link, "Check alerts at weather.gov");
        return;
    }
    // Keep long source text one tap away. Official instructions and impact stay visible above.
    if let Some(product) = archive.and_then(|archive| archive.product.as_deref()) {
        if let Ok(url) = reqwest::Url::parse_with_params("https://mesonet.agron.iastate.edu/p.php", &[("pid", product)]) {
            crate::ui::a11y::record_target(&ui.hyperlink_to("Open archived NWS bulletin", url.as_str()), "Open archived NWS bulletin");
        }
    }
    let title = if archive.is_some() { "Archive record" } else { "Official bulletin" };
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(), ui.make_persistent_id(("official_bulletin", &alert.id)), false,
    );
    let response = timeline::disclosure(ui, ph::FILE_TEXT, title, state.is_open(), minimum);
    crate::ui::a11y::record_target(&response, if archive.is_some() { "Open warning archive record" } else { "Open alert bulletin" });
    if response.clicked() { state.toggle(ui); }
    state.show_body_unindented(ui, |ui| {
        if let Some(source) = &alert.provenance {
            ui.weak(&source.distribution);
        }
        if !alert.headline.trim().is_empty() && alert.headline != alert.event {
            ui.strong(&alert.headline);
        }
        if !alert.description.trim().is_empty() {
            ui.add(egui::Label::new(&alert.description).wrap());
        } else {
            ui.weak("The source did not include bulletin text.");
        }
        if !alert.instruction.trim().is_empty() {
            ui.add(egui::Label::new(&alert.instruction).wrap());
        }
    });
}

/// Read an actual CAP IMPACT/IMPACTS section. Keep other claims in the official text.
fn impact_excerpt(text: &str) -> Option<&str> {
    let mut start = None;
    let mut end = 0;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if start.is_some() && (trimmed.trim().is_empty() || trimmed.starts_with('*')) {
            break;
        }
        if start.is_none() {
            let field = trimmed.strip_prefix('*').unwrap_or(trimmed).trim_start();
            if let Some(value) = field
                .strip_prefix("IMPACTS...")
                .or_else(|| field.strip_prefix("IMPACT..."))
            {
                start = Some(offset + line.len() - value.len());
            }
        }
        offset += line.len();
        end = offset;
    }
    start
        .map(|start| text[start..end].trim())
        .filter(|impact| !impact.is_empty())
}

/// "Expires in N min" / "Expires in H h M min" / "EXPIRED" from the alert expiry.
pub(crate) fn countdown(a: &AlertInfo) -> String {
    let Some(exp) = a.expires else {
        return "No expiry".into();
    };
    time_left(exp).map_or_else(|| "EXPIRED".into(), |left| format!("Expires in {left}"))
}

fn time_left(exp: DateTime<Utc>) -> Option<String> {
    let remaining = exp - Utc::now();
    if remaining <= chrono::Duration::zero() {
        return None;
    }
    Some(match remaining.num_minutes() {
        0 => "<1 min".into(),
        minutes @ 1..60 => format!("{minutes} min"),
        minutes => format!("{}h {}m", minutes / 60, minutes % 60),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_panel_exposes_actions_without_an_intermediate_preview() {
        for (event, kind, width, live) in [
            ("Special Marine Warning", FeatureKind::Warning, 1_280.0, true),
            ("Winter Weather Advisory", FeatureKind::Advisory, 1_280.0, true),
            ("Tornado Watch", FeatureKind::Watch, 1_280.0, true),
            ("Severe Thunderstorm Watch", FeatureKind::WatchBox, 390.0, true),
            ("Special Weather Statement", FeatureKind::Statement, 390.0, true),
            ("Special Weather Statement", FeatureKind::Statement, 390.0, false),
        ] {
            let ctx = egui::Context::default();
            let can_estimate = kind == FeatureKind::Warning;
            let mut popup = WarningPopup {
                live,
                cell: None,
                station: None,
                ended: false,
                selected: Some(0),
                cards: vec![WarnCard {
                    bounds: Some((0.0, 0.0, 0.1, 0.1)),
                    kind,
                    archive: None,
                    info: AlertInfo {
                        id: event.into(),
                        event: event.into(),
                        headline: "Issued by NWS".into(),
                        area: "Sample area".into(),
                        description: "Official sample bulletin text.".into(),
                        instruction: "Sample preparedness instructions.".into(),
                        provenance: None,
                        timing: None,
                        sent_at: None,
                        expires: Some(chrono::Utc::now() + chrono::Duration::hours(1)),
                        max_hail_in: None,
                        max_wind: None,
                        tornado_detection: None,
                        damage_threat: None,
                        source: None,
                        motion: can_estimate.then(|| {
                            wxdata::alerts::parse_motion(
                                "2026-12-05T22:30:00Z...storm...234DEG...52KT...3540,9012",
                            )
                            .unwrap()
                        }),
                        references: Vec::new(),
                        statement_headline: None,
                        county_codes: Vec::new(), nws_inline: false,
                        vtec: None,
                    },
                }],
            };
            let mut labels = String::new();
            for _ in 0..3 {
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 800.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let before = ui.available_width();
                        let (action, sheet) = show(ui, &mut popup, None, &BulletinContext::default());
                        assert!(matches!(action, MarginAction::None));
                        if let Some(sheet) = sheet {
                            assert_eq!(ui.available_width(), before);
                            assert!(sheet.top() > 240.0);
                        } else {
                            assert!(ui.available_width() < before - 290.0);
                        }
                    },
                );
                labels = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => {
                            Some(t.galley.job.text.as_str())
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            assert!(labels.contains(event), "{labels}");
            assert!(!labels.contains("Open full bulletin"), "{labels}");
            assert!(labels.contains("Official bulletin"), "{labels}");
            assert!(
                labels.contains("Sample preparedness instructions."),
                "{labels}"
            );
            assert_eq!(labels.contains(" left"), live, "{labels}");
            assert_eq!(labels.contains("Archive"), !live, "{labels}");
            assert!(labels.contains("Bulletin expires"), "{labels}");
            assert!(!labels.contains("Estimate warning exposure"), "{labels}");
            assert!(labels.contains("Show on map"), "{labels}");
            assert!(labels.contains("Read aloud"), "{labels}");
            assert_eq!(labels.contains("Estimate arrival here"), can_estimate, "{labels}");
        }
    }

    #[test]
    fn default_statement_panel_shows_the_weather_before_times_and_areas() {
        for subject in [Some("Light snow possible by morning"), None] {
            let feed = serde_json::json!({
                "type": "Feature",
                "properties": {
                    "id": "sps", "event": "Special Weather Statement",
                    "headline": "Special Weather Statement issued by NWS Morristown TN",
                    "parameters": {"NWSheadline": subject.as_slice()},
                    "description": "Snow showers are possible tonight.",
                    "areaDesc": "Scott; Campbell",
                    "expires": Utc::now() + chrono::Duration::hours(1)
                },
                "geometry": {"type": "Polygon", "coordinates": [[[0,0],[1,0],[1,1],[0,0]]]}
            });
            let features = wxdata::alerts::parse_alerts(&feed.to_string()).unwrap();
            let card = WarnCard::for_id(&features, "sps", true).unwrap();
            for width in [390., 1280.] {
                let mut popup = WarningPopup::new(vec![card.clone()], true);
                let ctx = egui::Context::default();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.))),
                    ..Default::default()
                };
                let mut render = |ui: &mut Ui| {
                    show(ui, &mut popup, None, &BulletinContext::default());
                };
                // Let egui size the phone sheet before inspecting its visible text.
                let _ = ctx.run_ui(input.clone(), &mut render);
                let output = ctx.run_ui(input, render);
                let visible = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => Some(t.galley.job.text.as_str()),
                    _ => None,
                }).collect::<Vec<_>>().join("\n");
                let topic = subject.unwrap_or("Snow showers are possible tonight");
                let title = visible.find(topic).expect("visible statement subject");
                assert!(title < visible.find("Bulletin expires").unwrap(), "{visible}");
                assert!(title < visible.find("Scott, Campbell").unwrap(), "{visible}");
            }
        }
    }

    #[test]
    fn impact_summary_only_uses_an_explicit_impact_block() {
        let bulletin = "* WHAT...Heavy snow.\n\n* IMPACTS...Travel may be difficult.\nRoads may be closed.\n* WHEN...Tonight.";
        assert_eq!(
            impact_excerpt(bulletin),
            Some("Travel may be difficult.\nRoads may be closed.")
        );
        assert_eq!(
            impact_excerpt("IMPACT...Hail could damage roofs.\n\nSOURCE...Radar."),
            Some("Hail could damage roofs.")
        );
        assert_eq!(
            impact_excerpt("Travel may be difficult.\n\n* WHEN...Tonight."),
            None
        );
    }

    #[test]
    fn covered_exposure_button_fits_its_label() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(300.0);
            let context = BulletinContext { impact_available: true, ..Default::default() };
            warning_impact(ui, &context, 44.0);
        });
        let label = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Estimate warning exposure" => Some(&text.galley),
            _ => None,
        }).expect("A covered warning offers an exposure estimate");
        assert_eq!(label.rows.len(), 1);
        assert!(label.size().x > 80.0);
    }

    #[test]
    fn overlapping_alerts_put_the_highest_priority_first() {
        let card = |event: &str| WarnCard {
            bounds: None,
            kind: FeatureKind::Warning,
            archive: None,
            info: AlertInfo {
                event: event.into(),
                id: event.into(),
                headline: String::new(),
                area: String::new(),
                description: String::new(),
                instruction: String::new(),
                provenance: None,
                timing: None,
                sent_at: None,
                expires: None,
                max_hail_in: None,
                max_wind: None,
                tornado_detection: None,
                damage_threat: None,
                source: None,
                motion: None,
                references: Vec::new(),
                statement_headline: None,
                county_codes: Vec::new(), nws_inline: false,
                vtec: None,
            },
        };
        let mut cards = vec![card("Flood Advisory"), card("Tornado Warning")];
        sort_cards(&mut cards);
        assert_eq!(cards[0].info.event, "Tornado Warning");
    }
}
