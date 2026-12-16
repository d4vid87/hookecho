//! Quiet Dock for saved locations. Markers can also be dropped directly on the map.

use crate::settings::{Marker, Settings};
use crate::ui::a11y::Named;
use egui::{Color32, RichText, Stroke, TextureHandle};
use std::collections::HashMap;

/// Texture cache keyed by uploaded marker icon filename.
pub type IconTextures = HashMap<String, Option<TextureHandle>>;
pub const ICON_D: f32 = 24.0;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export function openPlacePush(id, name, lat, lon) {
  globalThis.hookechoPlacePush?.(id, name, lat, lon);
}
export function hasPlacePush() {
  return globalThis.hookechoHasPlacePush?.() ?? false;
}
export function syncPlacePush(markers) {
  globalThis.hookechoSyncPlacePush?.(markers);
}
"#)]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = openPlacePush)]
    fn open_place_push(id: &str, name: &str, lat: f64, lon: f64);
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = hasPlacePush)]
    fn has_place_push() -> bool;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = syncPlacePush)]
    fn sync_place_push(markers: &str);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_push_button(ui: &mut egui::Ui, marker: &Marker) {
    let label = "Notify me about this place";
    let bell = RichText::new(egui_phosphor::regular::BELL).size(17.);
    let button = egui::Button::new((bell, label)).corner_radius(8).frame_when_inactive(false);
    if ui.add_sized([ui.available_width(), 44.],button).named(label).clicked() {
        open_place_push(&marker.id, &marker.name, marker.lat, marker.lon);
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn sync_web_push_places(markers: &[Marker]) {
    type Point = (String, String, f64, f64);
    thread_local! {
        static LAST: std::cell::RefCell<Vec<Point>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    if !has_place_push() {
        LAST.with_borrow_mut(Vec::clear);
        return;
    }
    LAST.with_borrow_mut(|last| {
        if last.len() == markers.len() && last.iter().zip(markers).all(|(old, marker)| {
            old.0 == marker.id && old.1 == marker.name && old.2 == marker.lat && old.3 == marker.lon
        }) {
            return;
        }
        last.clear();
        last.extend(markers.iter().map(|m| (m.id.clone(), m.name.clone(), m.lat, m.lon)));
        if let Ok(json) = serde_json::to_string(last) {
            sync_place_push(&json);
        }
    });
}

const BG: Color32 = Color32::from_rgb(16, 36, 54);
const CARD: Color32 = Color32::from_rgb(25, 52, 74);
const BLUE: Color32 = Color32::from_rgb(40, 107, 195);
const BORDER: Color32 = Color32::from_rgb(66, 99, 122);
const MUTED: Color32 = Color32::from_rgb(163, 191, 209);

const ICONS: [(&str, &str, &str); 5] = [
    ("home", "Home", egui_phosphor::regular::HOUSE),
    ("work", "Work", egui_phosphor::regular::BRIEFCASE),
    ("car", "Car", egui_phosphor::regular::CAR),
    ("place", "Place", egui_phosphor::regular::MAP_PIN),
    ("favorite", "Favorite", egui_phosphor::regular::STAR),
];

pub fn builtin_icon(icon: Option<&str>, home: bool) -> Option<&'static str> {
    let key = icon.and_then(|s| s.strip_prefix("builtin:"));
    ICONS.iter().find(|(id, _, _)| Some(*id) == key).map(|(_, _, glyph)| *glyph)
        .or_else(|| (icon.is_none() && home).then_some(egui_phosphor::regular::HOUSE))
}


#[derive(Default, Clone)]
pub(crate) struct PlaceBriefing {
    pub alerts: Vec<String>,
    pub alerts_status: String,
    pub radar: String,
    pub next_change: Option<String>,
    pub forecast: String,
    pub forecast_source: String,
}

pub(crate) type ForecastKey = (i32, i32);
pub(crate) type ForecastReply = std::sync::mpsc::Receiver<Result<wxdata::forecast::PointForecast, String>>;

#[derive(Default)]
pub struct MarkerWindow {
    pub open: bool,
    pub query: String,
    pub searching: bool,
    pub status: Option<String>,
    pub removed: Option<usize>,
    pub deleted: Option<(usize, crate::settings::Marker)>,
    pub focus: Option<usize>,
    pub pending_name: Option<String>,
    pub pending_icon: Option<String>,
    pub results: Vec<(String, String, f64, f64)>,
    pub chosen: Option<(String, f64, f64)>,
    pub(crate) briefings: HashMap<String, PlaceBriefing>,
    pub(crate) briefings_at: Option<wxdata::clock::Instant>,
    pub(crate) forecast_pending: Option<(ForecastKey, ForecastReply)>,
    pub(crate) forecast_errors: HashMap<ForecastKey, (wxdata::clock::Instant, String)>,
    pub(crate) forecast_place: Option<usize>,
    pub(crate) view_place: Option<usize>,

    selected: Option<String>,
    adding: bool,
    new_name: String,
    new_address: String,
    new_icon: String,
}

impl MarkerWindow {
    pub(crate) fn open_add(&mut self) {
        self.open = true;
        self.adding = true;
        self.selected = None;
        self.new_name.clear();
        self.new_address.clear();
        self.new_icon = "place".into();
    }

    pub(crate) fn open_marker(&mut self, id: &str) {
        self.open = true;
        self.adding = false;
        self.selected = Some(id.to_owned());
    }

    /// Return the address to geocode; the app adds and centers the resolved marker.
    #[must_use]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        settings: &mut Settings,
        icon_tex: &IconTextures,
        drawer: &mut crate::ui::drawer::Drawer,
        metric: bool,
    ) -> Option<String> {
        let mut open = self.open;
        let mut go = None;
        let mut make_home = None;
        self.removed = None;
        self.focus = None;
        self.chosen = None;
        self.forecast_place = None;
        self.view_place = None;
        let Some(window) = drawer.page_sized_fixed(
            ctx, "Location Markers", &mut open, 420.0,
            egui::Window::new("Location Markers"),
        ) else {
            self.open = open;
            return None;
        };
        window.show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.scope(|ui| {
                ui.visuals_mut().widgets.noninteractive.bg_fill = BG;
                ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_rgb(29, 58, 80);
                ui.painter().rect_filled(ui.max_rect(), 10.0, BG);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("YOUR MAP / LOCATIONS").monospace().size(10.0).color(MUTED));
                    ui.label(RichText::new("Your places").size(24.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new("Current alerts and forecasts for the places you check most.").size(12.0).color(MUTED));
                    ui.add_space(15.0);
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 89.0).max(90.0);
                        let field = ui.add(egui::TextEdit::singleline(&mut self.query)
                            .hint_text("City, address, or place").desired_width(width));
                        if field.changed() { self.results.clear(); }
                        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let clicked = ui.add_enabled(!self.searching, primary_button(if self.searching { "Searching…" } else { "Search" })).clicked();
                        if (clicked || entered) && !self.searching && !self.query.trim().is_empty() {
                            self.pending_name = None;
                            self.pending_icon = None;
                            self.results.clear();
                            go = Some(self.query.trim().to_string());
                        }
                    });
                    if let Some(status) = &self.status {
                        ui.label(RichText::new(status).size(11.0).color(MUTED));
                    }
                    if !self.results.is_empty() {
                        ui.add_space(5.0);
                        ui.label(RichText::new("Choose the correct address").size(11.0).color(MUTED));
                        for (name, address, lat, lon) in &self.results {
                            if ui.add_sized([ui.available_width(), 38.0], egui::Button::new(
                                RichText::new(address).size(12.0).color(Color32::WHITE)
                            ).fill(CARD).stroke(Stroke::new(1.0, BORDER))).named(address).clicked() {
                                self.chosen = Some((name.clone(), *lat, *lon));
                            }
                        }
                        if self.chosen.is_some() { self.results.clear(); }
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Saved places").size(12.0).strong().color(Color32::WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{} markers", settings.markers.len())).size(11.0).color(MUTED));
                        });
                    });
                    ui.add_space(5.0);
                    if settings.markers.is_empty() {
                        egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(10.0).inner_margin(egui::Margin::same(14))
                            .show(ui, |ui| { ui.label("No places saved yet. Search above or add a place below."); });
                    }
                    for (i, marker) in settings.markers.iter().enumerate() {
                        let selected = self.selected.as_deref() == Some(marker.id.as_str());
                        let icon = builtin_icon(marker.icon.as_deref(), marker.home)
                            .unwrap_or(egui_phosphor::regular::MAP_PIN);
                        let fill = if selected { Color32::from_rgb(33, 76, 114) } else { CARD };
                        let card = egui::Frame::new().fill(fill)
                            .stroke(Stroke::new(1.0, if selected { Color32::from_rgb(145, 207, 255) } else { BORDER }))
                            .corner_radius(10.0).inner_margin(egui::Margin::symmetric(11, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    egui::Frame::new().fill(Color32::from_rgb(36, 77, 117))
                                        .corner_radius(8.0).inner_margin(egui::Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            if let Some(tex) = marker.icon.as_ref().and_then(|n| icon_tex.get(n)).and_then(|t| t.as_ref()) {
                                                ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(17.0, 17.0)));
                                            } else {
                                                ui.label(RichText::new(icon).size(17.0).color(Color32::from_rgb(158, 215, 255)));
                                            }
                                        });
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(&marker.name).strong().color(Color32::WHITE));
                                        ui.label(RichText::new(format!("{:.4}, {:.4}", marker.lat, marker.lon)).size(11.0).color(MUTED));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(egui_phosphor::regular::CARET_RIGHT).color(MUTED));
                                    });
                                });
                                if let Some(briefing) = self.briefings.get(&marker.id) {
                                    ui.add_space(5.0);
                                    for alert in &briefing.alerts {
                                        ui.label(RichText::new(alert).strong().color(Color32::from_rgb(255, 199, 94)));
                                    }
                                    ui.label(RichText::new(&briefing.alerts_status).small().color(MUTED));
                                    ui.label(RichText::new(&briefing.radar).small().color(MUTED));
                                    ui.label(&briefing.forecast);
                                    ui.label(RichText::new(&briefing.forecast_source).small().color(MUTED));
                                }
                            });
                        if ui.interact(card.response.rect, ui.id().with(("marker_card", &marker.id)), egui::Sense::click()).clicked() {
                            self.selected = Some(marker.id.clone());
                            self.focus = Some(i);
                        }
                        ui.horizontal(|ui| {
                            if ui.button("View radar here").named(&format!("View radar at {}", marker.name)).clicked() {
                                self.view_place = Some(i);
                            }
                            if ui.button("Forecast details").clicked() { self.forecast_place = Some(i); }
                        });
                        ui.add_space(5.0);
                    }
                    ui.add_space(5.0);
                    if ui.add_sized([ui.available_width(), 35.0], primary_button(
                        if self.adding { "Adding a place" } else { "+ Add a place" }
                    )).named("Add a place").clicked() {
                        if self.adding { self.adding = false; } else { self.open_add(); }
                    }
                    if self.adding {
                        ui.add_space(10.0);
                        egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(10.0).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new("Name this place").size(11.0).color(MUTED));
                                let name = ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("e.g. Family cabin").desired_width(ui.available_width()));
                                crate::ui::a11y::record_target(&name, "Custom location name");
                                ui.add_space(6.0);
                                ui.label(RichText::new("Address or place").size(11.0).color(MUTED));
                                let address = ui.add(egui::TextEdit::singleline(&mut self.new_address).hint_text("City, address, or place").desired_width(ui.available_width()));
                                crate::ui::a11y::record_target(&address, "Custom location address");
                                ui.add_space(8.0);
                                icon_choices(ui, &mut self.new_icon);
                                ui.add_space(8.0);
                                if ui.add_sized([ui.available_width(), 32.0], primary_button("Save marker")).named("Save marker").clicked() {
                                    if self.new_address.trim().is_empty() {
                                        self.status = Some("Enter an address or place first.".into());
                                    } else if !self.searching {
                                        self.pending_name = (!self.new_name.trim().is_empty()).then(|| self.new_name.trim().to_string());
                                        self.pending_icon = Some(format!("builtin:{}", self.new_icon));
                                        go = Some(self.new_address.trim().to_string());
                                        self.adding = false;
                                    }
                                }
                            });
                    } else if let Some(i) = self.selected.as_deref().and_then(|id| crate::settings::marker_index(&settings.markers, id)) {
                        ui.add_space(10.0);
                        let marker = &mut settings.markers[i];
                        if marker_editor(ui, marker, i, icon_tex, metric, &mut self.removed) {
                            make_home = Some(i);
                        }
                    } else {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Choose a place to center the map, or add one with its own icon.").size(11.0).color(MUTED));
                    }
                });
            });
        });
        if let Some(i) = make_home { set_home(&mut settings.markers, i); }
        if let Some(i) = self.removed {
            self.deleted = Some((i, settings.markers.remove(i)));
            self.selected = None;
        }
        self.open = open;
        go
    }
}

fn primary_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
        .fill(BLUE).stroke(Stroke::new(1.0, Color32::from_rgb(112, 178, 251)))
        .corner_radius(8.0)
}

fn icon_choices(ui: &mut egui::Ui, selected: &mut String) -> bool {
    let mut changed = false;
    ui.label(RichText::new("Marker icon").size(11.0).color(MUTED));
    ui.horizontal_wrapped(|ui| {
        for (id, label, glyph) in ICONS {
            let active = selected == id;
            if ui.add(egui::Button::new(format!("{glyph} {label}"))
                .fill(if active { BLUE } else { CARD })
                .stroke(Stroke::new(1.0, if active { Color32::from_rgb(154, 212, 255) } else { BORDER }))
                .corner_radius(8.0)).clicked() {
                *selected = id.into();
                changed = true;
            }
        }
    });
    changed
}

pub(crate) fn watch_radius(ui: &mut egui::Ui, label: &str, radius_mi: &mut f64, metric: bool) -> bool {
    let scale = if metric { crate::geo::KM_PER_MILE } else { 1.0 };
    let (max, suffix) = if metric { (320.0, " km") } else { (200.0, " mi") };
    let current = *radius_mi * scale;
    let mut shown = current;
    ui.horizontal_wrapped(|ui| {
        let caption = ui.label(label);
        let response = ui.add(egui::DragValue::new(&mut shown)
            .range(0.0..=max).clamp_existing_to_range(false)
            .speed(1.0).max_decimals(0).suffix(suffix))
            .labelled_by(caption.id);
        crate::ui::a11y::record_target(&response, label);
    });
    if !shown.is_finite() || shown == current { return false; }
    let updated = shown.clamp(0.0, max) / scale;
    let changed = updated != *radius_mi;
    *radius_mi = updated;
    changed
}

pub(crate) fn set_home(markers: &mut [Marker], home: usize) {
    for (i, marker) in markers.iter_mut().enumerate() {
        marker.home = i == home;
    }
}

pub(crate) fn marker_editor(ui: &mut egui::Ui, marker: &mut Marker, i: usize, icon_tex: &IconTextures, metric: bool, remove: &mut Option<usize>) -> bool {
    let mut make_home = false;
    egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, BORDER))
        .corner_radius(10.0).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("PLACE DETAILS").monospace().size(10.0).color(MUTED));
            let name_label = ui.label("Place name");
            let name = ui.add(egui::TextEdit::singleline(&mut marker.name)
                .id(egui::Id::new(("marker-manager-name", &marker.id))).desired_width(ui.available_width()))
                .labelled_by(name_label.id);
            crate::ui::a11y::record_target(&name, "Place name");
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Latitude");
                ui.add(egui::DragValue::new(&mut marker.lat).range(-90.0..=90.0).speed(0.01).max_decimals(4));
                ui.label("Longitude");
                ui.add(egui::DragValue::new(&mut marker.lon).range(-180.0..=180.0).speed(0.01).max_decimals(4));
            });
            let radius_label = if marker.home { "Home radius" } else { "Watch radius" };
            watch_radius(ui, radius_label, &mut marker.alert_radius_mi, metric);
            let home = ui.radio(marker.home, "Set as Home");
            crate::ui::a11y::record_target(&home, "Set as Home");
            if home.clicked() {
                make_home = true;
            }
            #[cfg(target_arch = "wasm32")]
            web_push_button(ui, marker);
            ui.label(RichText::new("Video stream URL").size(11.0).color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut marker.video_url).id(egui::Id::new(("marker-manager-video", &marker.id))).hint_text("Optional HLS or MJPEG URL").desired_width(ui.available_width()));
            ui.add_space(7.0);
            let mut choice = marker.icon.as_deref().and_then(|v| v.strip_prefix("builtin:"))
                .unwrap_or(if marker.icon.is_some() { "" } else if marker.home { "home" } else { "place" }).to_string();
            if icon_choices(ui, &mut choice) {
                marker.icon = Some(format!("builtin:{choice}"));
            }
            if let Some(tex) = marker.icon.as_ref().and_then(|n| icon_tex.get(n)).and_then(|t| t.as_ref()) {
                ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(20.0, 20.0)));
            }
            if !cfg!(target_arch = "wasm32") && ui.button("Upload custom icon…").clicked() {
                crate::dialog::request_open(crate::dialog::ImportKind::MarkerIcon, marker.id.clone());
            }
            ui.add_space(6.0);
            if ui.button(format!("{} Remove place", egui_phosphor::regular::TRASH)).named("Remove place").clicked() {
                *remove = Some(i);
            }
        });
    make_home
}

/// Store a bounded icon under its content identity, so equal upload names cannot alias markers.
pub(crate) fn store_icon(src: &std::path::Path) -> Result<String, String> {
    let dir = Settings::marker_icons_dir().ok_or("Marker icon storage is unavailable")?;
    store_icon_in(src, &dir).map_err(|error| error.to_string())
}

fn store_icon_in(src: &std::path::Path, dir: &std::path::Path) -> anyhow::Result<String> {
    use sha2::{Digest, Sha256};
    let image = crate::image_load::decode(&crate::image_load::read(src)?)?;
    let icon = image::DynamicImage::ImageRgba8(image).thumbnail(96, 96);
    let mut output = std::io::Cursor::new(Vec::new());
    icon.write_to(&mut output, image::ImageFormat::Png)?;
    let bytes = output.into_inner();
    let name = format!("{:x}.png", Sha256::digest(&bytes));
    std::fs::create_dir_all(dir)?;
    crate::settings::atomic_write(&dir.join(&name), &bytes)?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::builtin_icon;
    #[test]
    fn built_in_icons_and_home_fallback() {
        assert_eq!(builtin_icon(Some("builtin:car"), false), Some(egui_phosphor::regular::CAR));
        assert_eq!(builtin_icon(None, true), Some(egui_phosphor::regular::HOUSE));
        assert_eq!(builtin_icon(Some("photo.png"), false), None);
    }

    #[test]
    fn uploads_with_the_same_name_keep_distinct_bounded_icons() {
        let root = std::env::temp_dir().join(format!("hookecho-marker-icons-{}", std::process::id()));
        let destination = root.join("stored");
        let mut names = Vec::new();
        for (folder, color) in [("first", [255, 0, 0, 255]), ("second", [0, 0, 255, 255])] {
            let directory = root.join(folder);
            std::fs::create_dir_all(&directory).unwrap();
            let path = directory.join("icon.png");
            image::RgbaImage::from_pixel(1200, 600, image::Rgba(color)).save(&path).unwrap();
            let name = super::store_icon_in(&path, &destination).unwrap();
            let stored = image::open(destination.join(&name)).unwrap().into_rgba8();
            assert_eq!(stored.dimensions(), (96, 48));
            assert_eq!(stored.get_pixel(0, 0).0, color);
            assert_eq!(name, super::store_icon_in(&path, &destination).unwrap(), "identical imports reuse their identity");
            names.push(name);
        }
        assert_ne!(names[0], names[1]);
        let invalid = root.join("invalid.png");
        std::fs::write(&invalid, b"not an image").unwrap();
        assert!(super::store_icon_in(&invalid, &destination).is_err());
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod identity_ui_tests {
    use super::*;

    #[test]
    fn remove_place_emits_the_exact_marker_for_undo() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::base());
        let mut settings = Settings { markers: serde_json::from_str(r#"[
            {"id":"a","name":"First","lat":40.0,"lon":-95.0},
            {"id":"b","name":"Target","lat":41.0,"lon":-94.0}]
        "#).unwrap(), ..Default::default() };
        let original = settings.markers.clone();
        let mut window = MarkerWindow { open: true, selected: Some("b".into()), ..Default::default() };
        let mut drawer = crate::ui::drawer::Drawer::default();
        let textures = IconTextures::default();
        let mut frame = |events| {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1000.0))), events, ..Default::default()
            }, |ui| {
                drawer.begin_frame(ui.ctx());
                let _ = window.show(ui.ctx(), &mut settings, &textures, &mut drawer, false);
            })
        };
        let _ = frame(vec![]);
        let output = frame(vec![]);
        let position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.contains("Remove place") => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).expect("remove control is drawn");
        let _ = frame(vec![egui::Event::PointerMoved(position),
            egui::Event::PointerButton { pos: position, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: position, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }]);
        assert_eq!(settings.markers.len(), 1);
        let (index, deleted) = window.deleted.take().expect("UI retains deletion for Undo");
        assert_eq!(index, 1);
        assert_eq!(deleted, original[1]);
        assert!(crate::settings::restore_deleted_marker(&mut settings.markers, index, deleted));
        assert_eq!(settings.markers, original);
    }

    #[test]
    fn editor_keeps_target_when_an_earlier_marker_is_deleted() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::base());
        let mut settings = Settings { markers: serde_json::from_str(r#"[
            {"id":"a","name":"Same","lat":40.0,"lon":-95.0},
            {"id":"b","name":"Same","lat":41.0,"lon":-94.0}]
        "#).unwrap(), ..Default::default() };
        let mut window = MarkerWindow { open: true, selected: Some("b".into()), ..Default::default() };
        let mut drawer = crate::ui::drawer::Drawer::default();
        let textures = IconTextures::default();
        settings.markers.remove(0);
        let mut frame = |events| {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1000.0))),
                events,
                ..Default::default()
            }, |ui| {
                let ctx = ui.ctx();
                drawer.begin_frame(ctx);
                let _ = window.show(ctx, &mut settings, &textures, &mut drawer, false);
            })
        };
        let _ = frame(vec![]);
        let output = frame(vec![]);
        let text_position = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Same" => Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).next_back().expect("selected marker name is drawn");
        let _ = frame(vec![
            egui::Event::PointerMoved(text_position),
            egui::Event::PointerButton { pos: text_position, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: text_position, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        let modifiers = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let _ = frame(vec![
            egui::Event::Key { key: egui::Key::A, physical_key: Some(egui::Key::A), pressed: true, repeat: false, modifiers },
            egui::Event::Text("Renamed target".into()),
        ]);
        assert_eq!(settings.markers.len(), 1);
        assert_eq!(settings.markers[0].id, "b");
        assert_eq!(settings.markers[0].name, "Renamed target");
    }
}
