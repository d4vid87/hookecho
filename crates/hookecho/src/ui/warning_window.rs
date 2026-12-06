//! Map Margin places the bulletin beside the radar on desktop and at the bottom on phones.

use egui::{Color32, Frame, Margin, RichText, Ui};
use egui_phosphor::regular as ph;
use wxdata::overlay::{AlertInfo, FeatureKind, GeoFeature};
use wxdata::tz::Tz;

use crate::ui::{a11y::Named as _, m3, style};

type Bounds = (f64, f64, f64, f64);

pub struct WarnCard {
    pub info: AlertInfo,
    color: [u8; 4],
    bounds: Option<Bounds>,
    kind: FeatureKind,
}

impl WarnCard {
    pub(crate) fn from_feature(feature: &GeoFeature) -> Option<Self> {
        Some(Self {
            info: feature.alert.as_ref()?.clone(),
            color: feature.stroke,
            bounds: feature.bbox(),
            kind: feature.kind,
        })
    }
}

pub(crate) enum AlertMargin {
    Directory,
    Bulletin(WarningPopup),
}

pub struct WarningPopup {
    pub cards: Vec<WarnCard>,
    pub selected: Option<usize>,
    pub(crate) live: bool,
    pub(crate) ended: bool,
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
    OpenBulletin(String),
    EstimateArrival(String),
    AlertControls,
}

pub(crate) fn show(
    root: &mut Ui,
    popup: &mut WarningPopup,
    tz: Option<Tz>,
) -> (MarginAction, Option<egui::Rect>) {
    surface(root, |ui| content(ui, popup, tz))
}

pub(crate) struct AlertListEntry {
    id: String,
    event: String,
    area: String,
    expires: Option<chrono::DateTime<chrono::Utc>>,
    place: Option<(usize, String, bool)>,
    message: Option<String>,
    color: [u8; 4],
    kind: FeatureKind,
}

impl AlertListEntry {
    pub(crate) fn new(
        row: crate::ui::alert_panel::Row<'_>,
        place: Option<(usize, &crate::settings::Marker)>,
        cue: Option<&str>,
    ) -> Self {
        let home = place.is_some_and(|(_, marker)| marker.home);
        let message = cue.or_else(|| (home && row.kind == FeatureKind::Warning)
            .then(|| row.info.instruction.split("\n\n").next().unwrap_or_default().trim())
            .filter(|text| !text.is_empty() && text.chars().count() <= 160));
        Self {
            id: row.info.id.clone(),
            event: row.info.event.clone(),
            area: row.info.area.clone(),
            expires: row.info.expires,
            place: place.map(|(i, marker)| (i, marker.name.clone(), marker.home)),
            message: message.map(str::to_owned),
            color: row.color,
            kind: row.kind,
        }
    }
}

pub(crate) fn directory(
    root: &mut Ui,
    entries: &[AlertListEntry],
    archive: bool,
    notice: Option<&str>,
    tz: Option<Tz>,
) -> (MarginAction, Option<egui::Rect>) {
    surface(root, |ui| {
        let mut action = MarginAction::None;
        let minimum = if ui.ctx().content_rect().width() < 600.0 {
            44.0
        } else {
            30.0
        };
        Frame::new()
            .fill(band_fill(ui))
            .inner_margin(12)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Weather alerts");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_sized([minimum, minimum], egui::Button::new(ph::X))
                            .named("Close alert panel")
                            .clicked()
                        {
                            action = MarginAction::Close;
                        }
                    });
                });
                ui.weak(if archive {
                    "Saved places and map · archive scan"
                } else {
                    "Saved places and map · live feed"
                });
            });
        Frame::new().inner_margin(10).show(ui, |ui| {
            ui.spacing_mut().interact_size.y = minimum;
            let id = ui.make_persistent_id("margin_alert_kind");
            let mut filter = ui
                .ctx()
                .data_mut(|d| d.get_temp::<Option<FeatureKind>>(id).flatten());
            ui.horizontal_wrapped(|ui| {
                for (kind, label) in [
                    (None, "All"),
                    (Some(FeatureKind::Warning), "Warning"),
                    (Some(FeatureKind::Watch), "Watch"),
                    (Some(FeatureKind::Advisory), "Advisory"),
                ] {
                    ui.selectable_value(&mut filter, kind, label).named(label);
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(id, filter));
            if ui
                .button("Alert search & controls")
                .named("Alert search & controls")
                .clicked()
            {
                action = MarginAction::AlertControls;
            }
            if let Some(notice) = notice {
                ui.weak(notice);
            }
            let now = chrono::Utc::now();
            let mut shown = 0;
            let mut group = None;
            let mut next_expiry = None;
            egui::ScrollArea::vertical()
                .id_salt(("margin_alerts", filter.map(|f| f.z())))
                .show(ui, |ui| {
                    for row in entries {
                        if filter.is_some_and(|f| {
                            f != row.kind
                                && !(f == FeatureKind::Watch && row.kind == FeatureKind::WatchBox)
                        }) {
                            continue;
                        }
                        if !archive && row.expires.is_some_and(|expires| expires <= now) {
                            continue;
                        }
                        if let Some(expires) = row.expires.filter(|_| !archive) {
                            next_expiry = Some(next_expiry.map_or(expires, |next: chrono::DateTime<chrono::Utc>| next.min(expires)));
                        }
                        let place_index = row.place.as_ref().map(|(index, _, _)| *index);
                        if group != Some(place_index) {
                            group = Some(place_index);
                            if shown != 0 { ui.add_space(8.0); }
                            let heading = row.place.as_ref()
                                .map_or("Elsewhere on the map", |(_, name, _)| name.as_str());
                            ui.label(RichText::new(heading).strong());
                            ui.separator();
                        }
                        shown += 1;
                        if directory_row(ui, row, tz, minimum, now) {
                            action = MarginAction::OpenBulletin(row.id.clone());
                        }
                    }
                    if shown == 0 && notice.is_none() {
                        ui.weak(if archive {
                            "No matching archived alerts for these places or this view."
                        } else {
                            "No matching alerts for these places or this view."
                        });
                    }
                });
            if let Some(delay) = next_expiry.and_then(|at| (at - now).to_std().ok()) {
                ui.ctx().request_repaint_after(delay);
            }
        });
        action
    })
}

fn directory_row(
    ui: &mut Ui, row: &AlertListEntry, tz: Option<Tz>, minimum: f32, now: chrono::DateTime<chrono::Utc>,
) -> bool {
    let until = row.expires.map_or_else(
        || "End time unavailable".into(),
        |at| {
            let same_day = tz.map_or_else(
                || at.date_naive() == now.date_naive(),
                |tz| at.with_timezone(&tz).date_naive() == now.with_timezone(&tz).date_naive(),
            );
            let at = if same_day {
                crate::timefmt::fmt_clock(at, tz, false)
            } else {
                crate::timefmt::fmt_date_clock(at, tz)
            };
            format!("Until {at}")
        },
    );
    let area = if row.area.is_empty() { "Area unavailable" } else { &row.area };
    let is_home_warning = row.place.as_ref().is_some_and(|(_, _, home)| *home)
        && row.kind == FeatureKind::Warning;
    let mut text = egui::text::LayoutJob::default();
    let title = egui::TextFormat {
        font_id: egui::FontId::proportional(if is_home_warning { 18.0 } else { 15.0 }),
        color: ui.visuals().strong_text_color(),
        ..Default::default()
    };
    text.append(&row.event, 0.0, title);
    text.append(&format!("
{area}
{until}"), 0.0, egui::TextFormat {
        font_id: egui::FontId::proportional(13.0),
        color: ui.visuals().text_color(),
        ..Default::default()
    });
    if let Some(message) = &row.message {
        text.append(&format!("
{message}"), 0.0, egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color: ui.visuals().strong_text_color(),
            ..Default::default()
        });
    }
    let mut button = egui::Button::new(text).wrap()
        .frame(is_home_warning)
        .min_size(egui::vec2(ui.available_width(), minimum));
    if is_home_warning {
        button = button.fill(band_fill(ui)).stroke(egui::Stroke::new(1.0, category_color(ui, row.color)));
    }
    let name = format!("{} · {area} · {until}", row.event);
    let clicked = ui.add(button).named(&name).clicked();
    if !is_home_warning { ui.separator(); }
    clicked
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

fn band_fill(ui: &Ui) -> Color32 {
    let visual = ui.visuals();
    let tint = if visual.dark_mode {
        Color32::from_rgba_unmultiplied(96, 153, 190, 36)
    } else {
        Color32::from_rgba_unmultiplied(47, 88, 124, 24)
    };
    m3::blend(visual.panel_fill, tint).to_opaque()
}

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(style::FONT_SM).strong().weak());
}

fn group_label(kind: FeatureKind) -> (&'static str, &'static str) {
    match kind {
        FeatureKind::Warning => ("WARNING", ph::WARNING),
        FeatureKind::Watch | FeatureKind::WatchBox => ("WATCH", ph::CLOCK),
        FeatureKind::Advisory => ("ADVISORY", ph::INFO),
        _ => ("BULLETIN", ph::INFO),
    }
}

fn category_color(ui: &Ui, color: [u8; 4]) -> Color32 {
    let color = Color32::from_rgb(color[0], color[1], color[2]);
    if ui.visuals().dark_mode {
        m3::blend(color, Color32::from_white_alpha(100))
    } else {
        m3::blend(color, Color32::from_black_alpha(165))
    }
}

fn content(ui: &mut Ui, popup: &mut WarningPopup, tz: Option<Tz>) -> MarginAction {
    let mut action = MarginAction::None;
    let selected = popup.selected.and_then(|i| popup.cards.get(i));
    let category = selected.map(|card| {
        let (label, glyph) = group_label(card.kind);
        (format!("{glyph}  {label}"), category_color(ui, card.color))
    });
    let compact = ui.ctx().content_rect().width() < 600.0;
    let minimum = if compact { 44.0 } else { 30.0 };
    let available = ui.available_size_before_wrap();
    let inset = if compact { 14 } else { 18 };
    Frame::new()
        .fill(band_fill(ui))
        .inner_margin(Margin::symmetric(inset, 12))
        .show(ui, |ui| {
            ui.set_width((available.x - 2.0 * f32::from(inset)).max(1.0));
            ui.horizontal(|ui| {
                if let Some((text, color)) = &category {
                    ui.label(
                        RichText::new(text)
                            .size(style::FONT_SM)
                            .strong()
                            .color(*color),
                    );
                } else {
                    caption(ui, "WEATHER ALERTS");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized([minimum, minimum], egui::Button::new(ph::X))
                        .named("Close alert panel")
                        .clicked()
                    {
                        action = MarginAction::Close;
                    }
                    if ui
                        .add_sized([0.0, minimum], egui::Button::new("‹ All alerts"))
                        .named("All alerts")
                        .clicked()
                    {
                        action = MarginAction::AllAlerts;
                    }
                });
            });
            let title = selected.map_or("Alerts at this point", |card| &card.info.event);
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .size(if compact { 26.0 } else { 30.0 })
                        .strong(),
                )
                .wrap(),
            );
            if popup.live {
                let ended = popup.ended || selected.is_some_and(|card| card.info.expires
                    .is_some_and(|expiry| expiry <= chrono::Utc::now()));
                ui.weak(if ended { "No longer active in the live feed" } else { "Live bulletin" });
            }
            if let Some(source) = selected.and_then(|card| card.info.provenance.as_ref()) {
                ui.label(
                    RichText::new(match &source.issuer {
                        Some(issuer) if issuer != &source.distribution => {
                            format!("{issuer} · {}", source.distribution)
                        }
                        _ => source.distribution.clone(),
                    })
                    .small()
                    .weak(),
                );
            }
        });
    if let Some(card) = selected {
        if card
            .info
            .expires
            .is_some_and(|expires| expires > chrono::Utc::now())
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(15));
        }
        let reading = crate::speech::reading_bulletin();
        if reading {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        let has_text =
            !card.info.description.trim().is_empty() || !card.info.instruction.trim().is_empty();
        let footer = minimum + 20.0;
        let height = (available.y - (ui.cursor().top() - ui.max_rect().top()) - footer).max(0.0);
        egui::ScrollArea::vertical()
            .id_salt((&card.info.id, "map_margin"))
            .max_height(height)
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
                        bulletin_body(ui, &card.info, tz);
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
        Frame::new()
            .fill(band_fill(ui))
            .inner_margin(Margin::symmetric(inset, 7))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(bounds) = card.bounds {
                        if ui
                            .add_sized(
                                [0.0, minimum],
                                egui::Button::new(format!("{} Show on map", ph::MAP_PIN)),
                            )
                            .named("Show on map")
                            .clicked()
                        {
                            action = MarginAction::ShowArea(bounds);
                        }
                    }
                    let label = if reading {
                        "Stop reading"
                    } else {
                        "Read aloud"
                    };
                    if has_text
                        && ui
                            .add_sized(
                                [0.0, minimum],
                                egui::Button::new(format!("{} {label}", ph::SPEAKER_HIGH)),
                            )
                            .named(label)
                            .clicked()
                    {
                        if reading {
                            crate::speech::stop_bulletin();
                        } else {
                            crate::speech::read_bulletin(format!(
                                "{}. {}. {}\n{}",
                                card.info.event,
                                card.info.area,
                                card.info.description,
                                card.info.instruction
                            ));
                        }
                    }
                });
            });
    } else {
        egui::ScrollArea::vertical()
            .id_salt("overlapping_alerts")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, card) in popup.cards.iter().enumerate() {
                    let text = format!("{}\n{}", card.info.event, countdown(&card.info));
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

fn bulletin_body(ui: &mut Ui, alert: &AlertInfo, tz: Option<Tz>) {
    caption(ui, "AFFECTED AREA");
    ui.label(if alert.area.is_empty() {
        "Affected area unavailable"
    } else {
        &alert.area
    });

    if !alert.instruction.trim().is_empty() {
        ui.add_space(8.0);
        caption(ui, "PREPAREDNESS ACTIONS");
        ui.label(&alert.instruction);
    }

    let mut measurements = Vec::new();
    if let Some(hail) = alert.max_hail_in {
        measurements.push((format!("{hail:.2} in"), "Hail"));
    }
    if let Some(wind) = &alert.max_wind {
        measurements.push((wind.clone(), "Wind"));
    }
    if let Some(detection) = &alert.tornado_detection {
        measurements.push((detection.clone(), "Tornado detection"));
    }
    if let Some(damage) = &alert.damage_threat {
        measurements.push((damage.clone(), "Damage threat"));
    }
    if !measurements.is_empty() {
        ui.add_space(7.0);
        Frame::new()
            .fill(band_fill(ui))
            .corner_radius(style::RADIUS_SM)
            .inner_margin(9)
            .show(ui, |ui| {
                ui.columns(2, |columns| {
                    for (i, (value, label)) in measurements.iter().enumerate() {
                        let column = &mut columns[i % 2];
                        column.label(RichText::new(value).strong().size(style::FONT_LG));
                        column.small(*label);
                    }
                });
            });
    }

    ui.add_space(8.0);
    caption(ui, "TIMING");
    if let Some(sent_at) = alert.sent_at {
        ui.label(format!(
            "Issued {}",
            crate::timefmt::fmt_date_clock(sent_at, tz)
        ));
    }
    if let Some(expires) = alert.expires {
        ui.label(format!(
            "Until {} · {}",
            crate::timefmt::fmt_date_clock(expires, tz),
            countdown(alert)
        ));
    } else {
        ui.weak("Expiry unavailable");
    }
    if let Some(impact) = impact_excerpt(&alert.description) {
        ui.add_space(8.0);
        Frame::new()
            .fill(band_fill(ui))
            .corner_radius(style::RADIUS_SM)
            .inner_margin(9)
            .show(ui, |ui| {
                caption(ui, "EXPECTED IMPACT");
                ui.label(impact);
            });
    }
    ui.add_space(8.0);
    ui.separator();
    // Keep long source text one tap away. Official instructions and impact stay visible above.
    let disclosure = egui::CollapsingHeader::new("Official bulletin")
        .id_salt(&alert.id)
        .show(ui, |ui| {
            if !alert.headline.trim().is_empty() && alert.headline != alert.event {
                ui.strong(&alert.headline);
            }
            if !alert.description.trim().is_empty() {
                ui.add(egui::Label::new(&alert.description).wrap());
            } else {
                ui.weak("The source did not include bulletin text.");
            }
        });
    crate::ui::a11y::record_target(&disclosure.header_response, "Open alert bulletin");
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
    let secs = (exp - chrono::Utc::now()).num_seconds();
    if secs <= 0 {
        return "EXPIRED".into();
    }
    let mins = secs / 60;
    if mins >= 60 {
        format!("Expires in {}h {}m", mins / 60, mins % 60)
    } else {
        format!("Expires in {mins} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_and_statements_expose_actions_when_the_bulletin_is_collapsed() {
        for (event, kind, width) in [
            ("Special Marine Warning", FeatureKind::Warning, 1_280.0),
            ("Special Weather Statement", FeatureKind::Statement, 390.0),
        ] {
            let ctx = egui::Context::default();
            let can_estimate = kind == FeatureKind::Warning;
            let mut popup = WarningPopup {
                live: can_estimate,
                ended: false,
                selected: Some(0),
                cards: vec![WarnCard {
                    color: [240, 160, 60, 255],
                    bounds: Some((0.0, 0.0, 0.1, 0.1)),
                    kind,
                    info: AlertInfo {
                        id: event.into(),
                        event: event.into(),
                        headline: "Issued by NWS".into(),
                        area: "Sample area".into(),
                        description: "Official sample bulletin text.".into(),
                        instruction: "Sample preparedness instructions.".into(),
                        provenance: None,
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
                        nws_inline: false,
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
                        let (action, sheet) = show(ui, &mut popup, None);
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
            assert!(labels.contains("Official bulletin"), "{labels}");
            assert!(
                labels.contains("Sample preparedness instructions."),
                "{labels}"
            );
            assert!(labels.contains("Expires"), "{labels}");
            assert!(labels.contains("Show on map"), "{labels}");
            assert!(labels.contains("Read aloud"), "{labels}");
            assert_eq!(labels.contains("Estimate arrival here"), can_estimate, "{labels}");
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
    fn overlapping_alerts_put_the_highest_priority_first() {
        let card = |event: &str| WarnCard {
            color: [255; 4],
            bounds: None,
            kind: FeatureKind::Warning,
            info: AlertInfo {
                event: event.into(),
                id: event.into(),
                headline: String::new(),
                area: String::new(),
                description: String::new(),
                instruction: String::new(),
                provenance: None,
                sent_at: None,
                expires: None,
                max_hail_in: None,
                max_wind: None,
                tornado_detection: None,
                damage_threat: None,
                source: None,
                motion: None,
                references: Vec::new(),
                nws_inline: false,
                vtec: None,
            },
        };
        let mut cards = vec![card("Flood Advisory"), card("Tornado Warning")];
        sort_cards(&mut cards);
        assert_eq!(cards[0].info.event, "Tornado Warning");
    }
}
