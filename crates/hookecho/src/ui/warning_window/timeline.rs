//! Full bulletin beside the map, or in the phone sheet. Only the contents scroll.
use super::directory::{accent, icon_button, tone};
use super::*;
use crate::theme::glacier;
use crate::ui::alert_facts::{statement_subject, Facts, Metric};
use egui::{vec2, Align, Button, Label, Layout, Stroke};
use std::time::Duration;

fn secondary(ui: &Ui) -> Color32 {
    tone(ui, ui.visuals().text_color(), 0.78)
}

fn card(ui: &Ui) -> Frame {
    Frame::new()
        .fill(tone(ui, accent(ui), 0.065))
        .stroke(Stroke::new(1., tone(ui, accent(ui), 0.16)))
        .corner_radius(12)
        .inner_margin(14)
}

pub(super) fn navigation(
    ui: &mut Ui,
    live: bool,
    ended: bool,
    backup: bool,
    size: f32,
    inset: i8,
) -> MarginAction {
    let mut action = MarginAction::None;
    Frame::new()
        .fill(tone(ui, accent(ui), 0.045))
        .inner_margin(Margin::symmetric(inset - 6, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 4.;
                let back = Button::new(
                    RichText::new(format!("{}  All alerts", ph::CARET_LEFT))
                        .color(accent(ui))
                        .size(14.),
                )
                .frame_when_inactive(false)
                .min_size(vec2(0., size));
                if ui.add(back).named("All alerts").clicked() {
                    action = MarginAction::AllAlerts;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, ph::X, "Close alert panel", false, size) {
                        action = MarginAction::Close;
                    }
                    let (icon, status) = if !live {
                        (ph::CLOCK_COUNTER_CLOCKWISE, "Archive")
                    } else if ended {
                        (ph::CLOCK, "Ended")
                    } else if backup {
                        (ph::MAP_PIN, "NOAA backup")
                    } else {
                        (ph::BROADCAST, "Live bulletin")
                    };
                    ui.label(
                        RichText::new(format!("{icon}  {status}"))
                            .color(secondary(ui))
                            .size(12.5),
                    );
                });
            });
        });
    action
}

pub(crate) fn reading_text(info: &AlertInfo) -> String {
    if info.event.eq_ignore_ascii_case("Special Weather Statement") {
        // Read the weather before a potentially long list of forecast zones.
        let mut text = format!("{}. ", info.event);
        if let Some(title) = statement_subject(info) {
            if !info
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .starts_with(&title)
            {
                text.push_str(&title);
                text.push_str(". ");
            }
        }
        text.push_str(&info.description);
        if !info.instruction.is_empty() {
            text.push('\n');
            text.push_str(&info.instruction);
        }
        if !info.area.trim().is_empty() {
            text.push_str("\nAffected area. ");
            text.push_str(&info.area);
        }
        return text;
    }
    format!(
        "{}. {}. {}\n{}",
        info.event, info.area, info.description, info.instruction
    )
}

pub(super) fn actions(ui: &mut Ui, card: &WarnCard, inset: i8, size: f32) -> Option<Bounds> {
    let info = &card.info;
    let can_read = card.archive.is_none()
        && (!info.description.trim().is_empty()
            || !info.instruction.trim().is_empty()
            || statement_subject(info).is_some());
    let reading = crate::speech::reading_bulletin();
    if reading {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    if !can_read && card.bounds.is_none() {
        return None;
    }
    let mut show = None;
    egui::Panel::bottom("map_margin_bulletin_actions")
        .frame(
            Frame::new()
                .fill(tone(ui, accent(ui), 0.045))
                .inner_margin(Margin::symmetric(inset, 12)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 3.;
                let width = if can_read && card.bounds.is_some() {
                    (ui.available_width() - ui.spacing().item_spacing.x) * 0.5
                } else {
                    ui.available_width()
                };
                if let Some(bounds) = card.bounds {
                    let map = Button::new(
                        RichText::new(format!("{}  Show on map", ph::CROSSHAIR))
                            .size(13.)
                            .strong()
                            .color(glacier::ON_ACCENT),
                    )
                    .fill(glacier::ACCENT)
                    .corner_radius(8);
                    if ui
                        .add_sized([width, size], map)
                        .named("Show on map")
                        .clicked()
                    {
                        show = Some(bounds);
                    }
                }
                if can_read {
                    let (icon, label) = if reading {
                        (ph::STOP, "Stop reading")
                    } else {
                        (ph::SPEAKER_HIGH, "Read aloud")
                    };
                    let speak =
                        Button::new(RichText::new(format!("{icon}  {label}")).size(13.).strong())
                            .fill(tone(ui, accent(ui), 0.12))
                            .corner_radius(8)
                            .stroke(Stroke::new(1., tone(ui, accent(ui), 0.22)));
                    if ui.add_sized([width, size], speak).named(label).clicked() {
                        if reading {
                            crate::speech::stop_bulletin();
                        } else {
                            crate::speech::read_bulletin(reading_text(info));
                        }
                    }
                }
            });
        });
    show
}

pub(super) fn disclosure(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    open: bool,
    minimum: f32,
) -> egui::Response {
    ui.separator();
    let button = Button::new((
        RichText::new(icon).size(17.).color(accent(ui)),
        RichText::new(title).size(14.),
    ))
    .min_size(vec2(ui.available_width(), minimum))
    .frame_when_inactive(false)
    .right_text(if open { ph::CARET_UP } else { ph::CARET_DOWN });
    ui.add(button).named_toggle(title, open)
}

// CAP expiry belongs to the message. The hazard may start or end after it.
// Older snapshots and non-CAP sources only provide the effective expiry.
fn events(info: &AlertInfo) -> Vec<(DateTime<Utc>, &'static str)> {
    let timing = info.timing.as_ref();
    let mut events: Vec<_> = [
        (info.sent_at, "Bulletin issued"),
        (timing.and_then(|t| t.onset), "Hazard starts"),
        (
            timing.map_or(info.expires, |t| t.expires),
            "Bulletin expires",
        ),
        (timing.and_then(|t| t.ends), "Hazard ends"),
    ]
    .into_iter()
    .filter_map(|(at, label)| at.map(|at| (at, label)))
    .collect();
    events.sort_by_key(|(at, _)| *at);
    events
}

fn schedule(ui: &mut Ui, info: &AlertInfo, active: bool, ink: Color32, tz: Option<Tz>) {
    let blue = accent(ui);
    let muted = secondary(ui);
    let line = Stroke::new(1., tone(ui, blue, 0.35));
    let mut previous: Option<egui::Pos2> = None;
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width().max(1.));
        ui.spacing_mut().item_spacing = vec2(0., 2.);
        for (at, label) in events(info) {
            let highlight = label == "Bulletin expires"
                || (label == "Hazard ends"
                    && info.timing.as_ref().is_some_and(|t| t.expires.is_none()));
            let left = if active && highlight {
                time_left(at)
            } else {
                None
            };
            if previous.is_some() {
                ui.add_space(13.);
            }
            let row = ui
                .horizontal(|ui| {
                    ui.add_space(25.);
                    let text = RichText::new(label).strong().size(13.5);
                    let label = ui.label(if highlight { text.color(ink) } else { text });
                    if let Some(left) = left {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            Frame::new()
                                .fill(tone(ui, ink, 0.095))
                                .inner_margin(Margin::symmetric(6, 3))
                                .corner_radius(6)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("{}  {left} left", ph::CLOCK))
                                            .size(12.)
                                            .strong()
                                            .color(ink),
                                    );
                                });
                        });
                    }
                    label
                })
                .inner;
            let center = egui::pos2(row.rect.left() - 18., row.rect.center().y);
            if let Some(prev) = previous {
                ui.painter()
                    .line_segment([prev + vec2(0., 5.), center - vec2(0., 5.)], line);
            }
            if highlight {
                ui.painter()
                    .circle_filled(center, 10., ink.gamma_multiply(0.18));
                ui.painter().circle_filled(center, 4.8, ink);
            } else {
                ui.painter()
                    .circle_stroke(center, 4.2, Stroke::new(1.3, blue));
            }
            previous = Some(center);
            ui.horizontal(|ui| {
                ui.add_space(25.);
                ui.label(
                    RichText::new(crate::timefmt::fmt_date_clock(at, tz))
                        .size(13.)
                        .color(muted),
                );
            });
        }
        if info.expires.is_none() {
            ui.weak("Expiry unavailable");
        }
    });
}

fn symbol(label: &str) -> &'static str {
    match label {
        "Snowfall" => ph::SNOWFLAKE,
        "Wind" | "Wind gusts" => ph::WIND,
        "Hail" => ph::CLOUD_RAIN,
        "Observed stage" | "Flood stage" => ph::WAVES,
        _ => ph::WARNING,
    }
}

fn measurements(ui: &mut Ui, metrics: &[Metric]) {
    if metrics.is_empty() {
        return;
    }
    ui.add_space(12.);
    let blue = accent(ui);
    let muted = secondary(ui);
    let line = Stroke::new(1., tone(ui, blue, 0.2));
    card(ui)
        .fill(tone(ui, blue, 0.10))
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(1.));
            ui.spacing_mut().item_spacing = vec2(20., 10.);
            for pair in metrics.chunks(2) {
                let top = ui.cursor().top();
                ui.columns(pair.len(), |cells| {
                    for (cell, metric) in cells.iter_mut().zip(pair) {
                        cell.spacing_mut().item_spacing = vec2(8., 3.);
                        cell.horizontal(|ui| {
                            ui.label(RichText::new(symbol(metric.label)).size(19.).color(blue));
                            ui.vertical(|ui| {
                                let size = if metric.value.len() > 12 || ui.available_width() < 100.
                                {
                                    14.
                                } else {
                                    17.
                                };
                                ui.add(
                                    Label::new(RichText::new(&metric.value).strong().size(size))
                                        .wrap(),
                                );
                                ui.label(RichText::new(metric.label).size(12.).color(muted));
                            });
                        });
                    }
                });
                if pair.len() == 2 {
                    ui.painter().vline(
                        ui.max_rect().center().x,
                        top..=ui.min_rect().bottom(),
                        line,
                    );
                }
            }
        });
}

fn heading(ui: &mut Ui, icon: &str, title: &str, ink: Color32) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(icon).size(18.).color(accent(ui)));
        ui.add(Label::new(RichText::new(title).strong().size(15.).color(ink)).wrap());
    });
}

fn paragraph(ui: &mut Ui, text: &str) {
    // Unwrap hard-wrapped NWS lines, retaining paragraph breaks.
    let text = text
        .trim()
        .split("\n\n")
        .map(|paragraph| {
            paragraph
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    ui.add_space(6.);
    ui.add(Label::new(RichText::new(text).size(14.).line_height(Some(21.))).wrap());
}

pub(super) fn body(
    ui: &mut Ui,
    selected: &WarnCard,
    live: bool,
    ended: bool,
    tz: Option<Tz>,
    watch: Option<&watch::Watch>,
) {
    let info = &selected.info;
    let facts = Facts::new(info);
    let ink = alert_accent(ui, selected.kind);
    let blue = accent(ui);
    let muted = secondary(ui);
    let strong = ui.visuals().strong_text_color();
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.;
        ui.spacing_mut().item_spacing = vec2(8., 0.);
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let (label, icon) = group_label(selected.kind);
            let label = if facts.subject.is_some() {
                info.event.as_str()
            } else {
                label
            };
            Frame::new()
                .fill(tone(ui, ink, 0.10))
                .stroke(Stroke::new(1., tone(ui, ink, 0.26)))
                .inner_margin(Margin::symmetric(8, 4))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{icon}  {label}"))
                            .size(if facts.subject.is_some() { 12. } else { 11. })
                            .strong()
                            .color(ink)
                            .extra_letter_spacing(if facts.subject.is_some() { 0. } else { 0.8 }),
                    );
                });
            if let Some(coverage) = &facts.coverage {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(coverage).size(12.5).color(muted));
                });
            }
        });
        ui.add_space(9.);
        let size = if let Some(title) = &facts.subject {
            if title.len() > 100 || ui.available_width() < 310. {
                19.
            } else {
                22.
            }
        } else if ui.available_width() < 310. {
            23.
        } else {
            27.
        };
        ui.add(
            Label::new(
                RichText::new(facts.subject.as_deref().unwrap_or(&info.event))
                    .size(size)
                    .strong()
                    .extra_letter_spacing(-0.45),
            )
            .wrap(),
        );
        ui.add_space(7.);
        ui.label(
            RichText::new(format!("{}  {}", ph::CELL_TOWER, facts.issuer))
                .color(muted)
                .size(13.),
        );
        if live && ended {
            ui.add_space(6.);
            ui.strong("No longer active in the live feed");
        } else if let Some(archive) = &selected.archive {
            ui.add_space(6.);
            ui.label(format!(
                "{} · {}",
                archive.kind.label(),
                crate::timefmt::fmt_date_clock(archive.at, tz)
            ));
        }
        if let Some(intro) = &facts.introduction {
            ui.add_space(7.);
            paragraph(ui, intro);
        }
        ui.add_space(19.);
        schedule(ui, info, live && !ended, ink, tz);
        if let Some(watch) = watch.filter(|_| live && !ended) {
            ui.add_space(12.);
            watch::show(ui, watch, info, ink, tz);
        }
        if let Some(overview) = &facts.overview {
            ui.add_space(18.);
            let event = info.event.to_ascii_lowercase();
            let icon = if event.contains("snow") || event.contains("winter") {
                ph::SNOWFLAKE
            } else if event.contains("flood") {
                ph::WAVES
            } else if event.contains("freeze") || event.contains("heat") {
                ph::THERMOMETER
            } else if event.contains("wind") {
                ph::WIND
            } else {
                group_label(selected.kind).1
            };
            heading(ui, icon, overview, strong);
        }
        measurements(ui, &facts.metrics);
        if !info.instruction.trim().is_empty() {
            ui.add_space(20.);
            let block = Frame::new()
                .inner_margin(Margin {
                    left: 14,
                    ..Margin::ZERO
                })
                .show(ui, |ui| {
                    heading(ui, ph::SHIELD_CHECK, "What to do", blue);
                    paragraph(ui, &info.instruction);
                })
                .response
                .rect;
            ui.painter()
                .vline(block.left() + 1., block.y_range(), Stroke::new(2., blue));
        }
        if let Some(impact) = impact_excerpt(&info.description) {
            ui.add_space(20.);
            heading(ui, ph::LIGHTNING, "Expected impact", strong);
            paragraph(ui, impact);
        }
        ui.add_space(20.);
        heading(ui, ph::MAP_PIN, "Affected area", strong);
        if wxdata::alerts::is_map_backup(info) {
            ui.weak("See the highlighted area on the map.");
        } else if info.area.trim().is_empty() {
            ui.weak("Affected area unavailable");
        } else {
            paragraph(ui, &info.area.replace("; ", ", "));
        }
        ui.add_space(16.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_leads_with_weather_in_the_panel_and_read_aloud() {
        let info: AlertInfo = serde_json::from_value(serde_json::json!({
            "id":"statement", "event":"Special Weather Statement",
            "headline":"Special Weather Statement issued by NWS Morristown TN",
            "statement_headline":"Light snow possible tonight",
            "description":"Snow showers may reach the\nvalley by morning.",
            "area":"Scott; Campbell; Claiborne", "instruction":"",
            "expires": Utc::now() + chrono::Duration::hours(1)
        }))
        .unwrap();
        let read = reading_text(&info);
        assert!(read.find("Light snow").unwrap() < read.find("Scott").unwrap());
        assert!(read.contains(&info.description));
        let card = WarnCard {
            info,
            kind: FeatureKind::Statement,
            bounds: None,
            archive: None,
        };
        for width in [272., 360.] {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                body(ui, &card, true, false, None, None);
                assert!(ui.min_rect().width() <= width + 1.);
            });
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            let title = labels.find("Light snow possible tonight").unwrap();
            let lead = labels
                .find("Snow showers may reach the valley by morning.")
                .unwrap();
            assert!(title < lead && lead < labels.find("Bulletin expires").unwrap());
            assert!(lead < labels.find("Scott, Campbell, Claiborne").unwrap());
        }
        let mut info = card.info;
        info.statement_headline = None;
        assert_eq!(reading_text(&info).matches("Snow showers").count(), 1);
    }

    #[test]
    fn watch_can_expire_before_the_hazard_starts() {
        let mut info = wxdata::spoken::demo_alert();
        let issued = Utc::now();
        let expires = issued + chrono::Duration::hours(8);
        info.sent_at = Some(issued);
        info.expires = Some(expires);
        info.timing = Some(wxdata::overlay::AlertTiming {
            onset: Some(issued + chrono::Duration::hours(14)),
            ends: Some(issued + chrono::Duration::hours(18)),
            expires: Some(expires),
        });
        let labels: Vec<_> = events(&info).into_iter().map(|(_, label)| label).collect();
        assert_eq!(
            labels,
            [
                "Bulletin issued",
                "Bulletin expires",
                "Hazard starts",
                "Hazard ends"
            ]
        );
        info.timing = None;
        assert_eq!(
            events(&info),
            [(issued, "Bulletin issued"), (expires, "Bulletin expires")]
        );
    }

    #[test]
    fn timeline_uses_the_site_clock_and_only_counts_down_active_alerts() {
        let mut info = wxdata::spoken::demo_alert();
        info.sent_at = Some("2026-12-13T18:59:00Z".parse().unwrap());
        info.expires = Some(Utc::now() + chrono::Duration::hours(2));
        info.timing = Some(wxdata::overlay::AlertTiming {
            onset: Some("2026-12-14T03:00:00Z".parse().unwrap()),
            expires: info.expires,
            ends: Some("2026-12-15T00:00:00Z".parse().unwrap()),
        });
        for active in [true, false] {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(250.);
                schedule(
                    ui,
                    &info,
                    active,
                    glacier::ACCENT,
                    wxdata::tz::site_tz("KSGF"),
                );
                assert!(ui.min_rect().width() <= 251.);
            });
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
            for expected in [
                "Dec 13, 12:59 PM CST",
                "Dec 13, 9:00 PM CST",
                "Dec 14, 6:00 PM CST",
                "Bulletin expires",
            ] {
                assert!(labels.contains(expected), "{labels}");
            }
            assert_eq!(labels.contains(" left"), active, "{labels}");
        }
    }
}
