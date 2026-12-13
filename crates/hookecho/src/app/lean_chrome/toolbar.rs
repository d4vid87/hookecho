//! The bottom toolbar uses the same labeled targets for mouse, touch and keyboard.
use super::{lean_surface, ControlsPage, HookEchoApp, Moment, PaletteAction};
use crate::app::lean_modes::elevation_volume;
use crate::theme::glacier;
use crate::ui::a11y::Named as _;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use wxdata::sites::Network;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Controls,
    Detail,
    Previous,
    Play,
    Next,
    Rain,
    Velocity,
    Mrms,
    Spc,
    Day,
    Live,
    Places,
    Colors,
}

impl Key {
    // Minimum and preferred widths. The feed needs room for "Level III" even before it loads.
    fn widths(self) -> (f32, f32) {
        match self {
            Self::Controls => (54., 80.),
            Self::Detail => (94., 136.),
            Self::Play => (44., 62.),
            Self::Live => (90., 98.),
            Self::Colors => (61., 106.),
            Self::Day => (44., 64.),
            _ => (44., 76.),
        }
    }
}

const RULE: Color32 = Color32::from_rgb(63, 79, 98);
const LABEL: Color32 = Color32::from_rgb(227, 234, 244);
const SYMBOL: Color32 = Color32::from_rgb(184, 201, 221);
const BUTTON_HEIGHT: f32 = 44.;
const SINGLE_ROW_HEIGHT: f32 = 53.;

/// Reserve a whole row before painting it, so adding Go live or an SPC day can
/// never push just the last button past the edge. Positions are relative to the bar.
fn row_widths(keys: &[Key]) -> (f32, f32) {
    keys.iter()
        .map(|key| key.widths())
        .fold((0., 0.), |(min, ideal), (a, b)| (min + a, ideal + b))
}

fn layout(
    width: f32,
    national: bool,
    analysis: bool,
    day: bool,
    live: bool,
) -> (egui::Vec2, Vec<(Key, Rect)>) {
    use Key::*;
    let mut keys = Vec::with_capacity(11);
    keys.push(Controls);
    if !national {
        keys.push(Detail);
    }
    let start = keys.len();
    if analysis {
        keys.extend([Previous, Play, Next]);
    } else {
        if !national {
            keys.extend([Play, Rain, Velocity, Mrms]);
        }
        keys.push(Spc);
        if day {
            keys.push(Day);
        }
    }
    if live {
        keys.push(Live);
    }
    let end = keys.len();
    keys.extend([Places, Colors]);

    let (minimum, preferred) = row_widths(&keys);
    let stacked = width < (minimum + 64.).max(if national { 0. } else { 675. });
    let margin = if stacked { 6. } else { 10. };
    let available = (width - 8. - margin * 2.).max(1.);
    let mut buttons = Vec::with_capacity(keys.len());
    let mut add_row = |keys: &[Key], x: f32, y: f32, space: f32| {
        let (min, ideal) = row_widths(keys);
        let fraction = ((space - min) / (ideal - min)).clamp(0., 1.);
        let extra = (space - ideal).max(0.) / keys.len() as f32;
        let mut left = x;
        for key in keys {
            let (a, b) = key.widths();
            let right = left + (a + fraction * (b - a) + extra) * (space / min).min(1.);
            buttons.push((
                *key,
                Rect::from_min_max(pos2(left.round(), y), pos2(right.round(), y + BUTTON_HEIGHT)),
            ));
            left = right;
        }
    };
    let (inner, height) = if stacked {
        // Put Places and Map & colors beside setup. Keep the products together below.
        keys[start..].rotate_right(2);
        let (tools, products) = keys.split_at(start + 2);
        let space = available.min(516.);
        // Keep full-height touch targets with a single rule between groups.
        add_row(tools, margin, 0., space);
        let y = BUTTON_HEIGHT + 1.;
        if row_widths(products).0 > space && products.len() > 3 {
            // A small phone showing both an archived scan and an active outlook.
            let (scans, overlays) = products.split_at(3);
            add_row(scans, margin, y, space);
            add_row(overlays, margin, y + BUTTON_HEIGHT, space);
            (space, y + 2. * BUTTON_HEIGHT)
        } else {
            add_row(products, margin, y, space);
            (space, y + BUTTON_HEIGHT)
        }
    } else {
        let space = (available - 24.).min(preferred);
        add_row(&keys, margin, (SINGLE_ROW_HEIGHT - BUTTON_HEIGHT) / 2., space);
        for (i, (_, rect)) in buttons.iter_mut().enumerate() {
            let gap = if i >= end {
                24.
            } else if i >= start {
                8.
            } else {
                0.
            };
            *rect = rect.translate(vec2(gap, 0.));
        }
        (space + 24., SINGLE_ROW_HEIGHT)
    };
    (vec2(inner + 2. * margin, height), buttons)
}

fn surface(ui: &Ui, bar: Rect) {
    let radius = 15;
    let painter = ui.painter();
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    painter.add(shadow.as_shape(bar, radius));
    let id = ui.id().with("toolbar_gradient");
    let texture = ui
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = egui::ColorImage::new(
                [1, 2],
                vec![Color32::from_rgb(32, 46, 64), Color32::from_rgb(19, 30, 44)],
            );
            let texture = ui
                .ctx()
                .load_texture("Radar toolbar", image, egui::TextureOptions::LINEAR);
            ui.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let uv = Rect::from_min_max(pos2(0., 0.25), pos2(1., 0.75));
    painter.add(egui::epaint::RectShape::filled(bar, radius, Color32::WHITE).with_texture(texture.id(), uv));
    painter.rect_stroke(
        bar,
        radius,
        Stroke::new(1., Color32::from_rgb(67, 82, 101)),
        StrokeKind::Inside,
    );
}

// Each control has one stable keyboard and pointer target, including both readout columns.
fn button(ui: &Ui, key: Key, rect: Rect, selected: bool) -> Response {
    let response = ui
        .interact(rect, ui.id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = response.hovered() || response.is_pointer_button_down_on();
    let (fill, border) = if key == Key::Live {
        (
            if hot {
                Color32::from_rgb(199, 224, 255)
            } else {
                glacier::ACCENT
            },
            Stroke::NONE,
        )
    } else if selected {
        (
            glacier::SELECTED,
            Stroke::new(1., Color32::from_rgb(104, 149, 207)),
        )
    } else if hot {
        (Color32::from_rgb(48, 66, 89), Stroke::NONE)
    } else if key == Key::Detail {
        (Color32::from_rgb(16, 25, 36), Stroke::NONE)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE)
    };
    let border = if response.has_focus() {
        Stroke::new(2., Color32::WHITE)
    } else {
        border
    };
    ui.painter()
        .rect(rect.shrink2(vec2(1., 2.)), 10, fill, border, StrokeKind::Inside);
    response
}

fn icon_button(ui: &Ui, key: Key, rect: Rect, icon: &str, label: &str, selected: bool) -> Response {
    let response = button(ui, key, rect, selected);
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let (symbol, ink) = if key == Key::Live {
        (glacier::ON_ACCENT, glacier::ON_ACCENT)
    } else if selected {
        (Color32::from_rgb(190, 223, 255), Color32::WHITE)
    } else if key == Key::Play {
        (glacier::ACCENT, LABEL)
    } else if response.hovered() {
        (Color32::WHITE, Color32::WHITE)
    } else {
        (SYMBOL, LABEL)
    };
    let wrap = key == Key::Colors && rect.width() < 82.;
    let label = if wrap { "Map &\ncolors" } else { label };
    let size = if rect.width() < 57. || wrap { 11. } else { 12.5 };
    let top = center - vec2(0., if wrap { 12. } else { 8. });
    if key == Key::Play {
        if icon == ph::PLAY {
            painter.add(egui::Shape::convex_polygon(
                vec![top + vec2(-4., -7.), top + vec2(7., 0.), top + vec2(-4., 7.)],
                symbol,
                Stroke::NONE,
            ));
        } else {
            for x in [-4., 4.] {
                painter.rect_filled(
                    Rect::from_center_size(top + vec2(x, 0.), vec2(4., 13.)),
                    1,
                    symbol,
                );
            }
        }
    } else {
        let glyph = if wrap { 15. } else { 19. };
        painter.text(
            top,
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(glyph),
            symbol,
        );
    }
    painter.text(
        center + vec2(0., if wrap { 7. } else { 10. }),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        ink,
    );
    response
}

impl HookEchoApp {
    pub(super) fn lean_toolbar(
        &mut self,
        ui: &mut Ui,
        width: f32,
        page: &mut Option<ControlsPage>,
        restore: Option<ControlsPage>,
    ) {
        let national = self.lean_national_active();
        let timeline = &self.views[self.active].timeline;
        let go_live = !national && (!timeline.following || timeline.cut_playback);
        let day = self.filters.outlook_day;
        let (size, keys) = layout(width, national, self.analyst_open, day != 0, go_live);
        let (_, bar) = ui.allocate_space(size);
        surface(ui, bar);
        let ctx = ui.ctx().clone();
        let open = page.is_some();
        let colors = matches!(page, Some(ControlsPage::MapColors { .. }));
        let detail = *page == Some(ControlsPage::RadarDetail);
        for (key, local) in keys {
            let rect = local.translate(bar.min.to_vec2());
            let show = |icon, label, selected| icon_button(ui, key, rect, icon, label, selected);
            match key {
                Key::Controls => {
                    let active = open && !detail && !colors;
                    let handle =
                        show(ph::SLIDERS_HORIZONTAL, "Controls", active).named_toggle("Map controls", active);
                    if !open
                        && restore.is_some_and(|p| {
                            !matches!(p, ControlsPage::RadarDetail | ControlsPage::MapColors { .. })
                        })
                    {
                        handle.request_focus();
                    }
                    if handle.clicked() {
                        *page = (!active).then_some(ControlsPage::Home);
                    }
                }
                Key::Detail => {
                    let handle = self.radar_readout(ui, rect, detail);
                    if !open && restore == Some(ControlsPage::RadarDetail) {
                        handle.request_focus();
                    }
                    if handle.clicked() {
                        *page = (!detail).then_some(ControlsPage::RadarDetail);
                    }
                }
                Key::Places => {
                    if bar.height() <= SINGLE_ROW_HEIGHT {
                        ui.painter().vline(
                            rect.left() - 8.,
                            (bar.top() + 10.)..=(bar.bottom() - 10.),
                            Stroke::new(1., RULE),
                        );
                    } else {
                        ui.painter().hline(
                            (bar.left() + 10.)..=(bar.right() - 10.),
                            rect.bottom() + 0.5,
                            Stroke::new(1., RULE),
                        );
                    }
                    if show(ph::MAP_PIN, "Places", false)
                        .named("Places")
                        .on_hover_text("Search locations and manage saved places")
                        .clicked()
                    {
                        *page = None;
                        self.open_lean_location(None);
                    }
                }
                Key::Colors => {
                    let handle =
                        show(ph::PALETTE, "Map & colors", colors).named_toggle("Map & colors", colors);
                    if !open && matches!(restore, Some(ControlsPage::MapColors { .. })) {
                        handle.request_focus();
                    }
                    if handle.clicked() {
                        *page = (!colors).then_some(ControlsPage::MapColors { from_display: false });
                    }
                }
                Key::Play => {
                    let timeline = &mut self.views[self.active].timeline;
                    let (icon, label, name) = if timeline.playing {
                        (ph::PAUSE, "Pause", "Pause radar loop")
                    } else {
                        (ph::PLAY, "Play", "Play radar loop")
                    };
                    if show(icon, label, false).named(name).clicked() {
                        self.autoplay_pending = false;
                        timeline.toggle_play();
                    }
                }
                Key::Previous | Key::Next => {
                    let (icon, label, name, step) = if key == Key::Previous {
                        (ph::SKIP_BACK, "Previous", "Previous scan in linked panes", -1)
                    } else {
                        (ph::SKIP_FORWARD, "Next", "Next scan in linked panes", 1)
                    };
                    let timeline = &mut self.views[self.active].timeline;
                    let mut scan = ui.new_child(egui::UiBuilder::new().id_salt(key).max_rect(rect));
                    if timeline.frames.len() <= 1 {
                        scan.disable();
                    }
                    if icon_button(&scan, key, rect, icon, label, false)
                        .named(name)
                        .clicked()
                    {
                        timeline.step(step);
                    }
                }
                Key::Rain | Key::Velocity => {
                    let (icon, label, name, moment) = if key == Key::Rain {
                        (
                            ph::CLOUD_RAIN,
                            "Rain",
                            "Show rain intensity",
                            Moment::Reflectivity,
                        )
                    } else {
                        (ph::WIND, "Velocity", "Show velocity", Moment::Velocity)
                    };
                    let selected = self.views[self.active].moment == moment;
                    if show(icon, label, selected).named_toggle(name, selected).clicked() && !selected {
                        self.apply_palette(PaletteAction::SetMoment(moment, false), &ctx);
                    }
                }
                Key::Mrms => {
                    let layer = crate::render::FieldLayer::Mrms;
                    let mrms = self.views[self.active].fields_on.contains(&layer);
                    if show(ph::STACK, "MRMS", mrms)
                        .named_toggle("MRMS mosaic", mrms)
                        .on_hover_text("Show or hide national composite reflectivity on this map")
                        .clicked()
                    {
                        self.apply_palette(PaletteAction::ToggleField(layer), &ctx);
                    }
                }
                Key::Spc => {
                    let on = day != 0;
                    if show(ph::WARNING, "SPC", on)
                        .named_toggle("SPC Outlook", on)
                        .on_hover_text("Show or hide the SPC convective outlook")
                        .clicked()
                    {
                        let last_day = egui::Id::new("lightweight_last_spc_day");
                        let day = if on {
                            ctx.data_mut(|data| data.insert_temp(last_day, day.clamp(1, 3)));
                            0
                        } else {
                            ctx.data(|data| data.get_temp::<u8>(last_day).unwrap_or(1))
                        };
                        self.apply_palette(PaletteAction::SetOutlookDay(day), &ctx);
                    }
                }
                Key::Day => {
                    let picker = show(ph::CALENDAR, &format!("Day {day}"), false)
                        .named("SPC outlook day")
                        .on_hover_text("Choose the SPC outlook day");
                    if self.spc_day_menu(&ctx, picker, day, bar.top()) {
                        *page = None;
                    }
                }
                Key::Live => {
                    if show(ph::BROADCAST, "Go live", false).named("Go live").clicked() {
                        self.apply_palette(PaletteAction::GoLive, &ctx);
                    }
                }
            }
        }
    }

    fn radar_readout(&self, ui: &Ui, rect: Rect, open: bool) -> Response {
        let view = &self.views[self.active];
        let source = match view.site.as_deref().map(wxdata::sites::network) {
            Some(Network::Nexrad) if self.analyst_open || !view.timeline.following => "Level II",
            Some(Network::Nexrad) => self.settings.radar_data_level.label(),
            Some(Network::Opera) => "OPERA",
            Some(Network::Dwd) => "DWD",
            Some(Network::Tdwr) => "TDWR",
            None => "—",
        };
        let angle = elevation_volume(view)
            .filter(|v| v.moments[view.moment.index()])
            .and_then(|v| v.elevations.get(view.tilt))
            .map_or_else(|| "—".to_owned(), |angle| format!("{angle:.1}°"));

        let response = button(ui, Key::Detail, rect, open).named_toggle("Radar detail", open);
        let painter = ui.painter_at(rect);
        let caret = rect.width() >= 120.;
        let compact = rect.width() < 114.;
        let width = rect.width() - if caret { 14. } else { 0. };
        for (position, title, value) in [(0.29, "Source", source), (0.79, "Tilt", angle.as_str())] {
            let x = rect.left() + width * position;
            painter.text(
                pos2(x, rect.center().y - 8.),
                Align2::CENTER_CENTER,
                value,
                FontId::proportional(if compact { 12. } else { 15. }),
                if open { Color32::WHITE } else { glacier::ACCENT },
            );
            painter.text(
                pos2(x, rect.center().y + 10.),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(if compact { 11. } else { 12.5 }),
                Color32::from_rgb(210, 223, 241),
            );
        }
        if caret {
            painter.text(
                rect.right_center() - vec2(12., 0.),
                Align2::CENTER_CENTER,
                if open { ph::CARET_DOWN } else { ph::CARET_UP },
                FontId::proportional(14.),
                SYMBOL,
            );
        }
        response
    }

    fn spc_day_menu(&mut self, ctx: &egui::Context, picker: Response, current: u8, bar_top: f32) -> bool {
        let opened = picker.clicked();
        // A wrapped toolbar can have controls directly above the day button.
        let mut anchor = picker.rect;
        anchor.min.y = bar_top;
        let width = (ctx.content_rect().width() - 16.0).clamp(104.0, 184.0);
        let popup = egui::Popup::menu(&picker)
            .anchor(anchor)
            .align(egui::RectAlign::TOP_END)
            .gap(8.0)
            .width(width)
            .frame(lean_surface().inner_margin(egui::Margin::same(10)));
        if let Some(menu) = popup.show(|ui| {
            glacier::apply(ui);
            let row_width = width - 20.0;
            ui.set_width(row_width);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.strong("SPC outlook");
            ui.add_space(3.0);
            for day in 1..=3 {
                let selected = day == current;
                let check = if selected {
                    egui_phosphor::regular::CHECK
                } else {
                    ""
                };
                let row = glacier::tab(selected, format!("Day {day}"))
                    .right_text(check)
                    .corner_radius(6)
                    .min_size(egui::vec2(row_width, 44.0));
                if ui
                    .add(row)
                    .named_toggle(&format!("SPC outlook Day {day}"), selected)
                    .clicked()
                {
                    self.apply_palette(PaletteAction::SetOutlookDay(day), ctx);
                    ui.close();
                }
            }
        }) {
            self.mobile_occlusion.push(menu.response.rect);
        }
        opened
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_toolbar_heights() {
        assert_eq!(layout(1392., false, false, false, false).0.y, 53.);
        assert_eq!(layout(393., false, false, false, false).0.y, 89.);
        assert_eq!(layout(320., false, false, true, true).0.y, 133.);
    }

    #[test]
    fn toolbar_targets_fit_without_overlap() {
        for width in [280., 320., 360., 393., 520., 674., 675., 720., 820., 1024., 1392.] {
            for (national, analysis) in [(false, false), (true, false), (false, true)] {
                for (day, live) in [(false, false), (true, false), (false, true), (true, true)] {
                    let (size, buttons) = layout(width, national, analysis, day, live);
                    let bounds = Rect::from_min_size(egui::Pos2::ZERO, size);
                    assert!(size.x <= width);
                    for (i, (key, rect)) in buttons.iter().enumerate() {
                        assert!(bounds.contains_rect(*rect), "{key:?} outside toolbar at {width}");
                        assert!(
                            rect.width() >= 44. && rect.height() >= 44.,
                            "{key:?} too small at {width}"
                        );
                        for (other, prev) in &buttons[..i] {
                            assert_ne!(key, other);
                            assert!(
                                !rect.intersect(*prev).is_positive(),
                                "{key:?} overlaps {other:?} at {width}"
                            );
                        }
                    }
                }
            }
        }
    }
}
