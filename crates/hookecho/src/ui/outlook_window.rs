//! The SPC forecast at the point selected on the map.

use super::a11y::Named as _;
use egui::{Color32, RichText};
use wxdata::{
    spc::{OutlookIssuance, OutlookPoint},
    spc_discussion::Discussion,
};

pub(crate) enum Value<T> {
    Loading,
    Unavailable,
    Ready(T),
}

pub(crate) struct OutlookDetail<'a> {
    pub day: u8,
    pub lon: f64,
    pub lat: f64,
    pub category: Value<&'a str>,
    pub color: [u8; 4],
    pub issuance: Option<&'a OutlookIssuance>,
    pub hazards: &'a [(&'static str, Value<OutlookPoint>)],
    pub discussion: Value<&'a Discussion>,
    pub source_url: Option<&'a str>,
}

fn probability_text(chance: &Value<OutlookPoint>) -> String {
    match chance {
        Value::Ready(point) => point.percent.map_or_else(
            || {
                point
                    .area_status
                    .as_deref()
                    .unwrap_or("Outside contours")
                    .into()
            },
            |percent| format!("{percent}%"),
        ),
        Value::Loading => "Loading…".into(),
        Value::Unavailable => "Unavailable".into(),
    }
}

/// Returns false when the reader closes the outlook.
pub(crate) fn show(
    ctx: &egui::Context,
    popovers: &mut super::popover::Popovers,
    detail: &OutlookDetail<'_>,
) -> bool {
    let screen = ctx.content_rect();
    let compact = screen.width() < 600.0;
    let width = (screen.width() - 52.0).clamp(1.0, 420.0);
    let height = (screen.height() - if compact { 12.0 } else { 154.0 }).clamp(96.0, 700.0);
    let window = egui::Window::new("SPC outlook at this point")
        .title_bar(false)
        .resizable(false)
        .frame(super::popover::glass_frame(ctx))
        .min_width(0.0)
        .default_size([width, height]);
    let window = if compact {
        window
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
    } else {
        popovers.card(ctx, "outlook", window)
    };
    let mut open = true;
    window.show(ctx, |ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.strong(format!("SPC · DAY {} OUTLOOK", detail.day));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let height = super::style::zeta_control_height(ui);
                if ui
                    .add_sized([height, height], egui::Button::new("×"))
                    .named("Close outlook")
                    .clicked()
                {
                    open = false;
                }
            });
        });
        ui.separator();
        let reserve = if compact { 104.0 } else { 250.0 };
        egui::ScrollArea::vertical()
            .max_height((screen.height() - reserve).max(64.0))
            .auto_shrink([false, true])
            .show(ui, |ui| contents(ui, detail));
    });
    open
}

fn contents(ui: &mut egui::Ui, detail: &OutlookDetail<'_>) {
    ui.label(match detail.category {
        Value::Ready(name) => RichText::new(name).size(22.0).strong(),
        Value::Loading => RichText::new("Loading risk category…"),
        Value::Unavailable => RichText::new("Risk category unavailable"),
    });
    let [r, g, b, _] = detail.color;
    ui.horizontal_wrapped(|ui| {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(dot.center(), 5.0, Color32::from_rgb(r, g, b));
        ui.label(format!(
            "Selected point · {:.2}°{}  {:.2}°{}",
            detail.lat.abs(),
            if detail.lat < 0.0 { "S" } else { "N" },
            detail.lon.abs(),
            if detail.lon < 0.0 { "W" } else { "E" },
        ));
    });
    if let Some(issue) = detail.issuance {
        ui.label(format!(
            "Valid {} to {}",
            issue.valid.format("%b %-d, %H:%M"),
            issue.expires.format("%b %-d, %H:%M UTC")
        ));
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!(
                "Issued {}",
                issue.issued.format("%b %-d, %Y · %H:%M UTC")
            ));
            if !issue.forecaster.is_empty() {
                ui.weak(format!("Forecaster · {}", issue.forecaster));
            }
        });
    } else {
        ui.weak("Issue and valid times unavailable");
    }
    ui.add_space(8.0);
    ui.strong("Hazard probabilities");
    ui.label("Contours show the minimum forecast chance within 25 miles of this point during the outlook period.");
    let mut has_intensity_group = false;
    for (label, hazard) in detail.hazards {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(*label);
            ui.strong(probability_text(hazard));
        });
        if let Value::Ready(point) = hazard {
            if let Some(intensity) = &point.intensity {
                has_intensity_group |= intensity.starts_with("Conditional intensity group");
                ui.label(intensity);
            }
        }
    }
    if has_intensity_group {
        ui.weak("The intensity group describes how strong the hazard could be if it occurs.");
    }
    if detail.day >= 3 {
        ui.weak("SPC groups tornado, damaging wind and large hail into one severe-weather probability for this day.");
    }
    ui.add_space(8.0);
    ui.separator();
    ui.strong("SPC forecaster discussion");
    let source = match detail.discussion {
        Value::Ready(forecast) => {
            if let Some(summary) = &forecast.summary {
                ui.label(summary);
            }
            if forecast.model_guidance.is_empty() {
                ui.weak("No model guidance identified in this discussion.");
            } else {
                ui.collapsing("Model guidance for the outlook", |ui| {
                    for paragraph in &forecast.model_guidance {
                        ui.label(paragraph);
                    }
                });
            }
            ui.collapsing("Full forecaster discussion", |ui| {
                ui.label(&forecast.text);
            });
            Some(("Open official bulletin", forecast.source_url.as_str()))
        }
        Value::Loading => {
            super::loading(ui, "Loading SPC discussion…");
            detail.source_url.map(|url| ("Latest SPC outlook", url))
        }
        Value::Unavailable => {
            ui.weak("Discussion unavailable for this issuance.");
            detail.source_url.map(|url| ("Latest SPC outlook", url))
        }
    };
    if let Some((label, url)) = source {
        if ui.button(label).clicked() {
            if let Err(error) = crate::platform::open_url(url) {
                log::warn!("Could not open SPC outlook: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_two_card_keeps_local_hazards_and_outlook_wide_guidance_readable_on_a_phone() {
        let ctx = egui::Context::default();
        let mut popovers = super::super::popover::Popovers::default();
        let hazards = [
            (
                "Tornado",
                Value::Ready(OutlookPoint {
                    percent: Some(5),
                    ..Default::default()
                }),
            ),
            (
                "Damaging wind",
                Value::Ready(OutlookPoint {
                    percent: Some(15),
                    ..Default::default()
                }),
            ),
            ("Large hail", Value::Unavailable),
        ];
        let discussion = Discussion {
            summary: Some("Storms may develop across the region.".into()),
            model_guidance: vec!["The HRRR develops storms after 21Z.".into()],
            text: "The HRRR develops storms after 21Z.".into(),
            source_url: "https://www.spc.noaa.gov/products/outlook/".into(),
        };
        let detail = OutlookDetail {
            day: 2,
            lon: -96.75,
            lat: 32.78,
            category: Value::Ready("Enhanced risk"),
            color: [230, 152, 90, 255],
            issuance: None,
            hazards: &hazards,
            discussion: Value::Ready(&discussion),
            source_url: None,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 760.0));
        let header_id = egui::Id::new("mobile_header");
        let mut labels = Vec::new();
        for frame in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64),
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                egui::Area::new(header_id)
                    .order(egui::Order::Foreground)
                    .fixed_pos(egui::Pos2::ZERO)
                    .show(ui.ctx(), |ui| {
                        ui.allocate_exact_size(egui::vec2(320.0, 410.0), egui::Sense::click());
                    });
                assert!(show(ui.ctx(), &mut popovers, &detail));
            });
            if frame == 2 {
                let close = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == "×" => {
                            Some(t.pos + t.galley.size() / 2.0)
                        }
                        _ => None,
                    })
                    .unwrap();
                assert_ne!(
                    ctx.layer_id_at(close).unwrap().id,
                    header_id,
                    "Map chrome intercepted Close"
                );
            }
            labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => {
                        assert!(
                            screen.contains(t.pos)
                                && t.pos.x + t.galley.size().x <= screen.right() + 1.0,
                            "label exceeds phone width: {}",
                            t.galley.job.text
                        );
                        Some(t.galley.job.text.as_str())
                    }
                    _ => None,
                })
                .map(str::to_owned)
                .collect();
        }
        for label in [
            "Enhanced risk",
            "Tornado",
            "5%",
            "Damaging wind",
            "15%",
            "Large hail",
            "Unavailable",
            "Model guidance for the outlook",
            "Open official bulletin",
        ] {
            assert!(
                labels.iter().any(|text| text == label),
                "{label} missing from {labels:?}"
            );
        }
    }

    #[test]
    fn probability_display_distinguishes_no_contour_from_absent_data() {
        assert_eq!(
            probability_text(&Value::Ready(OutlookPoint {
                percent: Some(15),
                ..Default::default()
            })),
            "15%"
        );
        assert_eq!(
            probability_text(&Value::Ready(OutlookPoint::default())),
            "Outside contours"
        );
        assert_eq!(
            probability_text(&Value::Ready(OutlookPoint {
                area_status: Some("Less Than 2% All Areas".into()),
                ..Default::default()
            })),
            "Less Than 2% All Areas"
        );
        assert_eq!(probability_text(&Value::Unavailable), "Unavailable");
        assert_eq!(probability_text(&Value::Loading), "Loading…");
    }
}
