//! The list opens on current warnings. Search and history never change map filters.
use super::*;
use egui::{Align2, Button, FontId, Stroke, vec2};
use std::time::Duration;

pub(crate) struct DirectoryContext {
    pub archive: bool,
    pub notice: Option<String>,
    pub updated: Option<Duration>,
    pub saved: usize,
    pub just_opened: bool,
}

#[derive(Default, Clone, PartialEq)]
struct Filters {
    kind: Option<FeatureKind>,
    search: Option<String>,
}

const KINDS: [(Option<FeatureKind>, &str); 4] = [
    (None, "All"),
    (Some(FeatureKind::Warning), "Warning"),
    (Some(FeatureKind::Watch), "Watch"),
    (Some(FeatureKind::Advisory), "Advisory"),
];

fn category(kind: FeatureKind) -> FeatureKind {
    if kind == FeatureKind::WatchBox {
        FeatureKind::Watch
    } else {
        kind
    }
}

impl AlertListEntry {
    fn current(&self, archive: bool, now: DateTime<Utc>) -> bool {
        archive || self.expires.is_none_or(|at| at > now)
    }

    fn matches(&self, kind: Option<FeatureKind>, query: &str) -> bool {
        kind.is_none_or(|k| k == category(self.kind))
            && (query.is_empty()
                || self.event.to_lowercase().contains(query)
                || self.area.to_lowercase().contains(query)
                || self.place.as_ref().is_some_and(|(name, home)| {
                    name.to_lowercase().contains(query) || *home && "home".contains(query)
                }))
    }

    fn timing(&self, tz: Option<Tz>, now: DateTime<Utc>, archive: bool) -> (String, String) {
        let Some(at) = self.expires else {
            return ("End time unavailable".into(), String::new());
        };
        let today = tz.map_or_else(
            || at.date_naive() == now.date_naive(),
            |tz| at.with_timezone(&tz).date_naive() == now.with_timezone(&tz).date_naive(),
        );
        let until = if !archive && today {
            crate::timefmt::fmt_clock(at, tz, false)
        } else {
            crate::timefmt::fmt_date_clock(at, tz)
        };
        let secs = (at - now).num_seconds();
        let left = if archive {
            String::new()
        } else if secs < 60 {
            "<1 min left".into()
        } else if secs < 3600 {
            format!("{} min left", secs / 60)
        } else {
            format!("{} left", crate::app::humanize(secs))
        };
        (format!("Until {until}"), left)
    }
}

fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        crate::theme::glacier::ACCENT
    } else {
        Color32::from_rgb(24, 78, 147)
    }
}

fn tone(ui: &Ui, color: Color32, amount: f32) -> Color32 {
    ui.visuals()
        .panel_fill
        .to_opaque()
        .lerp_to_gamma(color, amount)
}

fn icon_button(ui: &mut Ui, icon: &str, name: &str, active: bool, size: f32) -> bool {
    let ink = if active {
        accent(ui)
    } else {
        ui.visuals().strong_text_color()
    };
    let button = Button::new(RichText::new(icon).size(20.).color(ink))
        .corner_radius(9)
        .fill(tone(ui, ink, if active { 0.20 } else { 0.06 }))
        .stroke(Stroke::new(
            1.,
            tone(ui, ink, if active { 0.6 } else { 0.15 }),
        ));
    ui.add_sized([size, size], button).named(name).clicked()
}

fn tabs(ui: &mut Ui, counts: [usize; 4], filter: &mut Option<FeatureKind>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let w = ((ui.available_width() - 12.) / 4.).floor();
        for ((kind, label), count) in KINDS.into_iter().zip(counts) {
            let selected = *filter == kind;
            let (rect, response) = ui.allocate_exact_size(vec2(w, 58.), egui::Sense::click());
            let response = response
                .named_toggle(label, selected)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    response.enabled(),
                    selected,
                    format!("{label}, {count}"),
                )
            });
            let hover = response.hovered() || response.has_focus();
            let color = if count > 0 && kind == Some(FeatureKind::Warning) {
                category_color(ui, [255, 24, 0, 255])
            } else {
                accent(ui)
            };
            let ink = if selected || hover || kind == Some(FeatureKind::Warning) && count > 0 {
                color
            } else {
                ui.visuals().strong_text_color()
            };
            let p = ui.painter_at(rect);
            p.rect(
                rect,
                9,
                tone(
                    ui,
                    color,
                    if selected {
                        0.19
                    } else if hover {
                        0.12
                    } else {
                        0.055
                    },
                ),
                Stroke::new(
                    1.,
                    if selected || hover {
                        color
                    } else {
                        tone(ui, color, 0.15)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            p.text(
                rect.center() - vec2(0., 9.),
                Align2::CENTER_CENTER,
                count.to_string(),
                FontId::proportional(20.),
                ink,
            );
            p.text(
                rect.center() + vec2(0., 13.),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(if w < 69. { 11. } else { 12. }),
                ui.visuals().strong_text_color(),
            );
            if response.clicked() {
                *filter = kind;
            }
        }
    });
}

pub(crate) fn directory(
    root: &mut Ui,
    entries: &[AlertListEntry],
    context: DirectoryContext,
    tz: Option<Tz>,
    activity: Option<&WarningActivity>,
) -> (MarginAction, Option<egui::Rect>) {
    surface(root, |ui| {
        let narrow = ui.available_width() < 345.;
        let touch = ui.ctx().content_rect().width() < 600.;
        let size = if touch { 44. } else { 36. };
        let pad = if narrow { 10 } else { 14 };
        let mut action = MarginAction::None;
        let id = ui.make_persistent_id("alert_directory");
        let mut filters = if context.just_opened {
            Filters::default()
        } else {
            ui.data(|d| d.get_temp::<Filters>(id)).unwrap_or_default()
        };
        let previous = filters.clone();
        let now = Utc::now();
        let mut counts = [0; 4];
        let mut expiry = None;
        for row in entries.iter().filter(|r| r.current(context.archive, now)) {
            counts[0] += 1;
            if let Some(i) = KINDS
                .iter()
                .position(|(k, _)| *k == Some(category(row.kind)))
            {
                counts[i] += 1;
            }
            if let Some(at) = row.expires.filter(|_| !context.archive) {
                expiry = Some(expiry.map_or(at, |first: DateTime<Utc>| first.min(at)));
            }
        }
        if !context.archive {
            let delay = expiry
                .and_then(|at| (at - now).to_std().ok())
                .unwrap_or(Duration::MAX);
            ui.ctx()
                .request_repaint_after(delay.min(Duration::from_secs(30)));
        }

        ui.spacing_mut().item_spacing = vec2(6., 0.);
        Frame::new()
            .inner_margin(Margin::symmetric(pad, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.));
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), size),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let title = if activity.is_some() {
                            "Warning history"
                        } else if context.archive {
                            "Archived alerts"
                        } else {
                            "Weather alerts"
                        };
                        ui.heading(
                            RichText::new(title)
                                .size(if narrow { 20. } else { 23. })
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, ph::X, "Close alert panel", false, size) {
                                action = MarginAction::Close;
                            }
                            if activity.is_none()
                                && (counts[0] != 0 || filters.search.is_some())
                                && icon_button(
                                    ui,
                                    ph::MAGNIFYING_GLASS,
                                    "Search alerts",
                                    filters.search.is_some(),
                                    size,
                                )
                            {
                                filters.search = if filters.search.is_none() {
                                    Some(String::new())
                                } else {
                                    None
                                };
                            }
                        });
                    },
                );
                ui.add_space(4.);
                if activity.is_some() {
                    return;
                }
                let status = if context.archive {
                    "Archive scan".into()
                } else {
                    let minutes = context.updated.unwrap_or_default().as_secs() / 60;
                    if minutes == 0 {
                        "Just updated".into()
                    } else {
                        format!("Updated {minutes}m ago")
                    }
                };
                let scope = match context.saved {
                    0 => "Map view".into(),
                    1 => "Map + 1 place".into(),
                    n => format!("Map + {n} places"),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}  {scope}", ph::MAP_TRIFOLD))
                            .size(13.)
                            .color(accent(ui)),
                    );
                    if context.notice.is_none() {
                        ui.label(RichText::new(format!(" ·  {status}")).size(13.));
                    }
                });
                ui.add_space(13.);
                tabs(ui, counts, &mut filters.kind);
                if let Some(query) = &mut filters.search {
                    ui.add_space(9.);
                    let edit = egui::TextEdit::singleline(query)
                        .hint_text("Search event, area or place")
                        .font(FontId::proportional(15.))
                        .desired_width(f32::INFINITY)
                        .frame(
                            Frame::new()
                                .corner_radius(8)
                                .fill(ui.visuals().extreme_bg_color)
                                .inner_margin(Margin::symmetric(11, 10))
                                .stroke(Stroke::new(1., tone(ui, accent(ui), 0.55))),
                        );
                    let response = ui.add(edit);
                    if previous.search.is_none() {
                        response.request_focus();
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::TextEdit,
                            response.enabled(),
                            "Search event, area or place",
                        )
                    });
                    crate::ui::a11y::record_target(&response, "Filter alerts");
                }
            });

        Frame::new()
            .inner_margin(Margin::symmetric(pad, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.));
                ui.spacing_mut().item_spacing.y = 8.;
                if let Some(activity) = activity {
                    let back = Button::new((ph::CARET_LEFT, "Back to alert list"))
                        .min_size(vec2(ui.available_width(), size));
                    if ui.add(back).named("Back to alert list").clicked() {
                        action = MarginAction::WarningActivity;
                    }
                    if let Some(card) = warning_activity(ui, activity, tz) {
                        action = MarginAction::OpenArchiveBulletin(Box::new(card));
                    }
                    return;
                }

                let query = filters
                    .search
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                let filtered = filters.kind.is_some() || !query.is_empty();
                let mut list = egui::ScrollArea::vertical()
                    .id_salt("directory_results")
                    .auto_shrink([false, true])
                    .min_scrolled_height(50.);
                if previous != filters || context.just_opened {
                    list = list.vertical_scroll_offset(0.);
                }
                list.show(ui, |ui| {
                    ui.set_width(ui.available_width().max(1.));
                    if let Some(notice) = &context.notice {
                        let ink = category_color(ui, [255, 183, 71, 255]);
                        Frame::new()
                            .corner_radius(9)
                            .inner_margin(10)
                            .fill(tone(ui, ink, 0.09))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width().max(1.));
                                ui.label(
                                    RichText::new(format!("{}  {notice}", ph::INFO))
                                        .color(ink)
                                        .size(14.),
                                );
                            });
                    }
                    // Preserve Home, other saved places and escalation order inside each tier.
                    let mut shown = 0;
                    for warnings in [true, false] {
                        for row in entries.iter().filter(|r| {
                            (r.kind == FeatureKind::Warning) == warnings
                                && r.current(context.archive, now)
                                && r.matches(filters.kind, &query)
                        }) {
                            shown += 1;
                            let clicked = card(ui, row, tz, now, context.archive, size);
                            if !matches!(clicked, MarginAction::None) {
                                action = clicked;
                            }
                        }
                    }
                    if shown == 0 {
                        if filtered {
                            ui.vertical_centered(|ui| {
                                ui.add_space(10.);
                                ui.strong("No matching alerts");
                                if ui
                                    .add_sized([148., size], Button::new("Clear filters"))
                                    .named("Clear filters")
                                    .clicked()
                                {
                                    filters = Filters::default();
                                }
                                ui.add_space(10.);
                            });
                        } else {
                            empty(ui, &context, &mut action);
                        }
                    }
                    ui.add_space(3.);
                    let history = Button::new((
                        RichText::new(ph::CLOCK_COUNTER_CLOCKWISE)
                            .size(19.)
                            .color(accent(ui)),
                        RichText::new("Past hour").size(14.),
                    ))
                    .right_text(ph::CARET_RIGHT)
                    .min_size(vec2(ui.available_width(), size.max(43.)))
                    .corner_radius(9);
                    if ui.add(history).named("One-hour warning activity").clicked() {
                        action = MarginAction::WarningActivity;
                    }
                    if !cfg!(feature = "lightweight-viewer")
                        && ui
                            .add_sized(
                                [ui.available_width(), size],
                                Button::new("Alert search & controls"),
                            )
                            .named("Alert search & controls")
                            .clicked()
                    {
                        action = MarginAction::AlertControls;
                    }
                    ui.add_space(12.);
                });
            });
        ui.data_mut(|d| d.insert_temp(id, filters));
        action
    })
}

fn empty(ui: &mut Ui, context: &DirectoryContext, action: &mut MarginAction) {
    let color = accent(ui);
    let archived = context.archive;
    let unknown = context.notice.is_some();
    let spacious =
        ui.ctx().content_rect().height() > 680. && ui.ctx().content_rect().width() >= 600.;
    Frame::new()
        .corner_radius(13)
        .fill(tone(ui, color, 0.045))
        .stroke(Stroke::new(1., tone(ui, color, 0.17)))
        .inner_margin(15)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.));
            ui.vertical_centered(|ui| {
                if spacious {
                    ui.add_space(16.);
                }
                let (rect, _) = ui.allocate_exact_size(
                    vec2(102., if spacious { 94. } else { 56. }),
                    egui::Sense::hover(),
                );
                let c = rect.center();
                let radius = rect.height() * 0.47;
                for (r, alpha) in [(1., 0.16), (0.78, 0.29)] {
                    ui.painter().circle_stroke(
                        c,
                        radius * r,
                        Stroke::new(1., tone(ui, color, alpha)),
                    );
                }
                ui.painter()
                    .circle_filled(c, radius * 0.59, tone(ui, color, 0.17));
                let glyph = if unknown {
                    ph::CLOUD_SLASH
                } else if archived {
                    ph::CLOCK_COUNTER_CLOCKWISE
                } else {
                    ph::CLOUD_CHECK
                };
                ui.painter().text(
                    c,
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(radius * 0.73),
                    color,
                );
                let title = if unknown {
                    "No alerts to display"
                } else if archived {
                    "No alerts at this scan"
                } else {
                    "No active alerts"
                };
                ui.label(RichText::new(title).size(19.).strong());
                let body = if unknown {
                    "We can’t confirm coverage for the full area."
                } else if archived {
                    "No archived alerts match this view or your saved places."
                } else if context.saved == 0 {
                    "No alerts in this map view."
                } else {
                    "Your saved places and this map view have no matching alerts."
                };
                ui.label(RichText::new(body).size(14.).line_height(Some(20.)));
                if cfg!(feature = "lightweight-viewer") && !archived {
                    ui.add_space(6.);
                    let places = Button::new((ph::MAGNIFYING_GLASS, "Check another place"))
                        .min_size(vec2(190., 44.))
                        .corner_radius(9)
                        .fill(tone(ui, color, 0.18))
                        .stroke(Stroke::new(1., tone(ui, color, 0.5)));
                    if ui.add(places).named("Check another place").clicked() {
                        *action = MarginAction::OpenPlaces;
                    }
                }
                if spacious {
                    ui.add_space(15.);
                }
            });
        });
}

fn card(
    ui: &mut Ui,
    row: &AlertListEntry,
    tz: Option<Tz>,
    now: DateTime<Utc>,
    archive: bool,
    size: f32,
) -> MarginAction {
    let (label, icon) = group_label(row.kind);
    let color = category_color(ui, row.color);
    let important = row.kind == FeatureKind::Warning;
    let (until, left) = row.timing(tz, now, archive);
    let mut action = MarginAction::None;
    let container = Frame::new()
        .inner_margin(12)
        .corner_radius(11)
        .fill(tone(ui, color, if important { 0.078 } else { 0.035 }))
        .stroke(Stroke::new(
            1.,
            tone(ui, color, if important { 0.48 } else { 0.23 }),
        ));
    container.show(ui, |ui| {
        ui.set_width(ui.available_width().max(1.));
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{icon}  {label}"))
                    .size(13.)
                    .color(color)
                    .strong(),
            );
            if !left.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(left).size(14.).strong().color(color));
                });
            }
        });
        ui.label(
            RichText::new(&row.event)
                .size(if important { 20. } else { 17. })
                .strong(),
        );
        if let Some((name, home)) = &row.place {
            let prefix = if *home && !name.eq_ignore_ascii_case("Home") {
                "Home · "
            } else {
                ""
            };
            let glyph = if *home { ph::HOUSE } else { ph::MAP_PIN };
            ui.label(
                RichText::new(format!("{glyph}  {prefix}{name}"))
                    .size(14.)
                    .strong(),
            );
        }
        let area = if row.area.trim().is_empty() {
            "Area unavailable"
        } else {
            &row.area
        };
        // Long lists of counties belong in the bulletin. Keep the first few in sight.
        let mut text = egui::text::LayoutJob::simple(
            area.to_string(),
            FontId::proportional(14.),
            ui.visuals().text_color(),
            ui.available_width(),
        );
        text.wrap.max_rows = 3;
        ui.add(egui::Label::new(text).wrap());
        ui.label(RichText::new(format!("{}  {until}", ph::CLOCK)).size(13.));
        if let Some(message) = &row.message {
            ui.label(RichText::new(message).size(14.).strong());
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 6.) / 2.;
            let height = size.max(42.);
            ui.spacing_mut().button_padding.x = 3.;
            let read = Button::new((ph::FILE_TEXT, RichText::new("Details").strong()))
                .corner_radius(8)
                .fill(tone(ui, color, 0.18))
                .stroke(Stroke::new(1., tone(ui, color, 0.4)));
            if ui
                .add_sized([width, height], read)
                .named(&format!("Read {}", row.event))
                .clicked()
            {
                action = MarginAction::OpenBulletin(row.id.clone());
            }
            let map = Button::new((ph::MAP_TRIFOLD, "Show on map")).corner_radius(8);
            if ui
                .add_sized([width, height], map)
                .named(&format!("Show {} on map", row.event))
                .clicked()
            {
                action = MarginAction::LocateAlert(row.id.clone());
            }
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_and_search_respect_archives_and_saved_places() {
        let now = Utc::now();
        let row = AlertListEntry {
            id: "a".into(),
            event: "Flood Watch".into(),
            area: "Dallas County".into(),
            expires: Some(now + chrono::Duration::seconds(20)),
            place: Some(("Apartment".into(), true)),
            message: None,
            color: [0; 4],
            kind: FeatureKind::WatchBox,
        };
        for query in ["flood", "dallas", "apartment", "home"] {
            assert!(row.matches(Some(FeatureKind::Watch), query));
        }
        assert!(!row.matches(Some(FeatureKind::Warning), "home"));
        assert!(!row.matches(None, "other"));
        assert_eq!(row.timing(None, now, false).1, "<1 min left");
        let expiry = row.expires.unwrap();
        assert!(row.current(false, now));
        assert!(!row.current(false, expiry));
        assert!(row.current(true, expiry));
        assert!(row.timing(None, expiry, true).1.is_empty());
    }

    #[test]
    fn show_on_map_fits_all_parts_and_rechecks_live_expiry() {
        let part = |id: &str, x: i32| {
            let json = serde_json::json!({"type":"Feature","properties":{
                "id":id,"event":"Flash Flood Warning","areaDesc":"County",
            },"geometry":{"type":"Polygon","coordinates":[
                [[x,0],[x+1,0],[x+1,1],[x,1],[x,0]]
            ]}});
            wxdata::alerts::parse_alerts(&json.to_string())
                .unwrap()
                .remove(0)
        };
        let mut features = [part("a", 12), part("b", 2), part("a", 6)];
        let bounds = Some((6., 0., 13., 1.));
        assert_eq!(
            WarnCard::for_id(&features, "a", true).unwrap().bounds(),
            bounds
        );
        for f in &mut features {
            f.alert.as_mut().unwrap().expires = Some(Utc::now() - chrono::Duration::seconds(1));
        }
        assert!(WarnCard::for_id(&features, "a", true).is_none());
        assert_eq!(
            WarnCard::for_id(&features, "a", false).unwrap().bounds(),
            bounds
        );
    }
}
