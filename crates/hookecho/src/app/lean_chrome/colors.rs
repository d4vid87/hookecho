//! The lightweight map and radar color chooser. Browsing choices never switches radar products.
use super::HookEchoApp;
use crate::colormap::{self, BUILTIN_PREFIX};
use crate::settings::{AlertStyle, DEFAULT_GATE_DBZ};
use crate::theme::glacier;
use crate::tiles::BasemapStyle;
use crate::ui::a11y::Named as _;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use wxdata::level2::Moment;

const MUTED: Color32 = Color32::from_rgb(174, 195, 210);
const INK: Color32 = Color32::from_rgb(235, 243, 250);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    Map,
    Palette(Moment),
    Layers,
    Site,
    Alerts,
}

pub(super) const TABS: [(Tab, &str, &str, &str); 11] = [
    (Tab::Map, ph::MAP_TRIFOLD, "Map", "Basemap"),
    (Tab::Palette(Moment::Reflectivity), ph::CLOUD_RAIN, "Rain", "Rain intensity palette"),
    (Tab::Palette(Moment::Velocity), ph::WIND, "Velocity", "Velocity palette"),
    (Tab::Palette(Moment::CorrelationCoefficient), ph::CIRCLES_THREE, "CC", "Correlation coefficient palette"),
    (Tab::Palette(Moment::DifferentialReflectivity), ph::DROP, "ZDR", "Differential reflectivity palette"),
    (Tab::Palette(Moment::SpectrumWidth), ph::ARROWS_OUT_LINE_HORIZONTAL, "SW", "Spectrum width palette"),
    (Tab::Palette(Moment::DifferentialPhase), ph::WAVE_SINE, "PHI", "Differential phase palette"),
    (Tab::Palette(Moment::SpecificDifferentialPhase), ph::CHART_LINE, "KDP", "Specific differential phase palette"),
    (Tab::Layers, ph::STACK, "Layers", "Radar layer palettes"),
    (Tab::Site, ph::BROADCAST, "Site", "Radar site marker"),
    (Tab::Alerts, ph::WARNING, "Alerts", "Alert polygons"),
];

fn initial_tab(national: bool, moment: Moment) -> Tab {
    if national {
        Tab::Map
    } else {
        Tab::Palette(moment)
    }
}

fn tab_columns(width: f32) -> usize {
    if width >= 11.0 * 44.0 + 10.0 * 4.0 { TABS.len() } else { 6 }
}

fn color_tabs(ui: &mut Ui, tab: &mut Tab) {
    let before = *tab;
    let columns = tab_columns(ui.available_width());
    for row in TABS.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() + 4.0) / row.len() as f32 - 4.0;
            let size = if width < 51.0 { 11.0 } else if width < 60.0 { 12.0 } else { 13.0 };
            for &(item, icon, label, name) in row {
                let selected = item == before;
                let label = if width < 49. && label == "Velocity" { "VEL" } else { label };
                let (rect, response) = choice(ui, vec2(width, 42.0), selected, name);
                let painter = ui.painter_at(rect);
                let center = rect.center();
                let color = if selected { glacier::ACCENT } else { MUTED };
                painter.text(center - vec2(0.0, 8.5), Align2::CENTER_CENTER, icon, FontId::proportional(18.0), color);
                painter.text(center + vec2(0.0, 10.0), Align2::CENTER_CENTER, label, FontId::proportional(size), INK);
                if response.clicked() {
                    *tab = item;
                }
            }
        });
    }
}

pub(super) fn basemaps() -> [BasemapStyle; 13] {
    use BasemapStyle::{HighwaySpine, Obsidian, Nocturne, Copper, Tidal, Frost, Dark, Light,
        EsriImagery, OsmStandard, UsgsTopo, OpenTopoMap};
    // Keep the radar styles together above the fold, with the original maps below.
    [Obsidian, HighwaySpine, Nocturne, Copper, Tidal, Frost, Dark, Light,
        EsriImagery, OsmStandard, UsgsTopo, OpenTopoMap, BasemapStyle::None]
}

pub(super) fn map_name(style: BasemapStyle) -> &'static str {
    match style {
        BasemapStyle::None => "No map",
        BasemapStyle::OpenTopoMap => "Terrain",
        _ => style.short_label(),
    }
}

fn map_hint(style: BasemapStyle) -> &'static str {
    match style {
        BasemapStyle::Obsidian => "Counties, highways and local streets",
        BasemapStyle::Nocturne => "Navy with cool blue roads",
        BasemapStyle::Copper => "Copper with amber roads",
        BasemapStyle::Tidal => "Rivers and lakes",
        BasemapStyle::Frost => "Daylight view",
        _ => "Background map",
    }
}

fn short_name(name: &str) -> &str {
    match name {
        "Colorblind-safe (viridis)" | "Colorblind-safe (blue/orange)" => "Colorblind-safe",
        "High contrast (reflectivity)" | "High contrast (velocity)" => "High contrast",
        _ => name,
    }
}

impl HookEchoApp {
    pub(super) fn map_colors_shortcut(&self, ui: &mut Ui) -> bool {
        let view = &self.views[self.active];
        let moment = if self.lean_national_active() { Moment::Reflectivity } else { view.moment };
        let name = self.color_name(moment);
        let detail = format!("{} · {}", map_name(view.basemap), short_name(name));
        let preview = colormap::palette_names(moment, self.settings.theme)
            .find(|&preset| preset == name)
            .map(|preset| (moment, self.preview_palette(moment, preset)));
        super::controls::destination(ui, ph::PALETTE, glacier::ACCENT, "Map & colors", &detail,
            "Choose map and radar colors", preview)
    }

    fn preview_palette(&self, moment: Moment, name: &'static str) -> &'static str {
        let theme = self.settings.theme;
        if crate::theme::is_high_contrast(theme) && name == colormap::default_name(moment, theme) {
            crate::theme::high_contrast_alt_name(moment).unwrap_or(name)
        } else {
            name
        }
    }

    pub(super) fn color_name(&self, moment: Moment) -> &str {
        let key = moment.short_name();
        if self.views.iter().any(|v| v.appearance.palettes.contains_key(key)) {
            "Scene palette"
        } else {
            self.settings
                .palette_for(moment)
                .map_or(colormap::default_name(moment, self.settings.theme), |v| {
                    v.strip_prefix(BUILTIN_PREFIX).unwrap_or("Custom palette")
                })
        }
    }

    /// Returns true if the user chose to identify features on the map.
    pub(super) fn lean_colors(&mut self, ui: &mut Ui, height: f32, entering: bool) -> bool {
        let top = ui.cursor().top();
        let id = ui.make_persistent_id("color_tab");
        // Use the same source selector when the slider moves into a scroll area.
        let gate_source = ui.make_persistent_id("gate_source");
        let initial = initial_tab(self.lean_national_active(), self.views[self.active].moment);
        let mut tab = if entering { initial } else { ui.data(|d| d.get_temp::<Tab>(id)).unwrap_or(initial) };
        let before = tab;
        if let Some(target) = ui.data_mut(|d| d.remove_temp::<Option<Tab>>(egui::Id::new("tool palette tab")).flatten()) { tab = target; }
        if let Some(moment) = ui.ctx().data_mut(|d| d.remove_temp::<Option<Moment>>(
            egui::Id::new("lightweight_controls_drawer").with("palette"))).flatten() {
            tab = Tab::Palette(moment);
            ui.data_mut(|d| d.insert_temp(gate_source, false));
        }
        ui.spacing_mut().item_spacing.y = glacier::GAP;
        if height < 300. {
            ui.spacing_mut().item_spacing.y = crate::ui::m3::SP_1;
        }
        color_tabs(ui, &mut tab);
        ui.data_mut(|d| d.insert_temp(id, tab));
        let (current, hint) = match tab {
            Tab::Map => {
                let style = self.views[self.active].basemap;
                (map_name(style), map_hint(style))
            },
            Tab::Palette(moment) => {
                let hint = match moment {
                    Moment::Velocity => "Toward radar → Away",
                    Moment::CorrelationCoefficient => "Correlation coefficient",
                    Moment::DifferentialReflectivity => "Differential reflectivity",
                    Moment::Reflectivity => "Light → Heavy rain",
                    Moment::SpectrumWidth => "Spectrum width",
                    Moment::DifferentialPhase => "Differential phase",
                    Moment::SpecificDifferentialPhase => "Specific differential phase",
                };
                (short_name(self.color_name(moment)), hint)
            }
            Tab::Layers => ("WxTools", "Radar layers"),
            Tab::Site => (self.settings.site_marker.label(), "Selected radar site"),
            Tab::Alerts => (alert_description(self.settings.alert_style).0, "Warnings, watches & advisories"),
        };
        ui.spacing_mut().interact_size.y = 28.0;
        if height - (ui.cursor().top() - top) >= 140. {
            ui.horizontal(|ui| {
                ui.label(RichText::new(hint).size(13.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(current).size(13.0).strong().color(glacier::ACCENT)).truncate());
                });
            });
        }
        // Keep sliders with the scrolling choices on short screens so they
        // never push the choices or the toolbar off screen.
        let pin_sliders = height - (ui.cursor().top() - top) >= 265.;
        if tab == Tab::Alerts && pin_sliders {
            self.alert_fill_controls(ui);
        } else if tab == Tab::Palette(Moment::Reflectivity) && pin_sliders {
            self.gate_controls(ui, gate_source);
        }
        let reset = entering || before != tab;
        let search_id = id.with("palette search");
        let mut query = if reset { String::new() } else {
            ui.data(|d| d.get_temp::<String>(search_id)).unwrap_or_default()
        };
        let mut changed = false;
        let remaining = height - (ui.cursor().top() - top);
        if let Tab::Palette(moment) = tab {
            if remaining >= 96. {
                let count = colormap::palette_names(moment, self.settings.theme).count();
                ui.horizontal(|ui| {
                    let search = ui.add_sized([ui.available_width() - 44., 34.],
                        egui::TextEdit::singleline(&mut query).char_limit(80)
                            .hint_text(format!("Search {count} palettes · WxTools + built-ins")))
                        .named("Search radar palettes");
                    changed = search.changed();
                    if ui.add_enabled(!query.is_empty(), egui::Button::new(ph::X).min_size(vec2(34., 34.)))
                        .named("Clear palette search").clicked() {
                        query.clear();
                        search.request_focus();
                        changed = true;
                    }
                });
            } else {
                changed = !query.is_empty();
                query.clear();
            }
        }
        if reset || changed {
            ui.data_mut(|d| d.insert_temp(search_id, query.clone()));
        }
        let space = (height - (ui.cursor().top() - top)).max(52.0);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(tab)
            .auto_shrink([false, false])
            .min_scrolled_height(52.0)
            .max_height(space);
        if !pin_sliders {
            scroll = scroll.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
        }
        if reset || changed {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let mut identify = false;
        scroll.show(ui, |ui| match tab {
            Tab::Map => {
                identify = ui.add_sized([ui.available_width(), glacier::TARGET], egui::Button::new((ph::CROSSHAIR, "Identify roads & landmarks")))
                    .named("Identify roads and landmarks").clicked();
                self.lean_map_choices(ui);
            }
            Tab::Palette(moment) => {
                // On small screens, return matches directly below the search field.
                // Clearing the query restores the full set of filter controls.
                let query = query.trim();
                if !query.is_empty() {
                    self.lean_palette_choices(ui, moment, query);
                    return;
                }
                if moment == Moment::Reflectivity && !pin_sliders {
                    self.gate_controls(ui, gate_source);
                }
                if matches!(moment, Moment::CorrelationCoefficient | Moment::DifferentialReflectivity) {
                    self.dual_pol_controls(ui);
                }
                if moment == Moment::Reflectivity && !self.lean_national_active() {
                    ui.collapsing("Display range", |ui| {
                        let original = self.settings.full_coverage_radar;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().interact_size.y = glacier::TARGET;
                            ui.selectable_value(&mut self.settings.full_coverage_radar,true,"Full available").named("Full available");
                            ui.selectable_value(&mut self.settings.full_coverage_radar,false,"Up to 230 km").named("Up to 230 km");
                        });
                        if original != self.settings.full_coverage_radar { self.request_settings_save(); }
                        let v = &self.views[self.active];
                        if let Some(s) = v.volume.as_ref().and_then(|vol| vol.cached_display_sweep(
                            (moment,v.tilt,false,v.selected_cut_ms(),v.appearance.precision))) {
                            ui.small(format!("Rain sweep ends at {:.0} km",s.first_gate_km + s.gate_count as f32 * s.gate_interval_km));
                        }
                        ui.small("Clips station radar only. Available range varies by product and tilt.");
                    }).header_response.named("Display range");
                }
                self.lean_palette_choices(ui, moment, query);
            }
            Tab::Layers => self.layer_palette_choices(ui),
            Tab::Site => self.lean_site_markers(ui),
            Tab::Alerts => {
                if !pin_sliders { self.alert_fill_controls(ui); }
                self.alert_choices(ui);
            }
        });
        identify
    }

    fn dual_pol_controls(&mut self, ui: &mut Ui) {
        use crate::settings::DualPolMask::*;
        let mut mask = self.settings.dual_pol_mask;
        let min = match mask {
            Minimum(v) => v,
            _ => self.settings.gate_filter(false).unwrap_or(DEFAULT_GATE_DBZ).ceil() as i16,
        };
        ui.strong("Filter by reflectivity · CC & ZDR");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size.y = glacier::TARGET;
            for (mode,label) in [(Off,"Off"),(Valid,"Valid REF"),(MatchRain,"Match Rain"),(Minimum(min),"Custom")] {
                ui.selectable_value(&mut mask, mode, label)
                    .named_toggle(&format!("REF mask {label}"), mask == mode);
            }
        });
        if let Minimum(ref mut v) = mask {
            ui.add(egui::Slider::new(v, -32..=95).suffix(" dBZ").text("Minimum REF"));
        }
        ui.label(RichText::new("Weak signals can look speckled. Filtering both panes can also hide real echoes. Without a matching scan, raw data stays visible.").size(13.).color(MUTED));
        if mask != self.settings.dual_pol_mask {
            self.settings.dual_pol_mask = mask;
            self.request_settings_save();
        }
        ui.separator();
    }

    fn gate_controls(&mut self, ui: &mut Ui, gate_source: egui::Id) {
        let active = &self.views[self.active];
        let mut national = self.lean_national_active() || self.comparing_forecast();
        // With both layers visible, make it explicit which set of echoes will change.
        if !national && active.fields_on.contains(&crate::render::FieldLayer::Mrms) {
            national = ui.data(|d| d.get_temp(gate_source)).unwrap_or(false);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                for (grid, label) in [(false, "Station"), (true, "MRMS")] {
                    if ui.add_sized([width, glacier::TARGET], egui::Button::new(label).selected(national == grid))
                        .named_toggle(&format!("{label} gate filter"), national == grid).clicked()
                    {
                        national = grid;
                        ui.data_mut(|d| d.insert_temp(gate_source, grid));
                    }
                }
            });
        }
        let i = Moment::Reflectivity.index();
        let mut cutoff = if national {
            self.settings.gate_filter(true)
        } else {
            let view = if active.moment == Moment::Reflectivity { active } else {
                self.views.iter().find(|v| v.moment == Moment::Reflectivity).unwrap_or(active)
            };
            view.thresholds[i].filter(|_| view.threshold_enabled[i])
        };
        let previous = cutoff;
        let default = (!national).then_some(DEFAULT_GATE_DBZ);
        let id = ui.make_persistent_id(("last_gate", national));
        if let Some(dbz) = cutoff {
            ui.data_mut(|d| d.insert_temp(id, dbz));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(if ui.available_width() > 365. { "Minimum reflectivity" } else { "Gate filter" }).size(15.).strong().color(INK));
            let reading = cutoff.map_or_else(|| "Off".to_owned(), |v| {
                if v.fract() == 0. { format!("{v:.0} dBZ") } else { format!("{v:.1} dBZ") }
            });
            ui.label(RichText::new(reading).size(15.).strong().color(glacier::ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hint = if national { "Show all MRMS and forecast returns" } else { "Restore 16 dBZ" };
                if ui.add_sized([60., glacier::TARGET], egui::Button::new("Reset")).named_hint("Reset gate filter", hint).clicked() {
                    cutoff = default;
                }
                let on = cutoff.is_some();
                let action = if on { "Turn off gate filter" } else { "Turn on gate filter" };
                if ui.add_sized([46., glacier::TARGET], egui::Button::new(if on { "Off" } else { "On" }))
                    .named(action).clicked()
                {
                    cutoff = (!on).then(|| ui.data(|d| d.get_temp(id)).unwrap_or(DEFAULT_GATE_DBZ));
                }
            });
        });
        let (min, max) = Moment::Reflectivity.value_range();
        let mut dbz = cutoff.unwrap_or(min).clamp(min, max);
        let slider = ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = glacier::TARGET;
            ui.spacing_mut().slider_width = ui.available_width();
            ui.spacing_mut().slider_rail_height = 5.;
            ui.visuals_mut().selection.bg_fill = glacier::ACCENT;
            // Opening a shared scene must not round its existing fractional threshold.
            ui.add(egui::Slider::new(&mut dbz, min..=max).clamping(egui::SliderClamping::Edits)
                .step_by(1.).fixed_decimals(0)
                .smart_aim(false).show_value(false).trailing_fill(true)
                .handle_shape(egui::style::HandleShape::Circle))
        }).inner;
        crate::ui::a11y::record_target(&slider, "Gate filter");
        slider.widget_info(|| egui::WidgetInfo::slider(true, dbz.into(), "Gate filter in dBZ"));
        if slider.changed() { cutoff = Some(dbz); }
        if previous != cutoff {
            if national {
                self.settings.national_gate_dbz = cutoff;
            } else {
                self.set_station_gate(cutoff);
            }
            if !slider.dragged() { self.settings_checked = None; }
        }
        if slider.drag_stopped() { self.settings_checked = None; }
        let hint = if national { "Sets the minimum dBZ for MRMS and forecasts." }
            else { "Lower for faint echoes. Raise to reduce clutter." };
        ui.label(RichText::new(hint).size(13.).color(MUTED));
    }

    // The lightweight viewer restores the workspace and then the session's
    // per-pane state. Keep both consistent when leaving Analysis or Radar.
    pub(in crate::app) fn set_station_gate(&mut self, cutoff: Option<f32>) {
        self.settings.gate_filter_dbz = cutoff;
        let moment = Moment::Reflectivity;
        let i = moment.index();
        for view in &mut self.views {
            view.thresholds[i] = cutoff;
            view.threshold_enabled[i] = cutoff.is_some();
        }
        for session in [&mut self.radar_session, &mut self.analyst_session, &mut self.workspace_return_session]
            .into_iter().flatten()
        {
            for snap in &mut session.workspace.panes {
                snap.thresholds.retain(|(m, _)| *m != moment);
                if let Some(value) = cutoff { snap.thresholds.push((moment, value)); }
            }
            for pane in &mut session.panes {
                pane.thresholds[i] = cutoff;
                pane.threshold_enabled[i] = cutoff.is_some();
            }
        }
    }

    fn alert_fill_controls(&mut self, ui: &mut Ui) {
        let zoom = self.views[self.active].camera.zoom;
        ui.horizontal(|ui| {
            let mut opacity = f64::from(self.settings.alert_opacity_pct.min(100));
            if alert_slider(ui, "Fill opacity", "Alert polygon fill opacity", &mut opacity, 0.0..=100.0, true) {
                self.settings.alert_opacity_pct = opacity as u8;
                self.settings_checked = None;
            }
            if ui.add_sized([64., glacier::TARGET], egui::Button::new("Reset"))
                .named_hint("Reset alert appearance", "Restore Veil, 100% fill and fade-out at zoom 7.35").clicked()
            {
                self.settings.alert_style = AlertStyle::default();
                self.settings.alert_opacity_pct = AlertStyle::DEFAULT_OPACITY_PCT;
                self.settings.alert_fade_zoom = AlertStyle::DEFAULT_FADE_ZOOM;
                self.settings_checked = None;
            }
        });
        ui.horizontal(|ui| {
            let mut end = self.settings.alert_fade_zoom();
            if alert_slider(ui, "Fade-out zoom", "Alert polygon fade-out zoom", &mut end, AlertStyle::FADE_ZOOM_RANGE, false) {
                self.settings.alert_fade_zoom = end;
                self.settings_checked = None;
            }
            let in_range = AlertStyle::FADE_ZOOM_RANGE.contains(&zoom);
            let set = ui.add_enabled(in_range, egui::Button::new(RichText::new("Use map").size(13.)).min_size(vec2(64., glacier::TARGET)))
                .named_hint("Use current map zoom", "Hide fills at the current zoom and closer");
            if set.on_disabled_hover_text("Zoom the map between 4 and 16 first").clicked() {
                // Round down so the fill is already clear at the chosen map scale.
                self.settings.alert_fade_zoom = (zoom * 100.).floor() / 100.;
                self.settings_checked = None;
            }
        });
        let end = self.settings.alert_fade_zoom();
        let hint = if self.settings.alert_opacity_pct == 0 {
            "Fill off. Outlines stay visible.".to_owned()
        } else if matches!(self.settings.alert_style, AlertStyle::Veil | AlertStyle::Keyline
            | AlertStyle::Broadcast | AlertStyle::Index | AlertStyle::Clock)
        {
            if zoom >= end {
                format!("Map {zoom:.2}  ·  Zoom out to see alert fills.")
            } else {
                format!("Map {zoom:.2}  ·  Fill fades from {:.2} to {end:.2}", end - 1.)
            }
        } else {
            alert_description(self.settings.alert_style).1.to_owned()
        };
        ui.label(RichText::new(hint).size(13.).color(MUTED));
    }

    fn alert_choices(&mut self, ui: &mut Ui) {
        let columns = if ui.available_width() >= 336. { 3 } else { 2 };
        let gap = ui.spacing().item_spacing.x;
        let width = (ui.available_width() + gap) / columns as f32 - gap;
        let current = self.settings.alert_style;
        for row in AlertStyle::ALL.chunks(columns) {
            ui.horizontal(|ui| {
                for &style in row {
                    let (name, hint) = alert_description(style);
                    let selected = current == style;
                    let (rect, response) = choice_with_hint(ui, vec2(width, 78.), selected,
                        &format!("Alert style: {name}"), hint);
                    if response.clicked() {
                        self.settings.alert_style = style;
                        self.settings_checked = None;
                    }
                    if ui.is_rect_visible(rect) {
                        let sample = Rect::from_min_max(rect.min + vec2(5., 5.), rect.max - vec2(5., 29.));
                        crate::field_atlas::alert_preview(&ui.painter_at(sample), sample, style);
                        choice_label(ui, rect, rect.bottom() - 15., name, selected);
                    }
                }
            });
        }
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
        let theme = self.settings.colorway;
        ui.horizontal(|ui| {
            ui.label("Theme");
            egui::ComboBox::from_id_salt("workspace theme")
                .selected_text(theme.name()).show_ui(ui, |ui| {
                    for t in crate::workspace_style::Colorway::ALL {
                        if ui.selectable_label(t == theme, t.name()).clicked() {
                            self.set_workspace_theme(t);
                        }
                    }
                });
            if self.views[self.active].basemap != theme.basemap() && ui.button("Match map").clicked() {
                self.set_lean_basemap(theme.basemap());
            }
        });
        let current = self.views[self.active].basemap;
        let mut picked = None;
        let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        let mut choices = basemaps().into_iter();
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

    fn layer_palette_choices(&mut self, ui: &mut Ui) {
        use crate::app::ToastKind;
        use crate::dialog::{save_bytes, Saved};
        let id = ui.make_persistent_id("layer palette group");
        let mut code = ui.data(|d| d.get_temp::<&'static str>(id)).unwrap_or("MEHS");
        ui.horizontal_wrapped(|ui| {
            for key in colormap::LAYER_CODES {
                ui.selectable_value(&mut code, key, key).named_toggle(key, code == key);
            }
        });
        ui.data_mut(|d| d.insert_temp(id, code));
        let title = match code {
            "MEHS" => "Hail size and swaths",
            "ET" => "Echo tops",
            "VIL" => "Vertically integrated liquid",
            "NROT" => "Normalized rotation",
            _ => "Tornado debris probability",
        };
        ui.strong(title);
        let preview = matches!(code, "NROT" | "PTDS");
        if preview {
            ui.small(format!("Preview only. No {code} grid is available. Choose a palette to download its .pal file."));
        } else {
            ui.small("Applies when the layer is on.");
            if ui.selectable_label(colormap::layer_selection(&self.settings, code).is_none(), "Default colors")
                .named("Default layer colors").clicked() {
                self.settings.palettes.remove(code);
                self.request_settings_save();
            }
        }
        for p in colormap::layer_palettes(code) {
            let selected = colormap::layer_selection(&self.settings, code) == Some(p.name);
            let (rect, response) = choice(ui, vec2(ui.available_width(), 62.), selected,
                &format!("{code} palette: {}", p.name));
            if response.clicked() {
                if preview {
                    let filename = format!("{code}-{}.pal", p.name);
                    match save_bytes(&filename, "pal", p.source.as_bytes()) {
                        Saved::Where(w) => self.toast(ToastKind::Success, format!("Saved to {w}")),
                        Saved::Failed(e) => self.toast(ToastKind::Error, e),
                        Saved::Cancelled => {}
                    }
                } else {
                    self.settings.palettes.insert(code.into(), format!("{BUILTIN_PREFIX}{}", p.name));
                    self.request_settings_save();
                }
            }
            if ui.is_rect_visible(rect) {
                choice_label(ui, rect, rect.top() + 18., p.name, selected);
                if preview {
                    ui.painter_at(rect).text(pos2(rect.right() - 18., rect.top() + 18.),
                        Align2::CENTER_CENTER, ph::DOWNLOAD_SIMPLE, FontId::proportional(16.), MUTED);
                }
                let bar = Rect::from_min_max(rect.min + vec2(12., 33.), rect.max - vec2(12., 11.));
                preview_strip(ui, bar, code, p.name, || (p.table.clone(), (0., 1.)));
            }
        }
    }

    fn lean_palette_choices(&mut self, ui: &mut Ui, moment: Moment, query: &str) {
        let current = self.color_name(moment);
        let default = colormap::default_name(moment, self.settings.theme);
        let Some(&(_, _, product, label)) = TABS.iter().find(|t| t.0 == Tab::Palette(moment)) else { return };
        let dual_pol = matches!(moment, Moment::CorrelationCoefficient | Moment::DifferentialReflectivity);
        if dual_pol && !self.views.iter().any(|v| v.moment == moment && v.show_radar) {
            let pane = if moment == Moment::CorrelationCoefficient { "Particle similarity" } else { "Drop shape" };
            ui.label(RichText::new(format!("View in Analysis → {pane}.")).color(MUTED));
        } else if self.lean_national_active() && moment == Moment::Velocity {
            ui.label(RichText::new("Velocity colors apply to local radar.").color(MUTED));
        } else if !dual_pol && !self.lean_national_active() && !self.analyst_open && self.views[self.active].moment != moment {
            ui.label(RichText::new(format!("Select {product} on the toolbar to see these colors.")).color(MUTED));
        }
        if current == "Scene palette" || current == "Custom palette" {
            ui.label(RichText::new(format!("{current} in use. Choose a style to replace it.")).color(glacier::ACCENT));
        }
        let mut picked = None;
        let query = query.to_lowercase();
        let mut matched = false;
        for name in colormap::palette_names(moment, self.settings.theme) {
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            matched = true;
            // Keep the full scroll range without creating offscreen widgets or textures.
            let size = vec2(ui.available_width(), 62.);
            if !ui.is_rect_visible(Rect::from_min_size(ui.next_widget_position(), size)) {
                ui.allocate_space(size);
                continue;
            }
            let selected = name == current;
            let (rect, response) =
                choice(ui, size, selected, &format!("{label}: {name}"));
            if response.clicked() {
                picked = Some(name);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            choice_label(ui, rect, rect.top() + 18.0, short_name(name), selected);
            if name == default && name != "Default" {
                ui.painter_at(rect).text(
                    pos2(rect.right() - 36.0, rect.top() + 18.0),
                    Align2::RIGHT_CENTER,
                    "Default",
                    FontId::proportional(12.0),
                    MUTED,
                );
            }
            let bar = Rect::from_min_max(rect.min + vec2(12.0, 33.0), rect.max - vec2(12.0, 11.0));
            color_strip(ui, bar, moment, self.preview_palette(moment, name));
        }
        if !matched {
            ui.label("No matching palettes. Try a shorter name or clear the search.");
        }
        if let Some(name) = picked {
            self.set_lean_palette(moment, (name != default).then(|| format!("{BUILTIN_PREFIX}{name}")));
        }
    }
}

fn alert_slider(
    ui: &mut Ui, caption: &str, name: &str, value: &mut f64,
    range: std::ops::RangeInclusive<f64>, percent: bool,
) -> bool {
    let width = ui.available_width();
    let compact = width < 300.;
    let caption_width = if compact { 68. } else { 100. };
    let caption = if !compact { caption } else if percent { "Fill" } else { "Fade zoom" };
    ui.spacing_mut().item_spacing.x = 4.;
    ui.spacing_mut().button_padding.x = 3.;
    ui.spacing_mut().interact_size.y = 34.;
    // Caption, rail, value and action button share the same columns in both rows.
    ui.spacing_mut().slider_width = (width - caption_width - 40. - 64. - 3. * ui.spacing().item_spacing.x).max(54.);
    ui.spacing_mut().slider_rail_height = 5.;
    ui.visuals_mut().selection.bg_fill = glacier::ACCENT;
    let (label, _) = ui.allocate_exact_size(vec2(caption_width, 34.), egui::Sense::hover());
    ui.painter().text(label.left_center(), Align2::LEFT_CENTER, caption, FontId::proportional(13.), INK);
    let slider = ui.add(egui::Slider::new(value, range)
        .fixed_decimals(if percent { 0 } else { 2 })
        .smart_aim(false).show_value(false).trailing_fill(true)
        .handle_shape(egui::style::HandleShape::Circle));
    crate::ui::a11y::record_target(&slider, name);
    slider.widget_info(|| egui::WidgetInfo::slider(true, *value, name));
    let text = if percent { format!("{value:.0}%") } else { format!("{value:.2}") };
    let (reading, _) = ui.allocate_exact_size(vec2(40., 34.), egui::Sense::hover());
    ui.painter().text(reading.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.), glacier::ACCENT);
    slider.changed()
}

pub(super) fn alert_description(style: AlertStyle) -> (&'static str, &'static str) {
    use AlertStyle::*;
    match style {
        Keyline => ("Keyline", "Dark borders separate alerts from radar."),
        Broadcast => ("Broadcast", "Color labels show local end times when available."),
        Inlay => ("Inlay", "Double borders keep the radar clear inside."),
        Index => ("Index", "Match numbered pins to a compact alert list."),
        Thread => ("Thread", "Patterns distinguish overlapping alerts."),
        Clock => ("Clock", "Countdowns highlight the final 15 minutes."),
        Corners => ("Corners", "Compact icons and bold warning corners."),
        Spotlight => ("Spotlight", "Dim the map outside visible warnings."),
        Chalk => ("Chalk", "White borders with color in the labels."),
        Veil => ("Veil", "Stronger fills show the full area of each alert."),
        Halo => ("Halo", "Glowing edges with no map labels."),
    }
}

pub(in crate::app) fn choice(ui: &mut Ui, size: egui::Vec2, selected: bool, name: &str) -> (Rect, egui::Response) {
    choice_with_hint(ui, size, selected, name, name)
}

pub(super) fn choice_with_hint(ui: &mut Ui, size: egui::Vec2, selected: bool, name: &str, hint: &str) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.named_toggle_hint(name, selected, hint).on_hover_cursor(egui::CursorIcon::PointingHand);
    let (fill, edge) = if selected {
        (glacier::SELECTED, glacier::ACCENT)
    } else if response.hovered() {
        (Color32::from_rgb(42, 57, 72), Color32::from_rgb(129, 165, 187))
    } else {
        (Color32::BLACK, Color32::from_rgb(56, 73, 89))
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
    let ink = if selected { glacier::ACCENT } else { INK };
    let room = rect.width() - 11. - if selected { 32. } else { 11. };
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(1.));
    let label = painter.layout_job(job);
    painter.galley(pos2(rect.left() + 11., y - label.size().y / 2.), label, ink);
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
pub(super) fn color_strip(ui: &Ui, rect: Rect, moment: Moment, name: &'static str) {
    preview_strip(ui, rect, moment.short_name(), name, || {
        let table = colormap::builtin_alt(moment, name).unwrap_or_else(|| colormap::default_table(moment).clone());
        (table, moment.value_range())
    });
}

fn preview_strip(
    ui: &Ui, rect: Rect, code: &str, name: &str,
    load: impl FnOnce() -> (colormap::ColorTable, (f32, f32)),
) {
    let key = egui::Id::new(("lean_color_preview", code, name));
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
        let (table, range) = load();
        let (lo, hi) = match (table.stops.first(), table.stops.last()) {
            (Some(a), Some(b)) if b.value > a.value => (a.value, b.value),
            _ => range,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_open_on_the_active_analysis_product() {
        for moment in Moment::ALL {
            assert_eq!(TABS.iter().filter(|t| t.0 == Tab::Palette(moment)).count(), 1);
            assert_eq!(initial_tab(false, moment), Tab::Palette(moment));
            assert_eq!(initial_tab(true, moment), Tab::Map);
        }
    }

    #[test]
    fn palette_tabs_wrap_on_narrow_phones() {
        assert_eq!(tab_columns(260.0), 6);
        assert_eq!(tab_columns(523.0), 6);
        assert_eq!(tab_columns(524.0), TABS.len());
    }
}
