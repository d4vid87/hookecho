//! SPC issuance snapshot inside the existing watch panel. No map screenshot or saved
//! location leaves the device when a visitor shares the original public graphic.
use super::*;
use directory::tone;
use egui::{vec2, Button, Stroke};
use std::sync::Arc;

pub(crate) struct Watch {
    pub number: u16,
    pub url: String,
    pub loading: bool,
    pub product: Option<Arc<Product>>,
}

pub(crate) struct Product {
    pub pds: bool,
    pub probabilities: [Option<u8>; 3],
    pub graphic: Option<(egui::TextureHandle, Vec<u8>)>,
}

fn summary(watch: &Watch, info: &AlertInfo, tz: Option<Tz>) -> String {
    let mut text = if info.event.ends_with(&format!(" {}", watch.number)) {
        info.event.clone()
    } else {
        format!("{} #{}", info.event, watch.number)
    };
    if watch.product.as_ref().is_some_and(|p| p.pds) {
        text.push_str(" · Particularly dangerous situation");
    }
    if !info.area.is_empty() {
        text.push_str(&format!("\n{}", info.area));
    }
    if let Some(at) = info.expires {
        text.push_str(&format!(
            "\nLocal bulletin expires {}",
            crate::timefmt::fmt_date_clock(at, tz)
        ));
    }
    format!("{text}\nNOAA Storm Prediction Center · {}", watch.url)
}

pub(super) fn show(ui: &mut Ui, watch: &Watch, info: &AlertInfo, ink: Color32, tz: Option<Tz>) {
    let status = ui.id().with(("watch_export", &info.id));
    Frame::new()
        .fill(tone(ui, ink, 0.055))
        .stroke(Stroke::new(1., tone(ui, ink, 0.24)))
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6., 7.);
            ui.label(
                RichText::new(format!("{}  SPC WATCH  #{:03}", ph::CLOCK, watch.number))
                    .color(ink)
                    .strong()
                    .size(12.)
                    .extra_letter_spacing(0.75),
            );
            let mut image = None;
            if let Some(product) = watch.product.as_ref() {
                if product.pds {
                    ui.strong("Particularly dangerous situation");
                }
                if product.probabilities.iter().any(Option::is_some) {
                    ui.label("Chance across the full watch at issuance");
                    for (label, pct) in [
                        "2+ tornadoes",
                        "10+ severe wind events",
                        "10+ severe hail events",
                    ]
                    .into_iter()
                    .zip(product.probabilities)
                    {
                        let Some(pct) = pct else {
                            continue;
                        };
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() * 0.60).clamp(136., 149.);
                            ui.allocate_ui_with_layout(
                                vec2(width, 17.),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_width(width);
                                    ui.label(RichText::new(label).size(12.5));
                                },
                            );
                            let (r, _) = ui.allocate_exact_size(
                                vec2((ui.available_width() - 45.).max(4.), 5.),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(r, 3., tone(ui, ink, 0.13));
                            if pct > 0 {
                                let fill = egui::Rect::from_min_size(
                                    r.min,
                                    vec2(r.width() * f32::from(pct) / 100., r.height()),
                                );
                                ui.painter().rect_filled(fill, 3., ink);
                            }
                            ui.strong(format!("{pct}%"));
                        });
                    }
                }
                if let Some((tex, bytes)) = &product.graphic {
                    ui.add(
                        egui::Image::new(tex)
                            .fit_to_exact_size(
                                tex.size_vec2() * (ui.available_width() / tex.size_vec2().x),
                            )
                            .corner_radius(6)
                            .alt_text("Initial radar and watch area from SPC"),
                    );
                    ui.small("Radar at issuance · Check current counties below");
                    image = Some(bytes);
                } else {
                    ui.weak("Initial radar graphic unavailable.");
                }
            } else if watch.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Loading SPC watch…");
                });
            } else {
                ui.weak("Watch graphic unavailable. See the official bulletin below.");
            }
            ui.horizontal_wrapped(|ui| {
                let button = |text| Button::new(text).min_size(vec2(0., 44.));
                if ui
                    .add(button("Copy summary"))
                    .named("Copy watch summary")
                    .clicked()
                {
                    ui.ctx().copy_text(summary(watch, info, tz));
                    ui.data_mut(|data| data.insert_temp(status, "Summary copied".to_string()));
                }
                if let Some(bytes) = image {
                    if ui
                        .add(button("Save graphic"))
                        .named("Save SPC watch graphic")
                        .clicked()
                    {
                        let name = format!("SPC-Watch-{:04}-at-issuance.gif", watch.number);
                        let message = match crate::dialog::save_bytes(&name, "gif", bytes) {
                            crate::dialog::Saved::Where(place) => format!("Saved to {place}"),
                            crate::dialog::Saved::Failed(reason) => {
                                format!("Save failed · {reason}")
                            }
                            crate::dialog::Saved::Cancelled => return,
                        };
                        ui.data_mut(|data| data.insert_temp(status, message));
                    }
                }
            });
            if let Some(message) = ui.data(|data| data.get_temp::<String>(status)) {
                ui.small(message);
            }
            ui.hyperlink_to("View SPC watch", &watch.url);
        });
}
