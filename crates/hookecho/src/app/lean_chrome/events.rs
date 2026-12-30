use super::*;
// Curated UTC bookmarks mirror site/src/content/storms. Scan availability is checked by the archive.
pub(super) type Event = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    f64,
    f64,
    f64,
);
pub(super) const EVENTS: &[Event] = &[
    (
        "Rolling Fork, 2023",
        "Mississippi MS tornado",
        "KDGX",
        "2023-03-25T00:05:00Z",
        -90.877,
        32.907,
        9.0,
    ),
    (
        "Hurricane Ian, 2022",
        "Florida FL hurricane surge",
        "KTBW",
        "2022-09-28T19:05:00Z",
        -81.92,
        26.68,
        8.0,
    ),
    (
        "Mayfield and the quad-state, 2021",
        "Kentucky KY tornado",
        "KPAH",
        "2021-12-11T04:00:00Z",
        -88.6367,
        36.7417,
        9.0,
    ),
    (
        "The Midwest derecho, 2020",
        "Iowa IA Illinois IL wind derecho",
        "KDVN",
        "2020-08-10T17:00:00Z",
        -91.6656,
        41.9779,
        8.0,
    ),
    (
        "Hurricane Harvey, 2017",
        "Houston Texas TX hurricane flood",
        "KHGX",
        "2017-08-27T12:00:00Z",
        -95.36,
        29.76,
        8.0,
    ),
    (
        "El Reno, 2013",
        "Oklahoma OK tornado",
        "KTLX",
        "2013-05-31T23:05:00Z",
        -97.9548,
        35.5323,
        9.0,
    ),
    (
        "Moore, 2013",
        "Oklahoma OK tornado",
        "KTLX",
        "2013-05-20T20:20:00Z",
        -97.4867,
        35.3395,
        10.0,
    ),
    (
        "Joplin, 2011",
        "Missouri MO tornado",
        "KSGF",
        "2011-05-22T22:40:00Z",
        -94.5133,
        37.0842,
        9.0,
    ),
    (
        "Tuscaloosa–Birmingham, 2011",
        "Alabama AL tornado",
        "KBMX",
        "2011-04-27T22:10:00Z",
        -87.5692,
        33.2098,
        9.0,
    ),
    (
        "Greensburg, 2007",
        "Kansas KS tornado",
        "KDDC",
        "2007-05-05T02:45:00Z",
        -99.2926,
        37.6042,
        10.0,
    ),
    (
        "Hurricane Katrina, 2005",
        "Louisiana LA hurricane New Orleans",
        "KLIX",
        "2005-08-29T11:10:00Z",
        -89.5253,
        29.3547,
        8.0,
    ),
    (
        "Bridge Creek–Moore, 1999",
        "Oklahoma OK tornado",
        "KTLX",
        "1999-05-04T00:20:00Z",
        -97.4867,
        35.3395,
        9.0,
    ),
];
fn search(query: &str) -> impl Iterator<Item = Event> + '_ {
    EVENTS
        .iter()
        .copied()
        .filter(move |(name, tags, site, at, ..)| {
            let text = format!("{name} {tags} {site} {at}").to_lowercase();
            query
                .split_whitespace()
                .all(|term| text.contains(&term.to_lowercase()))
        })
}
fn archive_target(date: &str, time: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if date.len() != 10 || time.len() != 5 {
        return None;
    }
    let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let minute = chrono::NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    let at = day.and_time(minute).and_utc();
    (day >= wxdata::level2::ARCHIVE_START && at <= now).then_some(at)
}

impl HookEchoApp {
    pub(super) fn open_archive_scan(
        &mut self,
        ctx: &egui::Context,
        site: &str,
        center: (f64, f64),
        zoom: f64,
        at: DateTime<Utc>,
    ) {
        if self.worldwide_view() {
            self.return_to_radar(ctx);
        }
        if self.lean_national_active() {
            self.open_lean_radar(ctx);
        }
        self.layer_prefs_mut().models = false;
        let view = &mut self.views[self.active];
        // A bookmark can point into today's listing or a different scan on the same day.
        view.timeline.go_head();
        view.timeline.replay_span_min = 0;
        view.reset_radar_provider();
        view.camera_motion.cancel();
        view.camera.pitch_deg = 0.;
        view.camera.bearing_deg = 0.;
        view.show_radar = true;
        self.goto_view(site, center.0, center.1, zoom, Some(at));
        self.autoplay_pending = false;
    }

    pub(super) fn event_library(&mut self, ui: &mut egui::Ui) -> bool {
        use egui::{Button, RichText, TextEdit};
        let ink = crate::workspace_style::active();
        let id = ui.id().with("storm-library");
        let now = Utc::now();
        let view = &self.views[self.active];
        let station = view.site.clone();
        let following = view.timeline.following;
        let initial = if following {
            None
        } else {
            view.timeline.selected_time()
        }
        .unwrap_or(now - chrono::Duration::days(1));
        let mut query = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let edit = id.with((&station, following, view.timeline.date));
        let (mut date, mut time) = ui
            .data(|d| d.get_temp::<(String, String)>(edit))
            .unwrap_or_else(|| {
                (
                    initial.date_naive().to_string(),
                    initial.format("%H:%M").to_string(),
                )
            });
        ui.spacing_mut().item_spacing.y = 6.;
        let mut live = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Storm archive").size(19.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if following {
                    ui.weak(format!("{} storms", EVENTS.len()));
                } else {
                    live = ui.button("Go live").named("Archive go live").clicked();
                }
            });
        });
        if live {
            self.apply_palette(PaletteAction::GoLive, ui.ctx());
            return true;
        }
        ui.add_sized(
            [ui.available_width(), 38.],
            TextEdit::singleline(&mut query)
                .vertical_align(egui::Align::Center)
                .margin(egui::Margin::symmetric(9, 4))
                .hint_text("Search by city, storm, year or radar")
                .char_limit(64),
        )
        .named("Search storms");
        let mut opened = false;
        egui::ScrollArea::vertical()
            .id_salt("events")
            .max_height((ui.ctx().content_rect().height() - 338.).clamp(106., 218.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut found = false;
                for (name, _, site, at, lon, lat, z) in search(&query) {
                    found = true;
                    let label = format!("{name}\n{site}   ·   {}   {} UTC", &at[..10], &at[11..16]);
                    if ui
                        .add_sized(
                            [ui.available_width(), 50.],
                            Button::new(RichText::new(label).size(13.5))
                                .right_text(
                                    RichText::new(egui_phosphor::regular::PLAY)
                                        .color(ink.secondary)
                                        .size(17.),
                                )
                                .wrap(),
                        )
                        .named(&format!("Replay {name}"))
                        .clicked()
                    {
                        if let Ok(t) = at.parse() {
                            self.open_archive_scan(ui.ctx(), site, (lon, lat), z, t);
                            opened = true;
                        }
                    }
                }
                if !found {
                    ui.weak("No matching storms. Try another search or use a date below.");
                }
            });
        ui.data_mut(|d| d.insert_temp(id, if opened { String::new() } else { query }));
        if opened {
            return true;
        }
        ui.separator();
        let Some(site) = station else {
            ui.label("Select a radar station to open a specific date.");
            return false;
        };
        ui.label(RichText::new("Jump to a scan · UTC").strong());
        let submit = ui
            .horizontal(|ui| {
                let w = ui.available_width() - ui.spacing().item_spacing.x;
                let day = ui
                    .add_sized(
                        [w * 0.60, 40.],
                        TextEdit::singleline(&mut date)
                            .vertical_align(egui::Align::Center)
                            .margin(egui::Margin::symmetric(9, 4))
                            .hint_text("YYYY-MM-DD")
                            .char_limit(10),
                    )
                    .named("Archive date");
                let clock = ui
                    .add_sized(
                        [w * 0.40, 40.],
                        TextEdit::singleline(&mut time)
                            .vertical_align(egui::Align::Center)
                            .margin(egui::Margin::symmetric(9, 4))
                            .hint_text("HH:MM")
                            .char_limit(5),
                    )
                    .named("Archive time");
                (day.lost_focus() || clock.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
            })
            .inner;
        let target = archive_target(&date, &time, now);
        ui.data_mut(|d| d.insert_temp(edit, (date, time)));
        if target.is_none() {
            ui.label(format!(
                "Use YYYY-MM-DD and HH:MM from {} up to now.",
                wxdata::level2::ARCHIVE_START
            ));
        }
        let launch = ui
            .add_enabled(
                target.is_some(),
                Button::new(
                    RichText::new(format!("Open {site} replay"))
                        .color(ink.bg)
                        .strong(),
                )
                .fill(ink.accent)
                .min_size(egui::vec2(ui.available_width(), 44.)),
            )
            .named("Open station replay");
        if let Some(at) = target.filter(|_| submit || launch.clicked()) {
            let camera = &self.views[self.active].camera;
            let center = crate::render::mercator::world_to_lonlat(camera.center.0, camera.center.1);
            self.open_archive_scan(ui.ctx(), &site, center, camera.zoom, at);
            return true;
        }
        false
    }
}
#[test]
fn archive_rejects_invalid_or_future_scans() {
    let now = "2024-03-01T00:01:00Z".parse().unwrap();
    assert_eq!(
        archive_target("2024-02-29", "23:59", now),
        Some(now - chrono::Duration::minutes(2))
    );
    for (date, time) in [
        ("2024-03-01", "00:02"),
        ("2023-02-29", "00:00"),
        ("2024-02-29", "24:00"),
        ("1900-01-01", "12:00"),
    ] {
        assert!(archive_target(date, time, now).is_none());
    }
}
#[test]
fn storm_library_matches_and_parses() {
    assert_eq!(search("tornado moore 2013").count(), 1);
    assert_eq!(search("KTBW 2022-09").count(), 1);
    for (_, _, _, t, ..) in EVENTS {
        assert!(t.parse::<DateTime<Utc>>().is_ok());
    }
}
