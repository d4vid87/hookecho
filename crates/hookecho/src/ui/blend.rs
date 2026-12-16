//! Explicitly requested point distribution. Keep the exact interval next to its values.
use super::forecast_style as fs;
use egui::{Id, Ui};
use egui_phosphor::regular as ph;
use wxdata::blend::Blend;

fn request() -> Id {
    Id::new("nbm_request")
}
fn latest() -> Id {
    Id::new("nbm_result")
}

pub(crate) fn requested(ctx: &egui::Context) -> Option<[f64; 2]> {
    ctx.data_mut(|d| d.remove_temp(request()))
}

pub(crate) fn set(ctx: &egui::Context, point: [f64; 2], value: Option<Result<Blend, String>>) {
    ctx.data_mut(|d| d.insert_temp(latest(), (point, value)));
}

pub(crate) fn button(ui: &mut Ui, lon: f64, lat: f64) {
    if !(-130.0..=-60.0).contains(&lon) || !(20.0..=55.0).contains(&lat) {
        return;
    }
    type Answer = ([f64; 2], Option<Result<Blend, String>>);
    let answer = ui
        .data(|d| d.get_temp::<Answer>(latest()))
        .filter(|(p, _)| *p == [lon, lat]);
    let mut label = "Get 24-hour precipitation odds";
    let mut icon = ph::DROP;
    match answer {
        Some((_, Some(Ok(blend)))) => {
            fs::card(ui, |ui| {
                fs::section(ui, ph::DROP, "24-hour precipitation odds");
                fs::caption(
                    ui,
                    format!(
                        "{} – {} UTC",
                        blend.start.format("%b %-d %H:%M"),
                        blend.end.format("%b %-d %H:%M")
                    ),
                );
                let [p10, mid, p90] = blend.inches;
                fs::metrics(
                    ui,
                    &[
                        ("Median", &format!("{mid:.2} in"), fs::INK),
                        (
                            "Over ½ in",
                            &format!("{:.1}%", blend.over_half_pct),
                            fs::ACCENT,
                        ),
                        (
                            "Over 1 in",
                            &format!("{:.1}%", blend.over_one_pct),
                            fs::ACCENT,
                        ),
                    ],
                );
                fs::caption(
                    ui,
                    format!("Middle 80% · {p10:.2}–{p90:.2} in liquid equivalent"),
                );
                fs::caption(
                    ui,
                    format!(
                        "NOAA National Blend · {} UTC run · Includes melted snow and ice.",
                        blend.run.format("%b %-d %H:%M")
                    ),
                );
            });
            label = "Update precipitation odds";
            icon = ph::ARROW_CLOCKWISE;
        }
        Some((_, Some(Err(e)))) => {
            ui.colored_label(fs::GOLD, format!("Precipitation odds unavailable · {e}"));
            label = "Try National Blend again";
            icon = ph::ARROW_CLOCKWISE;
        }
        Some((_, None)) => {
            super::loading(ui, "Checking the National Blend…");
            return;
        }
        None => (),
    }
    if fs::action(ui, icon, label, true) {
        ui.data_mut(|d| d.insert_temp(request(), [lon, lat]));
    }
}
