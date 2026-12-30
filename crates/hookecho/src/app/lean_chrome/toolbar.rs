//! Shared commands for Studio and the compact embedded viewer.
use super::{lean_surface, ControlsPage, HookEchoApp, Moment, PaletteAction};
use crate::app::lean_modes::elevation_volume;
use crate::settings::ToolbarKey as Key;
use crate::theme::glacier;
use crate::workspace_style::active as paint;
use crate::ui::a11y::Named as _;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use wxdata::sites::Network;

mod custom;
pub(super) mod editor;

impl Key {
    // Minimum and preferred widths. The feed needs room for "Level III" even before it loads.
    fn widths(self) -> (f32, f32) {
        match self {
            Self::Radar => (44., 56.),
            Self::National => (84., 128.),
            Self::Analysis => (54., 64.),
            Self::Controls => (54., 62.),
            Self::Detail => (94., 126.),
            Self::Previous => (56., 66.),
            Self::Velocity => (50., 70.),
            Self::Play => (44., 58.),
            Self::Live => (52., 98.),
            Self::Forecast => (52., 96.),
            Self::Colors => (56., 88.),
            Self::MapTools | Self::Field => (44., 70.),
            #[cfg(target_arch = "wasm32")]
            Self::Broadcast => (44., 70.),
            Self::Layers => (44., 58.),
            Self::Places => (44., 54.),
            Self::Day | Self::Spc | Self::Next => (44., 56.),
            Self::Rain | Self::Mrms => (44., 66.),
        }
    }
}

const VIEWS: [Key; 3] = [Key::Radar, Key::National, Key::Analysis];
const VIEW_GAP: f32 = 12.;
const PRODUCT_GAP: f32 = 8.;
const LAYER_GAP: f32 = 12.;
const BUTTON_HEIGHT: f32 = 44.;
const MARGIN: f32 = 6.;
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
    player: bool,
) -> (egui::Vec2, Vec<(Key, Rect)>) {
    use Key::*;
    let mut keys = Vec::with_capacity(14);
    keys.push(Controls);
    if !national {
        keys.push(Detail);
    }
    let start = keys.len();
    if analysis {
        keys.extend([Previous, Play, Next]);
    } else {
        if !national {
            if !player { keys.extend([Play, Rain, Velocity]); }
            keys.push(Mrms);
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
    keys.extend([Layers, Forecast, Places, Colors]);

    let (minimum, _) = row_widths(&keys);
    let stacked = width < (minimum + 64.).max(if national || player { 0. } else { 675. });
    let available = (width - 8. - MARGIN * 2.).max(1.);
    // Map tools always ends the bottom row. Reserve its slot alongside the
    // views when the product controls need a separate row.
    let (view_min, view_ideal) = row_widths(&VIEWS);
    let gaps = PRODUCT_GAP + LAYER_GAP;
    let view_width = view_ideal.min(available - VIEW_GAP - minimum - gaps - MapTools.widths().0);
    let inline = (player || width >= 976.) && view_width >= view_min;
    let mut buttons = Vec::with_capacity(keys.len() + VIEWS.len() + 1);
    let mut add_row = |keys: &[Key], x: f32, y: f32, space: f32, grouped: bool| {
        let (min, ideal) = row_widths(keys);
        // Prioritize the live shortcut whenever the whole row fits.
        let live_extra = if keys.contains(&Live) { (space - min).clamp(0., 38.) } else { 0. };
        let fraction = ((space - min - live_extra) / (ideal - min - live_extra)).clamp(0., 1.);
        let extra = (space - ideal).max(0.) / keys.len() as f32;
        let mut left = x;
        for (i, key) in keys.iter().enumerate() {
            if grouped {
                if i == start {
                    left += PRODUCT_GAP;
                } else if i == end {
                    left += LAYER_GAP;
                }
            }
            let (a, b) = key.widths();
            let a = if *key == Live { a + live_extra } else { a };
            let right = left + (a + fraction * (b - a) + extra) * (space / min).min(1.);
            buttons.push((
                *key,
                Rect::from_min_max(pos2(left.round(), y), pos2(right.round(), y + BUTTON_HEIGHT)),
            ));
            left = right;
        }
    };
    // The floating player already contains product and playback controls.
    // On a phone, let the remaining overlays share the navigation row when
    // both rows can accommodate full tap targets.
    let overlay_width = row_widths(&keys[start..end]).0 + MapTools.widths().0;
    if stacked && player && minimum - row_widths(&keys[start..end]).0 <= available
        && view_min + overlay_width + VIEW_GAP <= available
    {
        let n = keys.len() - end;
        keys[start..].rotate_right(n);
        keys.push(MapTools);
        add_row(&keys[..start+n], MARGIN, 0., available, false);
        let width = view_ideal.min(available - VIEW_GAP - overlay_width);
        let y = BUTTON_HEIGHT + 1.;
        add_row(&VIEWS, MARGIN, y, width, false);
        let offset = width + VIEW_GAP;
        add_row(&keys[start+n..], MARGIN + offset, y, available - offset, false);
        return (vec2(available + 2. * MARGIN, y + BUTTON_HEIGHT + 2.), buttons);
    }
    let (inner, mut height) = if stacked {
        let space = available.min(516.);
        // Keep Forecast beside Places. On very small phones let Layers and
        // Map & colors follow the radar products rather than shrinking targets.
        let room = space - row_widths(&keys[..start]).0;
        let setup = if row_widths(&keys[end..]).0 <= room {
            end..keys.len()
        } else if row_widths(&keys[end..end+3]).0 <= room {
            end..end+3
        } else {
            end+1..end+3
        };
        keys[start..setup.end].rotate_right(setup.len());
        let (tools, products) = keys.split_at(start + setup.len());
        // Keep full-height touch targets with a single rule between groups.
        add_row(tools, MARGIN, 0., space, false);
        let y = BUTTON_HEIGHT + 1.;
        if row_widths(products).0 > space && products.len() > 3 {
            // A small phone showing both an archived scan and an active outlook.
            let (scans, overlays) = products.split_at(products.len().div_ceil(2));
            add_row(scans, MARGIN, y, space, false);
            add_row(overlays, MARGIN, y + BUTTON_HEIGHT, space, false);
            (space, y + 2. * BUTTON_HEIGHT)
        } else {
            add_row(products, MARGIN, y, space, false);
            (space, y + BUTTON_HEIGHT)
        }
    } else {
        let prefix = if inline { view_width + VIEW_GAP } else { 0. };
        if inline {
            add_row(&VIEWS, MARGIN, 0., view_width, false);
            keys.push(MapTools);
        }
        let space = (available - prefix - gaps).min(row_widths(&keys).1);
        add_row(&keys, MARGIN + prefix, 0., space, true);
        (prefix + space + gaps, BUTTON_HEIGHT)
    };
    if !inline {
        let y = height + 1.;
        let (min, ideal) = MapTools.widths();
        let tools = (inner - view_min - VIEW_GAP).clamp(min, ideal);
        let views = (inner - tools - VIEW_GAP).max(1.);
        add_row(&VIEWS, MARGIN, y, views, false);
        add_row(&[MapTools], MARGIN + inner - tools, y, tools, false);
        height += BUTTON_HEIGHT + 3.;
    }
    (vec2(inner + 2. * MARGIN, height), buttons)
}

fn surface(ui: &Ui, bar: Rect) {
    let radius = 12;
    let painter = ui.painter();
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    painter.add(shadow.as_shape(bar, radius));
    painter.rect_filled(bar, radius, paint().surface);
    painter.rect_stroke(
        bar,
        radius,
        Stroke::new(1., paint().border),
        StrokeKind::Inside,
    );
}

// Each control has one stable keyboard and pointer target, including both readout columns.
fn button(ui: &Ui, key: Key, rect: Rect, selected: bool) -> Response {
    let response = ui
        .interact(rect, ui.id().with(key), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let hot = response.hovered() || response.is_pointer_button_down_on();
    let (fill, border) = if key == Key::Live || (selected && (key == Key::Layers || VIEWS.contains(&key))) {
        (
            if hot {
                paint().accent.lerp_to_gamma(paint().secondary,0.3)
            } else {
                paint().accent
            },
            Stroke::NONE,
        )
    } else if selected {
        (
            paint().selected(),
            Stroke::new(1., paint().accent),
        )
    } else if hot {
        (paint().selected(), Stroke::NONE)
    } else if key == Key::Detail {
        (paint().bg, Stroke::NONE)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE)
    };
    let border = if response.has_focus() {
        Stroke::new(2., paint().accent)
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
    let (symbol, ink) = if key == Key::Live || (selected && (key == Key::Layers || VIEWS.contains(&key))) {
        (paint().bg, paint().bg)
    } else if key == Key::Play {
        (crate::workspace_style::playback_action_color(icon == ph::PAUSE), paint().text)
    } else if selected || response.hovered() {
        (paint().accent, paint().text)
    } else {
        (paint().muted(), paint().text)
    };
    let wrap = key == Key::Colors && rect.width() < 82.;
    let label = if wrap { "Map &\ncolors" } else { label };
    let compact = rect.width() < 57. && !matches!(key, Key::Radar | Key::Places | Key::Spc | Key::Next);
    let size = if compact || wrap { 11. } else { 12.5 };
    let top = center - vec2(0., if wrap { 12. } else { 8. });
    if key == Key::Radar {
        let stroke = Stroke::new(1.35, symbol);
        painter.circle_stroke(top, 8., stroke);
        painter.circle_stroke(top, 4.5, stroke);
        painter.circle_filled(top, 1.5, symbol);
        painter.line_segment([top, top + vec2(6., -6.)], stroke);
    } else if key == Key::Play {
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
        if !self.embed {
            self.desktop_playback(ui, width, page);
            return;
        }
        let national = self.lean_national_active() || self.comparing_forecast();
        let timeline = &self.views[self.active].timeline;
        let go_live = !national && (!timeline.following || timeline.cut_playback);
        let day = self.filters.outlook_day;
        let modern = self.settings.layout.experience() && !self.embed;
        let player = self.floating_legend();
        let analysis = self.analyst_open && !national;
        // Embeds don't have the top interface picker to restore hidden buttons.
        let prefs = &self.settings.toolbar;
        let standard = self.embed || (!prefs.hidden && prefs.is_standard());
        let (size, keys) = if standard {
            layout(width, national, analysis, day != 0, go_live, player)
        } else {
            custom::layout(width, national, analysis, day != 0, go_live, player, prefs)
        };
        // Keep the dock anchored. Give the phone's drawing canvas and forecast
        // sheet back the shortcut row while those tools own the map.
        let tight = width < 600. || ui.ctx().content_rect().height() < 520.;
        let using_tools = self.map_tools_active() || self.forecast_tools.open;
        // A short or hidden shortcut row must never squeeze the separate player.
        let mut span = size.x;
        let picker = matches!(page, Some(ControlsPage::MapColors { .. }));
        let clearance = self.chrome_rect.height() - size.y;
        // On a landscape phone even the slider can fall behind the bar.
        // Give the picker the map until Done or Back restores the shortcuts.
        if picker && clearance < 250. {
            ui.allocate_space(vec2(span, 0.));
            return;
        }
        let short_picker = picker && clearance < 360.;
        if !(short_picker || (tight && using_tools)) && (player || (!national && !modern)) {
            if !standard {
                span = span.max((width - 8.).clamp(1., if player { 788. } else { 980. }));
            }
            if player {
                self.interface_player(ui, span, page);
            } else {
                self.transport(ui, span, page);
            }
        }
        if keys.is_empty() { return; }
        let (_, bounds) = ui.allocate_space(vec2(span, size.y));
        let bar = Rect::from_center_size(bounds.center(), size);
        surface(ui, bar);
        let inline = standard && size.y == BUTTON_HEIGHT;
        let stacked = standard && size.y > 2. * BUTTON_HEIGHT + 3.;
        if standard && !inline {
            let views = keys.iter().filter(|(key, _)| VIEWS.contains(key))
                .fold(Rect::NOTHING, |bounds, (_, rect)| bounds.union(*rect))
                .translate(bar.min.to_vec2());
            ui.painter().rect_filled(views, 10, paint().bg);
            ui.painter().vline(views.right() + VIEW_GAP / 2., views.y_range().shrink(5.), Stroke::new(1., paint().border));
        }
        let ctx = ui.ctx().clone();
        let open = page.is_some();
        let colors = matches!(page, Some(ControlsPage::MapColors { .. }));
        let detail = *page == Some(ControlsPage::RadarDetail);
        let active_view = if national {
            Key::National
        } else if self.analyst_open {
            Key::Analysis
        } else {
            Key::Radar
        };
        let compact_player = player && !inline && keys.iter()
            .any(|(key, rect)| *key == Key::Mrms && rect.top() > 0.);
        let mut switch = None;
        for (key, local) in keys {
            let rect = local.translate(bar.min.to_vec2());
            if self.tour.open {
                let a = &mut self.tour_anchors;
                match key {
                    Key::Radar | Key::National | Key::Analysis => {
                        if key == Key::Radar { a.radar = Some(rect); }
                        a.views = Some(a.views.map_or(rect, |r| r.union(rect)));
                    }
                    Key::Rain | Key::Velocity | Key::Mrms => {
                        a.product = Some(a.product.map_or(rect, |r| r.union(rect)));
                    }
                    Key::Play => a.timeline = Some(rect),
                    Key::Places => a.places = Some(rect),
                    Key::Layers => a.layers = Some(rect),
                    Key::Forecast => a.forecast = Some(rect),
                    Key::Colors => a.colors = Some(rect),
                    _ => {}
                }
            }
            let show = |icon, label, selected| icon_button(ui, key, rect, icon, label, selected);
            match key {
                Key::Radar | Key::National | Key::Analysis => {
                    let (icon, label, name) = match key {
                        Key::Radar => ("", "Radar", "Local radar"),
                        Key::National if rect.width() < 116. => (ph::GLOBE, "National", "National Overview"),
                        Key::National => (ph::GLOBE, "National Overview", "National Overview"),
                        _ => (ph::SQUARES_FOUR, "Analysis", "Analysis mode"),
                    };
                    let selected = key == active_view;
                    if show(icon, label, selected).named_toggle(name, selected).clicked() {
                        switch = Some(key);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                Key::Broadcast => unreachable!("Broadcast is only available on the Studio bar"),
                Key::Field => unreachable!("Field mode is only available on the Studio bar"),
                Key::Controls => {
                    if inline {
                        ui.painter().vline(
                            rect.left() - VIEW_GAP / 2.,
                            rect.y_range().shrink(5.),
                            Stroke::new(1., paint().border),
                        );
                    }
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
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Detail => {
                    let handle = self.radar_readout(ui, rect, detail);
                    if !open && restore == Some(ControlsPage::RadarDetail) {
                        handle.request_focus();
                    }
                    if handle.clicked() {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Layers => {
                    if standard && !stacked && !compact_player {
                        ui.painter().vline(
                            rect.left() - LAYER_GAP / 2.,
                            rect.y_range().shrink(5.),
                            Stroke::new(1., paint().border),
                        );
                    }
                    let active = self.weather_layers.open;
                    let handle = show(ph::STACK, "Layers", active)
                        .named_toggle_hint("Layers", active,
                            "Tracks, rotation, surface observations, satellite, tropical cyclones and cameras");
                    if std::mem::take(&mut self.weather_layers.restore_focus) {
                        handle.request_focus();
                    }
                    let count = self.weather_layer_count();
                    if count > 0 {
                        let pos = pos2(rect.center().x + (rect.width()/2. - 8.).min(19.), rect.top() + 10.);
                        let (bg, fg) = if active { (paint().selected(), paint().text) }
                            else { (paint().accent, paint().bg) };
                        ui.painter().circle_filled(pos, 7., bg);
                        ui.painter().text(pos, Align2::CENTER_CENTER, count.to_string(), FontId::proportional(11.), fg);
                    }
                    if handle.clicked() {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Forecast => {
                    if stacked {
                        ui.painter().hline(
                            (bar.left() + 10.)..=(bar.right() - 10.),
                            rect.bottom() + 0.5,
                            Stroke::new(1., paint().border),
                        );
                    }
                    let active = self.forecast_tools.open;
                    let label = if rect.width() >= 94. { "Forecast tools" } else { "Forecast" };
                    if show(ph::CLOUD_SUN, label, active)
                        .named_toggle("Forecast tools", active)
                        .clicked()
                    {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Places => {
                    if show(ph::MAP_PIN, "Places", false)
                        .named_hint("Places",
                            "Search locations and manage saved places")
                        .clicked()
                    {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Colors => {
                    let handle =
                        show(ph::PALETTE, "Map & colors", colors).named_toggle("Map & colors", colors);
                    if !open && matches!(restore, Some(ControlsPage::MapColors { .. })) {
                        handle.request_focus();
                    }
                    if handle.clicked() {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::MapTools => {
                    let active = self.map_tools_active() && !open && !self.weather_layers.open
                        && !self.drawer.is_open() && !self.map_margin_open() && !self.comparing_forecast();
                    let label = if rect.width() >= 66. { "Map tools" } else { "Tools" };
                    let mut tools = ui.new_child(egui::UiBuilder::new().id_salt(key).max_rect(rect));
                    if self.comparing_forecast() || (self.drawer.is_open() && !self.forecast_tools.open) {
                        tools.disable();
                    }
                    if icon_button(&tools, key, rect, ph::PENCIL_RULER, label, active)
                        .named_toggle_hint("Quick map tools", active,
                            "Draw, measure, project a storm track or identify a location")
                        .clicked()
                    {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Play => {
                    let (icon, label, name) = if self.views[self.active].timeline.playing {
                        (ph::PAUSE, "Pause", "Pause radar loop")
                    } else {
                        (ph::PLAY, "Play", "Play radar loop")
                    };
                    let play = show(icon, label, false).named(name);
                    if let Some((current,total)) = self.loop_progress() {
                        let rect = play.rect.shrink(3.);
                        ui.painter().hline(rect.left()..=rect.left()+rect.width()*current as f32/total as f32,
                            rect.bottom(),egui::Stroke::new(1.5,paint().accent));
                    }
                    if play.clicked() {
                        self.toggle_radar_loop();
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
                    if show(ph::STACK_SIMPLE, "MRMS", mrms)
                        .named_toggle_hint("MRMS mosaic", mrms,
                            "Show or hide national composite reflectivity on this map")
                        .clicked()
                    {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Spc => {
                    let on = day != 0;
                    if show(ph::WARNING, "SPC", on)
                        .named_toggle_hint("SPC Outlook", on,
                            "Show or hide the SPC convective outlook")
                        .clicked()
                    {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
                Key::Day => {
                    let picker = show(ph::CALENDAR, &format!("Day {day}"), false)
                        .named_hint("SPC outlook day",
                            "Choose the SPC outlook day");
                    if self.spc_day_menu(&ctx, picker, day, bar.top()) {
                        *page = None;
                    }
                }
                Key::Live => {
                    if show(ph::BROADCAST, "Go live", false).named("Go live").clicked() {
                        self.run_shortcut(&ctx, key, page);
                    }
                }
            }
        }
        if page.is_some() && !open {
            self.weather_layers.open = false;
        }
        // Finish drawing the current mode before switching its panes and tools.
        if let Some(view) = switch {
            *page = None;
            self.weather_layers.open = false;
            if view != active_view || self.comparing_forecast() {
                self.finish_map_tools();
                match view {
                    Key::Radar if modern && self.analysis_grid() => self.apply_interface(&ctx, crate::workspace_style::Layout::Sweep),
                    Key::Radar => self.open_lean_radar(&ctx),
                    Key::National => self.open_lean_national(&ctx),
                    Key::Analysis if modern => self.prism_count(&ctx, 4, false),
                    Key::Analysis => self.open_lean_analysis(&ctx),
                    _ => unreachable!(),
                }
                // The permalink is captured immediately after this pass. Switch
                // overlays with the view, before a stale scene can be shared.
                self.sync_weather_layers(&ctx);
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn run_shortcut(
        &mut self,
        ctx: &egui::Context,
        key: Key,
        page: &mut Option<ControlsPage>,
    ) {
        let colors = matches!(page, Some(ControlsPage::MapColors { .. }));
        let detail = *page == Some(ControlsPage::RadarDetail);
        let field = *page == Some(ControlsPage::Field);
        let active = page.is_some() && !colors && !detail && !field;
        let mrms_layer = crate::render::FieldLayer::Mrms;
        match key {
            Key::Controls => {
                *page = (!active).then_some(ControlsPage::Home);
            }
            Key::Field => {
                if !field {
                    self.weather_layers.open = false;
                    self.forecast_tools = Default::default();
                    if self.map_tools_active() { self.finish_map_tools(); }
                }
                *page = (!field).then_some(ControlsPage::Field);
            }
            Key::Detail => {
                *page = (!detail).then_some(ControlsPage::RadarDetail);
            }
            Key::Layers => {
                *page = None;
                self.toggle_weather_layers();
                ctx.request_repaint();
            }
            Key::Forecast => {
                *page = None;
                self.toggle_forecast_tools();
            }
            Key::Places => {
                *page = None;
                self.weather_layers.open = false;
                self.open_lean_location(None);
            }
            Key::Colors => {
                *page = (!colors).then_some(ControlsPage::MapColors {
                    from_display: false,
                });
            }
            Key::MapTools => {
                let active = self.map_tools_active()
                    && page.is_none()
                    && !self.weather_layers.open
                    && !self.drawer.is_open()
                    && !self.map_margin_open();
                *page = None;
                self.weather_layers.open = false;
                self.forecast_tools = Default::default();
                if self.map_margin_open() {
                    self.close_map_margin();
                }
                if active {
                    self.finish_map_tools();
                } else if !self.map_tools_active() {
                    self.open_map_tools();
                }
                ctx.request_repaint();
            }
            Key::Mrms => {
                self.apply_palette(PaletteAction::ToggleField(mrms_layer), ctx);
            }
            Key::Spc => {
                let day = self.filters.outlook_day;
                let on = day != 0;
                let last_day = egui::Id::new("lightweight_last_spc_day");
                let day = if on {
                    ctx.data_mut(|data| data.insert_temp(last_day, day.clamp(1, 3)));
                    0
                } else {
                    ctx.data(|data| data.get_temp::<u8>(last_day).unwrap_or(1))
                };
                self.apply_palette(PaletteAction::SetOutlookDay(day), ctx);
            }
            Key::Live => {
                self.apply_palette(PaletteAction::GoLive, ctx);
            }
            _ => unreachable!("not a tool shortcut"),
        }
        if page.is_some() {
            self.weather_layers.open = false;
        }
        ctx.request_repaint();
    }

    pub(super) fn radar_values(&self) -> (&'static str, String) {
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

        (source, angle)
    }

    pub(super) fn station_detail(&self, ui: &mut Ui) {
        let (source, angle) = self.radar_values();
        let (_, r) = ui.allocate_space(vec2(ui.available_width(), 33.));
        let response = ui
            .interact(r, ui.id().with("station detail"), Sense::click())
            .named("Radar detail")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter_at(r);
        let edge = Color32::from_rgb(40, 69, 90);
        p.hline(r.x_range(), r.top(), Stroke::new(1., edge));
        if response.hovered() || response.has_focus() {
            p.rect_filled(r.shrink(1.), 7, Color32::from_rgb(23, 50, 71));
        }
        p.vline(r.center().x, r.y_range().shrink(6.), Stroke::new(1., edge));
        for (i, (title, value)) in [("Source", source), ("Tilt", angle.as_str())]
            .into_iter()
            .enumerate()
        {
            let cell = super::presets::cells(r, i, 2);
            let title = if r.width() >= 238. {
                format!("{title}  {value}")
            } else {
                value.to_owned()
            };
            p.text(
                cell.center() - vec2(8., 0.),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(13.),
                glacier::ACCENT,
            );
            p.text(
                cell.right_center() - vec2(14., 0.),
                Align2::CENTER_CENTER,
                ph::CARET_DOWN,
                FontId::proportional(13.),
                glacier::ACCENT,
            );
        }
        if response.clicked() {
            super::interfaces::queue_shortcut(ui.ctx(), Key::Detail);
        }
    }

    fn radar_readout(&self, ui: &Ui, rect: Rect, open: bool) -> Response {
        let (source,angle)=self.radar_values();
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
                if open { paint().text } else { paint().accent },
            );
            painter.text(
                pos2(x, rect.center().y + 10.),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(if compact { 11. } else { 12.5 }),
                paint().muted(),
            );
        }
        if caret {
            painter.text(
                rect.right_center() - vec2(12., 0.),
                Align2::CENTER_CENTER,
                if open { ph::CARET_DOWN } else { ph::CARET_UP },
                FontId::proportional(14.),
                paint().muted(),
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
    fn compact_toolbar_footprint() {
        // The original full-width bars were 53 points tall. Keep at least a
        // quarter of that area clear even with the added map tools button.
        for (national, analysis, old_width) in [
            (false, false, 1288.),
            (true, false, 862.),
            (false, true, 1136.),
        ] {
            let (size, _) = layout(1392., national, analysis, false, false, false);
            assert_eq!(size.y, 44.);
            assert!(size.x * size.y <= 0.75 * old_width * 53.);
        }
        assert_eq!(layout(393., false, false, false, false, false).0.y, 136.);
        assert_eq!(layout(320., false, false, true, true, false).0.y, 180.);
    }

    #[test]
    fn sweep_phone_dock_shares_the_second_row() {
        let (size, buttons) = layout(393., false, false, false, false, true);
        assert_eq!(size.y, 2. * BUTTON_HEIGHT + 3.);
        assert_eq!(buttons.last().unwrap().0, Key::MapTools);
        assert_eq!(buttons.len(), 12);
    }

    #[test]
    fn view_switch_is_inline_on_desktop_and_reachable_on_phones() {
        for width in [280., 320., 393., 675., 820., 975., 976., 1024., 1392.] {
            for (national, analysis) in [(false, false), (true, false), (false, true)] {
                for (day, live) in [(false, false), (true, true)] {
                    let (size, keys) = layout(width, national, analysis, day, live, false);
                    let (&(last, map_tools), keys) = keys.split_last().unwrap();
                    assert_eq!(last, Key::MapTools);
                    assert_eq!(map_tools.right(), size.x - MARGIN);
                    let (views, tools) = if width >= 976. {
                        keys.split_at(VIEWS.len())
                    } else {
                        let (tools, views) = keys.split_at(keys.len() - VIEWS.len());
                        (views, tools)
                    };
                    assert_eq!(tools[0].0, Key::Controls);
                    for ((key, rect), expected) in views.iter().zip(VIEWS) {
                        assert_eq!(*key, expected);
                        assert!(rect.width() >= key.widths().0);
                        assert_eq!(rect.top(), views[0].1.top());
                    }
                    if width >= 976. {
                        assert_eq!(tools.last().unwrap().0, Key::Colors);
                        assert_eq!(map_tools.left(), tools.last().unwrap().1.right());
                        assert_eq!(views[2].1.right() + VIEW_GAP, tools[0].1.left());
                        assert_eq!(views[0].1.top(), tools[0].1.top());
                    } else {
                        assert!(tools.iter().all(|(_, r)| r.bottom() < views[0].1.top()));
                        assert_eq!(views[2].1.right() + VIEW_GAP, map_tools.left());
                    }
                    assert_eq!(map_tools.top(), views[0].1.top());
                }
            }
        }
    }

    #[test]
    fn toolbar_targets_fit_without_overlap() {
        for width in (280..=1450).map(|width| width as f32) {
            for (national, analysis) in [(false, false), (true, false), (false, true)] {
                for (day, live) in [(false, false), (true, false), (false, true), (true, true)] {
                    for player in [false, !national && !analysis] {
                        let (size, buttons) = layout(width, national, analysis, day, live, player);
                        let order: Vec<_> = buttons.iter().map(|(key, _)| *key).collect();
                        assert!(order.contains(&Key::Layers));
                        assert!(order.windows(2).any(|w| w == [Key::Forecast, Key::Places]));
                        if width >= 976. {
                            assert!(order.windows(2).any(|w| w == [Key::Layers, Key::Forecast]));
                        }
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
}
