//! First run: one card, one decision — which radar you open to — and a way to skip making it.
//!
//! This replaces a four-card setup wizard that asked for a site, a basemap, a theme, keys, alert
//! sounds and saved locations before showing a single pixel of weather. Everything on those other
//! cards is a preference with a good default and a home in Settings; none of it is worth standing
//! between someone and the radar. Teaching the chrome is the tour's job ([`crate::ui::tour`]).
//!
//! The fast path is not this card at all: if a position source answers, the nearest site is picked
//! and the card closes itself. The list is what's left for everyone whose machine has no idea
//! where it is — which, on a desktop without gpsd, is most of them.

use crate::settings::Settings;

/// What the card hands back once the user is done with it.
pub struct Finish {
    /// The chosen home site, to load and fly to.
    pub site: String,
    pub take_tour: bool,
    /// The site was picked from a position fix rather than chosen. The caller says so in a toast,
    /// because a radar the user never selected should explain itself.
    pub located: bool,
    pub location: Option<(f64, f64)>,
}

#[derive(Default)]
pub struct FirstRun {
    pub open: bool,
    filter: String,
    /// Live position source, once asked for. Dropped when the card closes: this is a one-shot
    /// lookup, not chase mode, and chase mode starts its own.
    rx: Option<crate::gps::Stream>,
    /// A source was asked for and said no (no gpsd, no permission). Stops the button from looking
    /// like it does nothing.
    refused: bool,
    save_home: bool,
}

impl FirstRun {
    pub fn start(&mut self) {
        self.open = true;
        self.filter.clear();
        self.rx = None;
        self.refused = false;
        self.save_home = true;
    }

    /// Ask the platform where we are. The same sources chase mode uses — Android polls the system
    /// LocationManager over JNI, desktop streams from a local gpsd, the web watches the browser's
    /// own Geolocation.
    fn locate(&mut self) {
        self.rx = if cfg!(target_os = "android") {
            crate::platform::start_location()
        } else {
            crate::gps::spawn()
        };
        self.refused = self.rx.is_none();
    }

    /// The nearest site to the first fix that arrives, if one has.
    fn fix_site(&mut self) -> Option<(String, f64, f64)> {
        let rx = self.rx.as_ref()?;
        let (lon, lat) = rx.try_recv().ok()?.point;
        if !lon.is_finite() || !lat.is_finite() || !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) { return None; }
        Some((crate::geo::nearest_site_id(lon, lat).unwrap_or_default(), lon, lat))
    }
}

/// Show the card. `Some` once there's a site to open — the caller marks `setup_done`, saves, flies
/// there, and starts the tour if it was asked for.
pub fn show(ctx: &egui::Context, fr: &mut FirstRun, settings: &mut Settings) -> Option<Finish> {
    if !fr.open {
        return None;
    }
    // A fix ends the card wherever the user is in it: they asked for the nearest radar, and this
    // is the whole of the ten-second start.
    if let Some((site, lon, lat)) = fr.fix_site() {
        if !site.is_empty() { settings.default_site = site.clone(); }
        if fr.save_home {
            for marker in &mut settings.markers { marker.home = false; }
            settings.markers.push(crate::settings::Marker {
                id: crate::settings::new_marker_id(),
                name: "Home".into(),
                lat,
                lon,
                icon: None,
                alert_radius_mi: 30.0,
                video_url: String::new(),
                home: true,
            });
        }
        fr.open = false;
        fr.rx = None;
        return Some(Finish {
            site,
            take_tour: false,
            located: true,
            location: Some((lon, lat)),
        });
    }

    let mut finished = None;
    let mut open = true;
    let mut close = false;
    let accent = crate::theme::accent(settings.theme);
    let logo = crate::icon::texture(ctx, 128);
    let window = egui::Window::new("Welcome to HookEcho")
        .open(&mut open)
        .frame(crate::ui::style::window(ctx))
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .order(egui::Order::Foreground);
    crate::ui::phone_surface(ctx, window).show(ctx, |ui| {
        let compact = ctx.content_rect().width() < 600.0;
        ui.set_width(520.0_f32.min((ctx.content_rect().width() - 32.0).max(280.0)));
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui
                    .add_sized(
                        [44.0, 44.0],
                        egui::Button::new(egui_phosphor::regular::X).frame(false),
                    )
                    .on_hover_text("Close")
                    .clicked();
            });
        });
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(88.0, 88.0)));
            ui.label(
                egui::RichText::new("Welcome to HookEcho")
                    .size(crate::ui::m3::T_HEADLINE)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(
                    "Choose a radar to get started. You can change it anytime in Settings.",
                )
                .weak(),
            );
        });
        ui.add_space(12.0);

        ui.vertical_centered(|ui| {
            if fr.rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Finding the nearest radar\u{2026}");
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            } else if ui
                .add_sized(
                    [220.0, 44.0],
                    egui::Button::new(format!(
                        "{}  Use my location",
                        egui_phosphor::regular::CROSSHAIR
                    )),
                )
                .on_hover_text(if cfg!(any(target_os = "android", target_arch = "wasm32")) {
                    "Asks for the location permission, picks the nearest radar, and gets out of the way"
                } else {
                    "Reads a local gpsd on :2947 and picks the nearest radar"
                })
                .clicked()
            {
                fr.locate();
            }
            ui.checkbox(&mut fr.save_home, "Save my location as Home")
                .on_hover_text("Home powers the local summary and spoken warnings within 30 miles. You can skip this and add Home later.");
        });
        if fr.refused {
            ui.small(if cfg!(any(target_os = "android", target_arch = "wasm32")) {
                "No position yet \u{2014} pick a radar below instead."
            } else {
                "No gpsd on this machine \u{2014} pick a radar below instead."
            });
        }

        ui.add_space(10.0);
        ui.add(
            egui::TextEdit::singleline(&mut fr.filter)
                .hint_text("Search by ID, city, or state\u{2026}")
                .desired_width(f32::INFINITY),
        );
        let needle = fr.filter.to_ascii_uppercase();
        crate::ui::style::glass(ui, 190).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 390.0).clamp(140.0, 280.0))
                .show(ui, |ui| {
                    for s in wxdata::sites::sites() {
                        if !needle.is_empty()
                            && !s.id.to_ascii_uppercase().contains(&needle)
                            && !s.city.to_ascii_uppercase().contains(&needle)
                            && !s.state.to_ascii_uppercase().contains(&needle)
                        {
                            continue;
                        }
                        let selected = settings.default_site == s.id;
                        let fill = if selected {
                            egui::Color32::from_rgba_unmultiplied(
                                accent.r(),
                                accent.g(),
                                accent.b(),
                                52,
                            )
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        let button = egui::Button::new(format!(
                            "{}  \u{2014}  {}, {}",
                            s.id, s.city, s.state
                        ))
                        .selected(selected)
                        .fill(fill)
                        .corner_radius(crate::ui::m3::R_SM)
                        .min_size(egui::vec2(ui.available_width(), 44.0));
                        if ui.add(button).clicked() {
                            settings.default_site = s.id.to_string();
                        }
                    }
                });
        });

        ui.add_space(10.0);
        let actions = |ui: &mut egui::Ui, finished: &mut Option<bool>| {
            let width = if compact {
                ui.available_width()
            } else {
                (ui.available_width() - 8.0) / 2.0
            };
            if ui
                .add_sized(
                    [width, 44.0],
                    egui::Button::new("Show me the radar")
                        .fill(accent)
                        .stroke(egui::Stroke::NONE),
                )
                .clicked()
            {
                *finished = Some(false);
            }
            if ui
                .add_sized(
                    [width, 44.0],
                    egui::Button::new("Take the 60-second tour"),
                )
                .on_hover_text("Four stops on the live map: the timeline, the products, where everything lives, and how to read a storm")
                .clicked()
            {
                *finished = Some(true);
            }
        };
        if compact {
            ui.vertical(|ui| actions(ui, &mut finished));
        } else {
            ui.horizontal(|ui| actions(ui, &mut finished));
        }
    });

    let finished = finished.map(|take_tour| Finish {
        site: settings.default_site.clone(),
        take_tour,
        located: false,
        location: None,
    });
    if finished.is_some() || !open || close {
        fr.open = false;
        fr.rx = None;
    }
    finished
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncovered_location_finishes_setup_without_inventing_a_station() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::gps::Fix::new(151.21, -33.87, chrono::Utc::now().timestamp_millis()).unwrap()).unwrap();
        let mut fr = FirstRun { open: true, rx: Some(crate::gps::Stream::new(rx, || {})), ..Default::default() };
        let mut settings = Settings::default();
        let original = settings.default_site.clone();
        let result = show(&egui::Context::default(), &mut fr, &mut settings).unwrap();
        assert!(result.site.is_empty() && result.located && !fr.open);
        assert_eq!(result.location, Some((151.21, -33.87)));
        assert_eq!(settings.default_site, original);
    }

    #[test]
    fn a_fix_picks_the_nearest_site_and_closes() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::gps::Fix::new(-97.5, 35.47, chrono::Utc::now().timestamp_millis()).unwrap()).unwrap(); // Oklahoma City, right by KTLX
        let mut fr = FirstRun {
            open: true,
            rx: Some(crate::gps::Stream::new(rx, || {})),
            save_home: true,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        // No frame needed: the fix short-circuits `show` before anything is drawn.
        let out = show(&ctx, &mut fr, &mut settings).expect("a fix finishes the card");
        assert_eq!(out.site, "KTLX");
        assert!(out.located && !out.take_tour);
        assert!(!fr.open);
        assert_eq!(settings.default_site, "KTLX");
        let home = settings.markers.iter().find(|marker| marker.home).expect("Home saved");
        assert!((home.lon + 97.5).abs() < 0.001 && (home.lat - 35.47).abs() < 0.001);
    }

    #[test]
    fn no_fix_leaves_the_card_up() {
        let mut fr = FirstRun {
            open: true,
            ..Default::default()
        };
        let mut settings = Settings::default();
        let ctx = egui::Context::default();
        ctx.begin_pass(Default::default());
        assert!(show(&ctx, &mut fr, &mut settings).is_none());
        let _ = ctx.end_pass();
        assert!(fr.open, "nothing was chosen, so the card stays");
    }
}
