//! The lightweight map and radar color chooser. Browsing choices never switches radar products.
use super::HookEchoApp;
use crate::colormap::{self, BUILTIN_PREFIX};
use crate::theme::glacier;
use crate::tiles::BasemapStyle;
use crate::ui::a11y::Named as _;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use wxdata::level2::Moment;

const MUTED: Color32 = Color32::from_rgb(174, 195, 210);
const INK: Color32 = Color32::from_rgb(235, 243, 250);

pub(super) fn shortcut(ui: &mut Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), egui::Sense::click());
    let response = response.named("Choose map and radar colors").on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter_at(rect);
    let active = response.hovered() || response.has_focus();
    painter.rect(
        rect,
        10,
        glacier::TINT,
        Stroke::new(1.0, if active { glacier::ACCENT } else { glacier::EDGE }),
        StrokeKind::Inside,
    );
    let icon = rect.left_center() + vec2(27.0, 0.0);
    painter.circle_filled(icon, 18.0, glacier::SELECTED);
    painter.text(icon, Align2::CENTER_CENTER, ph::PALETTE, FontId::proportional(23.0), glacier::ACCENT);
    painter.text(
        rect.left_center() + vec2(55.0, -10.0),
        Align2::LEFT_CENTER,
        "Map & colors",
        FontId::proportional(16.0),
        INK,
    );
    painter.text(
        rect.left_center() + vec2(55.0, 10.0),
        Align2::LEFT_CENTER,
        "Base map, colors and site marker",
        FontId::proportional(13.0),
        MUTED,
    );
    painter.text(
        rect.right_center() - vec2(18.0, 0.0),
        Align2::CENTER_CENTER,
        ph::CARET_RIGHT,
        FontId::proportional(16.0),
        glacier::ACCENT,
    );
    response.clicked()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    Map,
    Rain,
    Velocity,
    Site,
}

fn map_name(style: BasemapStyle) -> &'static str {
    match style {
        BasemapStyle::None => "No map",
        BasemapStyle::OpenTopoMap => "Terrain",
        _ => style.short_label(),
    }
}

fn map_hint(style: BasemapStyle) -> &'static str {
    match style {
        BasemapStyle::Obsidian => "Counties and major highways",
        BasemapStyle::Nocturne => "Cities and towns",
        BasemapStyle::Copper => "Major routes",
        BasemapStyle::Tidal => "Rivers and lakes",
        BasemapStyle::Frost => "Daylight view",
        _ => "Background map",
    }
}

fn short_name(name: &str) -> &str {
    name.split_once(" (").map_or(name, |(title, _)| title)
}

impl HookEchoApp {
    fn color_name(&self, moment: Moment) -> &str {
        let key = moment.short_name();
        if self.views.iter().any(|v| v.appearance.palettes.contains_key(key)) {
            "Scene palette"
        } else {
            self.settings
                .palettes
                .get(key)
                .map_or(colormap::default_name(moment, self.settings.theme), |v| {
                    v.strip_prefix(BUILTIN_PREFIX).unwrap_or("Custom palette")
                })
        }
    }

    pub(super) fn lean_colors(&mut self, ui: &mut Ui, height: f32, entering: bool) {
        let top = ui.cursor().top();
        let id = ui.make_persistent_id("color_tab");
        let initial = if self.lean_national_active() {
            Tab::Map
        } else if self.views[self.active].moment == Moment::Velocity {
            Tab::Velocity
        } else {
            Tab::Rain
        };
        let mut tab = if entering { initial } else { ui.data(|d| d.get_temp::<Tab>(id)).unwrap_or(initial) };
        let before = tab;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0;
            for (item, icon, label, name) in [
                (Tab::Map, ph::MAP_TRIFOLD, "Map", "Basemap"),
                (Tab::Rain, ph::CLOUD_RAIN, "Rain", "Rain intensity palette"),
                (Tab::Velocity, ph::WIND, "Velocity", "Velocity palette"),
                (Tab::Site, ph::BROADCAST, "Site", "Radar site marker"),
            ] {
                let selected = item == before;
                let color = if selected { glacier::ACCENT } else { INK };
                let text = RichText::new(label).size(if width < 75.0 { 12.0 } else { 14.0 }).color(color);
                let button = if width >= 98.0 {
                    glacier::tab(selected, (RichText::new(icon).size(18.0).color(color), text))
                } else {
                    glacier::tab(selected, text)
                };
                if ui
                    .add_sized([width, 44.0], button.frame_when_inactive(true).corner_radius(8))
                    .named_toggle(name, selected)
                    .clicked()
                {
                    tab = item;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(id, tab));
        let (current, hint) = match tab {
            Tab::Map => {
                let style = self.views[self.active].basemap;
                (map_name(style), map_hint(style))
            },
            Tab::Rain => (short_name(self.color_name(Moment::Reflectivity)), "Light → Heavy rain"),
            Tab::Velocity => (short_name(self.color_name(Moment::Velocity)), "Toward radar → Away"),
            Tab::Site => (self.settings.site_marker.label(), "Selected radar site"),
        };
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(hint).size(13.0).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(current).size(13.0).strong().color(glacier::ACCENT)).truncate());
            });
        });
        let space = (height - (ui.cursor().top() - top)).clamp(52.0, 338.0);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(tab)
            .auto_shrink([false, false])
            .min_scrolled_height(52.0)
            .max_height(space);
        if entering || before != tab {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| match tab {
            Tab::Map => self.lean_map_choices(ui),
            Tab::Rain => self.lean_palette_choices(ui, Moment::Reflectivity),
            Tab::Velocity => self.lean_palette_choices(ui, Moment::Velocity),
            Tab::Site => self.lean_site_markers(ui),
        });
    }

    fn lean_site_markers(&mut self, ui: &mut Ui) {
        use crate::settings::SiteMarker::{Sweep, Beacon, Focus, Diamond};
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        let id = self.views[self.active].site.as_deref().unwrap_or("KTLX");
        let current = self.settings.site_marker;
        let mut picked = None;
        for row in [[Sweep, Beacon], [Focus, Diamond]] {
            ui.horizontal(|ui| {
                for style in row {
                    let selected = style == current;
                    let (rect, response) = choice(ui, vec2(width, 100.0), selected,
                        &format!("Site marker: {}", style.label()));
                    if response.clicked() { picked = Some(style); }
                    let preview = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(width - 10.0, 60.0));
                    let painter = ui.painter_at(preview);
                    painter.rect_filled(preview, 6, Color32::from_rgb(13, 24, 36));
                    let center = preview.center() - vec2(26.0, 0.0);
                    style.paint(&painter, center, preview, id, None, true);
                    choice_label(ui, rect, rect.bottom() - 18.0, style.label(), selected);
                }
            });
        }
        if let Some(style) = picked {
            self.settings.site_marker = style;
            self.settings_checked = None;
        }
        if self.lean_national_active() {
            ui.label(RichText::new("The marker appears in local radar view.").color(MUTED));
        }
    }

    fn lean_map_choices(&mut self, ui: &mut Ui) {
        let current = self.views[self.active].basemap;
        let mut picked = None;
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        use BasemapStyle::{HighwaySpine, Obsidian, Nocturne, Copper, Tidal, Frost, Dark, Light,
            EsriImagery, OsmStandard, UsgsTopo, OpenTopoMap};
        // Keep the radar styles together above the fold, with the original maps below.
        let mut choices = [Obsidian, HighwaySpine, Nocturne, Copper, Tidal, Frost, Dark, Light,
            EsriImagery, OsmStandard, UsgsTopo, OpenTopoMap, BasemapStyle::None].into_iter();
        while let Some(first) = choices.next() {
            let second = choices.next();
            let width = if second.is_some() { width } else { ui.available_width() };
            ui.horizontal(|ui| {
                for style in std::iter::once(first).chain(second) {
                    let selected = style == current;
                    let (rect, response) =
                        choice(ui, vec2(width, 80.0), selected, &format!("Basemap: {}", style.label()));
                    if response.clicked() {
                        picked = Some(style);
                    }
                    let image = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(width - 10.0, 47.0));
                    crate::ui::basemap_picker::preview(ui, &mut self.tiles, image, style);
                    choice_label(ui, rect, rect.bottom() - 15.0, map_name(style), selected);
                }
            });
        }
        if let Some(style) = picked {
            self.set_lean_basemap(style);
        }
    }

    fn lean_palette_choices(&mut self, ui: &mut Ui, moment: Moment) {
        let current = self.color_name(moment);
        let (label, product) = if moment == Moment::Velocity {
            ("Velocity palette", "Velocity")
        } else {
            ("Rain intensity palette", "Rain")
        };
        if self.lean_national_active() && moment == Moment::Velocity {
            ui.label(RichText::new("Velocity colors apply to local radar.").color(MUTED));
        } else if !self.lean_national_active() && !self.analyst_open && self.views[self.active].moment != moment {
            ui.label(RichText::new(format!("Select {product} on the toolbar to see these colors.")).color(MUTED));
        }
        if current == "Scene palette" || current == "Custom palette" {
            ui.label(RichText::new(format!("{current} in use. Choose a style to replace it.")).color(glacier::ACCENT));
        }
        let mut picked = None;
        for (index, name) in colormap::palette_names(moment, self.settings.theme).enumerate() {
            if index == 3 {
                ui.add_space(3.0);
                ui.label(RichText::new("More colors").size(14.0).strong().color(MUTED));
            }
            let selected = name == current;
            let (rect, response) =
                choice(ui, vec2(ui.available_width(), 62.0), selected, &format!("{label}: {name}"));
            if response.clicked() {
                picked = Some(name);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            choice_label(ui, rect, rect.top() + 18.0, short_name(name), selected);
            let bar = Rect::from_min_max(rect.min + vec2(12.0, 33.0), rect.max - vec2(12.0, 11.0));
            let preview = if index == 0 && crate::theme::is_high_contrast(self.settings.theme) {
                crate::theme::high_contrast_alt_name(moment).unwrap_or(name)
            } else {
                name
            };
            color_strip(ui, bar, moment, preview);
        }
        if let Some(name) = picked {
            let default = colormap::default_name(moment, self.settings.theme);
            self.set_lean_palette(moment, (name != default).then(|| format!("{BUILTIN_PREFIX}{name}")));
        }
    }
}

pub(in crate::app) fn choice(ui: &mut Ui, size: egui::Vec2, selected: bool, name: &str) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.named_toggle(name, selected).on_hover_cursor(egui::CursorIcon::PointingHand);
    let (fill, edge) = if selected {
        (glacier::SELECTED, glacier::ACCENT)
    } else if response.hovered() {
        (Color32::from_rgb(42, 57, 72), Color32::from_rgb(129, 165, 187))
    } else {
        (Color32::from_rgb(30, 41, 53), Color32::from_rgb(56, 73, 89))
    };
    let border = if response.has_focus() {
        Stroke::new(2.0, INK)
    } else {
        Stroke::new(if selected { 1.5 } else { 1.0 }, edge)
    };
    ui.painter().rect(rect, 10, fill, border, StrokeKind::Inside);
    (rect, response)
}

pub(in crate::app) fn choice_label(ui: &Ui, rect: Rect, y: f32, text: &str, selected: bool) {
    let painter = ui.painter_at(rect);
    let size = if rect.width() < 160.0 { 13.0 } else { 15.0 };
    painter.text(
        pos2(rect.left() + 11.0, y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(size),
        if selected { glacier::ACCENT } else { INK },
    );
    if selected {
        let center = pos2(rect.right() - 18.0, y);
        painter.circle_filled(center, 9.0, glacier::ACCENT);
        painter.text(
            center,
            Align2::CENTER_CENTER,
            ph::CHECK,
            FontId::proportional(14.0),
            glacier::ON_ACCENT,
        );
    }
}

// Keep one tiny texture per visible palette in the context. Use the same stops and interpolation
// as the product legend, without parsing a .pal file on each radar frame.
fn color_strip(ui: &Ui, rect: Rect, moment: Moment, name: &'static str) {
    let key = egui::Id::new(("lean_color_preview", moment.index(), name));
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
        let alt = colormap::builtin_alt(name);
        let table = alt.as_ref().unwrap_or_else(|| colormap::default_table(moment));
        let (lo, hi) = match (table.stops.first(), table.stops.last()) {
            (Some(a), Some(b)) if b.value > a.value => (a.value, b.value),
            _ => moment.value_range(),
        };
        let colors = (0..256)
            .map(|i| {
                let [r, g, b, a] = table.sample(lo + (hi - lo) * i as f32 / 255.0).unwrap_or_default();
                Color32::from_rgba_unmultiplied(r, g, b, a)
            })
            .collect();
        let texture =
            ui.ctx().load_texture(name, egui::ColorImage::new([256, 1], colors), egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(key, texture.clone()));
        texture
    });
    egui::Image::new(&texture).corner_radius(5).paint_at(ui, rect);
    ui.painter().rect_stroke(rect, 5, Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
}
