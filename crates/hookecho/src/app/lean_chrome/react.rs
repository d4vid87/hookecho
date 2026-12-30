//! Desktop web controls. The radar owns the geometry, command routing and preferences.
//! The web view is optional, including when loading a cached shell offline.
use crate::settings::{ToolbarKey as Key, ToolbarPrefs};
use egui::{Context, Id, Rect};
use crate::workspace_style::Colorway;
mod national;
use std::cell::OnceCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static CTX: OnceCell<Context> = const { OnceCell::new() };
}

#[wasm_bindgen(inline_js = r#"
let offered = false, arranging = false, result, national;
export function nationalReady() {
    if (!globalThis.__radarUI) globalThis.__loadRadar?.();
    return !!globalThis.__radarUI?.national;
}
export function offerNational(state,x,y,w,h,scale) {
    national = [state,x,y,w,h,scale/devicePixelRatio];
}
export function canBrowseTemplates() { return !!globalThis.__radarUI?.canBrowseTemplates?.(); }
export function browseTemplates() { globalThis.__radarUI?.browseTemplates(); }
export function mapViewport() {
    result = globalThis.__radarUI?.viewport?.();
    return !!result;
}
export function notifyTheme(json) {
    globalThis.__hookechoTheme = JSON.parse(json);
    globalThis.dispatchEvent(new Event('hookecho-theme'));
}
export function wantsScan() { return !!globalThis.__radarUI?.wantsScan(); }
export function dockCatalog(rows) { globalThis.__radarUI?.catalog?.(rows); }
export function updateScan(site,product,time,playing,index,count,info) {
    globalThis.__radarUI?.scan(site,product,time,playing,index,count,info);
}
export function arrangeFrame(profile,width,height,scale) {
    if (!globalThis.__radarUI) globalThis.__loadRadar?.();
    arranging = !!globalThis.__radarUI?.frame(profile,width,height,scale/devicePixelRatio);
}
export function placeControl(name,x,y,w,h) {
    if (!arranging) return 0;
    result = globalThis.__radarUI?.place(name,x,y,w,h);
    return result?.scale ?? 0;
}
export function placedX() { return result.x; }
export function placedY() { return result.y; }
export function placedWidth() { return result.width ?? 0; }
export function placedHeight() { return result.height ?? 0; }
export function placedOpacity() { return result.opacity ?? 1; }
export function offerViews(x,y,w,h,scale,count,current) {
    globalThis.__radarUI?.views(x,y,w,h,scale/devicePixelRatio,count,current);
}
export function offerRibbon(x,y,w,h,edit,width,scale) {
    offered = true;
    if (!globalThis.__radarUI) globalThis.__loadRadar?.();
    else globalThis.__radarUI.begin(x,y,w,h,edit,width,scale/devicePixelRatio);
}
export function offerTool(id,on,enabled,badge) {
    if (offered) globalThis.__radarUI?.tool(id,on,enabled,badge);
}
export function finishRibbon(blocked) {
    globalThis.__radarUI?.finish(offered,blocked);
    globalThis.__radarUI?.national?.(blocked ? undefined : national);
    national = undefined;
    offered = arranging = false;
}
export function openEditor(pins,layout,name,custom) {
    return globalThis.__radarUI?.open(Array.from(pins),layout,name,custom) ?? false;
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = nationalReady)]
    pub(super) fn national_ready() -> bool;
    #[wasm_bindgen(js_name = offerNational)]
    fn offer_national(state: &str, x: f32, y: f32, w: f32, h: f32, scale: f32);
    #[wasm_bindgen(js_name = canBrowseTemplates)]
    pub(super) fn can_browse_templates() -> bool;
    #[wasm_bindgen(js_name = browseTemplates)]
    pub(super) fn browse_templates();
    #[wasm_bindgen(js_name = notifyTheme)]
    fn notify_theme(data: &str);
    #[wasm_bindgen(js_name = wantsScan)]
    pub(in crate::app) fn wants_scan() -> bool;
    #[wasm_bindgen(js_name = mapViewport)]
    fn map_viewport() -> bool;
    #[wasm_bindgen(js_name = dockCatalog)]
    fn dock_catalog(rows: &str);
    #[wasm_bindgen(js_name = updateScan)]
    fn update_scan(
        site: &str,
        product: &str,
        time: &str,
        playing: bool,
        index: usize,
        count: usize,
        info: &str,
    );
    #[wasm_bindgen(js_name = arrangeFrame)]
    pub(super) fn frame(profile: &str, width: f32, height: f32, scale: f32);
    #[wasm_bindgen(js_name = placeControl)]
    pub(super) fn place(name: &str, x: f32, y: f32, w: f32, h: f32) -> f32;
    #[wasm_bindgen(js_name = placedX)]
    pub(super) fn placed_x() -> f32;
    #[wasm_bindgen(js_name = placedY)]
    pub(super) fn placed_y() -> f32;
    #[wasm_bindgen(js_name = placedWidth)]
    pub(super) fn placed_width() -> f32;
    #[wasm_bindgen(js_name = placedHeight)]
    pub(super) fn placed_height() -> f32;
    #[wasm_bindgen(js_name = placedOpacity)]
    pub(super) fn placed_opacity() -> f32;
    #[wasm_bindgen(js_name = offerViews)]
    fn offer_views(x: f32, y: f32, w: f32, h: f32, scale: f32, count: usize, current: i32);
    #[wasm_bindgen(js_name = offerRibbon)]
    fn offer(x: f32, y: f32, w: f32, h: f32, edit: f32, width: f32, scale: f32);
    #[wasm_bindgen(js_name = offerTool)]
    fn button(id: usize, on: bool, enabled: bool, badge: bool);
    #[wasm_bindgen(js_name = finishRibbon)]
    fn finish_ribbon(blocked: bool);
    #[wasm_bindgen(js_name = openEditor)]
    fn open_editor(pins: &[u8], layout: &str, name: &str, custom: bool) -> bool;
}

#[wasm_bindgen]
pub fn radar_repaint() {
    CTX.with(|c| {
        if let Some(ctx) = c.get() {
            ctx.request_repaint();
        }
    });
}

pub(super) fn views(ctx: &Context, r: Rect, count: usize, current: i32) {
    CTX.with(|c| {
        c.get_or_init(|| ctx.clone());
    });
    offer_views(
        r.left(),
        r.top(),
        r.width(),
        r.height(),
        ctx.pixels_per_point(),
        count,
        current,
    );
}

const VIEW: &str = "Radar view choice";
#[wasm_bindgen]
pub fn radar_view(view: usize) {
    CTX.with(|cell| {
        if let Some(ctx) = cell.get() {
            ctx.data_mut(|d| d.insert_temp(Id::new(VIEW), view));
            ctx.request_repaint();
        }
    });
}
pub(super) fn take_view(ctx: &Context) -> Option<usize> {
    ctx.data_mut(|d| d.remove_temp(Id::new(VIEW)))
}

pub(super) fn ribbon(ctx: &Context, r: Rect, edit: Rect) {
    CTX.with(|c| {
        c.get_or_init(|| ctx.clone());
    });
    offer(
        r.left(),
        r.top(),
        r.width(),
        r.height(),
        edit.left(),
        edit.width(),
        ctx.pixels_per_point(),
    );
}

fn index(key: Key) -> usize {
    Key::DEFAULT_PINS
        .iter()
        .position(|&k| k == key)
        .unwrap_or(Key::DEFAULT_PINS.len())
}

pub(super) fn tool(k: Key, on: bool, enabled: bool, badge: bool) {
    button(index(k), on, enabled, badge);
}

pub(in crate::app) fn map_rect(ctx: &Context) -> Option<Rect> {
    if !map_viewport() {
        return None;
    }
    let scale = ctx.pixels_per_point() / ctx.native_pixels_per_point().unwrap_or(1.);
    let rect = Rect::from_min_size(
        egui::pos2(placed_x() / scale, placed_y() / scale),
        egui::vec2(placed_width(), placed_height()) / scale,
    ).intersect(ctx.content_rect());
    rect.is_positive().then_some(rect)
}

pub(in crate::app) fn finish(ctx: &Context) {
    CTX.with(|c| { c.get_or_init(|| ctx.clone()); });
    finish_ribbon(egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some()));
}

pub(super) fn open(prefs: &ToolbarPrefs, layout: &str, name: Option<&str>) -> bool {
    let pins: Vec<_> = prefs.pins.iter().map(|&k| index(k) as u8).collect();
    CTX.with(|c| c.get().is_some())
        && open_editor(
            &pins,
            layout,
            name.unwrap_or("Midnight"),
            prefs.library.current().is_some(),
        )
}

#[wasm_bindgen]
pub fn radar_action(id: usize) {
    CTX.with(|cell| {
        let Some(ctx) = cell.get() else { return };
        match Key::DEFAULT_PINS.get(id) {
            // Broadcast needs a real user-activated link in the browser.
            Some(Key::Broadcast) => (),
            Some(&key) => super::interfaces::queue_shortcut(ctx, key),
            None if id == Key::DEFAULT_PINS.len() => super::toolbar::editor::request(ctx),
            _ => (),
        }
    });
}

const COMMAND: &str = "Radar editor command";

#[wasm_bindgen]
pub fn radar_customize(action: &str, indices: &[u8]) {
    let mut pins = Vec::new();
    for &i in indices {
        let Some(&k) = Key::DEFAULT_PINS.get(i as usize) else {
            return;
        };
        if pins.contains(&k) {
            return;
        }
        pins.push(k);
    }
    CTX.with(|cell| {
        if let Some(ctx) = cell.get() {
            ctx.data_mut(|d| d.insert_temp(Id::new(COMMAND), (action.to_owned(), pins)));
            ctx.request_repaint();
        }
    });
}

pub(super) fn take(ctx: &Context) -> Option<(String, Vec<Key>)> {
    ctx.data_mut(|d| d.remove_temp(Id::new(COMMAND)))
}

// Keep scan data in the engine. The dock receives only the active pane's
// display values and sends the same commands as the canvas controls.
const DOCK: &str = "Radar dock command";

pub(super) fn theme_catalog() -> serde_json::Value {
    serde_json::json!(Colorway::ALL.map(|theme| {
        let c = theme.ink();
        let colors = [c.bg, c.surface, c.text, c.accent, c.border, c.selection_green(), c.secondary]
            .map(|v| v.to_hex());
        (theme, theme.name(), theme.mood(), colors, theme.basemap().slug())
    }))
}

pub(in crate::app) fn sync_theme(theme: Colorway) {
    // Storm volume has its own projection, but its ground uses the same map
    // styles as the radar. Publish only the active palette, without scene data.
    use crate::basemap_style::{fill, interstate, stroke, style};
    let map = theme.basemap();
    let ground = map.vector_palette().map(|p| {
        let rgb = |[r, g, b, _]: [u8; 4]| egui::Color32::from_rgb(r, g, b).to_hex();
        let line = |layer, class| stroke(p, layer, class).map(|(color, _)| rgb(color));
        let ink = style(p);
        serde_json::json!({
            "slug": map.slug(), "name": theme.name(),
            "land": ink.background.map(rgb), "water": fill(p, "water", "").map(rgb),
            "label": rgb(ink.label), "halo": rgb(ink.label_halo),
            "interstate": rgb(interstate(p).0),
            "motorway": line("transportation", "motorway"),
            "primary": line("transportation", "primary"),
            "secondary": line("transportation", "secondary"),
            "stateLine": line("boundary", "4"), "county": line("boundary", "6"),
        })
    });
    notify_theme(&serde_json::json!({
        "current": theme, "themes": theme_catalog(), "ground": ground
    }).to_string());
}

pub(in crate::app) fn take_theme(ctx: &Context) -> Option<Colorway> {
    ctx.data_mut(|d| d.remove_temp(Id::new("workspace colorway")))
}

#[wasm_bindgen]
pub fn radar_dock(command: &str, value: usize) {
    CTX.with(|cell| {
        if let Some(ctx) = cell.get() {
            if let Some(event) = command.strip_prefix("voice:") {
                super::voice::enqueue(value, event);
            } else if command == "theme" {
                if let Some(theme) = Colorway::ALL.get(value) {
                    ctx.data_mut(|d| d.insert_temp(Id::new("workspace colorway"), *theme));
                }
            } else if let Some(action) = command.strip_prefix("national:") {
                ctx.data_mut(|d| {
                    let events = d.get_temp_mut_or_default::<Vec<(String, usize)>>(Id::new(
                        "national commands",
                    ));
                    if action == "seek" && events.last().is_some_and(|e| e.0 == action) {
                        events.pop();
                    }
                    events.push((action.to_owned(), value));
                });
            } else {
                ctx.data_mut(|d| d.insert_temp(Id::new(DOCK), (command.to_owned(), value)));
            }
            ctx.request_repaint();
        }
    });
}

pub(super) fn dock(app: &mut super::HookEchoApp, ctx: &Context) {
    use super::{library, Moment, PaletteAction};
    use crate::app::OverlayToggle as Overlay;
    let layers = [Overlay::Alerts, Overlay::RadarSites, Overlay::StormReports, Overlay::RangeRings,
        Overlay::LinkCameras, Overlay::LinkTimes, Overlay::LockSourceFrame];
    let drawer = Id::new("lightweight_controls_drawer");
    let replay = Id::new("dock replay");
    let mut open = ctx.data(|d| d.get_temp::<bool>(replay).unwrap_or_default());
    let command = ctx.data_mut(|d| d.remove_temp::<(String, usize)>(Id::new(DOCK)));
    let national = app.lean_national_active() || app.comparing_forecast() || app.worldwide_view();
    if let Some((key, index)) = command {
        let locating = app.setup_locating();
        let t = &mut app.views[app.active].timeline;
        match key.as_str() {
            "live" => {
                if national {
                    app.open_lean_radar(ctx);
                }
                app.apply_palette(PaletteAction::GoLive, ctx);
                open = false;
            }
            "catalog" => {
                // Build the searchable index only on demand. Resolve commands
                // against the current registry again at activation.
                let tools = app.tool_index(ctx);
                let rows: Vec<_> = tools.iter().map(|e| (&e.id, e.group, &e.name)).collect();
                if let Ok(json) = serde_json::to_string(&rows) { dock_catalog(&json); }
            }
            key if key.starts_with("tool:") => {
                if let Some(entry) = library::lookup(&app.tool_index(ctx), &key[5..]) {
                    match entry.action {
                        library::Action::Replay => open = !open,
                        library::Action::Shortcut(k) if k != Key::Broadcast => super::interfaces::queue_shortcut(ctx, k),
                        library::Action::Shortcut(_) | library::Action::Product => (),
                        action => library::queue(ctx, action),
                    }
                }
            }
            key if key.starts_with("alert:") => app.open_alert_popup(&key[6..]),
            key if key.starts_with("frame:") || key.starts_with("speak:") => {
                let live = app.archive_warning_frame() == crate::app::DisplayedOverlayFrame::Live;
                if let Some(card) = crate::ui::warning_window::WarnCard::for_id(
                    app.active_alert_features(), &key[6..], live,
                ) {
                    if key.starts_with("frame:") {
                        if let Some(bounds) = card.bounds() {
                            app.fit_alert_area(ctx, map_rect(ctx).unwrap_or_else(|| ctx.content_rect()), bounds, false);
                        }
                    } else if crate::speech::reading_bulletin() {
                        crate::speech::stop_bulletin();
                    } else {
                        let mut text = crate::ui::warning_window::reading_text(&card.info);
                        if !live { text.insert_str(0, "Archived bulletin. "); }
                        crate::speech::read_bulletin(text);
                    }
                }
            }
            key if key.starts_with("place:") => app.show_saved_place(key[6..].to_string(), ctx),
            "overlay" => {
                if let Some(&layer) = layers.get(index) {
                    app.apply_palette(PaletteAction::ToggleOverlay(layer), ctx);
                }
            }
            "opacity" if !national => app.views[app.active].appearance.opacity = index.min(100) as f32 / 100.,
            "replay" => open = !open,
            "warnings" => {
                app.weather_layers.open = false;
                if app.map_margin_open() {
                    app.close_map_margin()
                } else {
                    app.open_station_alerts()
                }
                ctx.data_mut(|d| d.remove::<super::ControlsPage>(drawer));
            }
            "locate" if !locating => {
                app.weather_layers.open = false;
                app.open_lean_location(None);
                app.request_lean_fix();
            }
            "flat" | "3d" => app.set_projection(ctx, key == "3d"),
            "pin" => {
                app.analysis_pick = !app.analysis_pick;
                app.tool = super::MapTool::Interrogate;
            }
            "clearPin" => app.analysis_pin = None,
            "zoomIn" => app.zoom_active_map(1.),
            "zoomOut" => app.zoom_active_map(-1.),
            _ if national => (),
            "site" => app.site_dialog = Some(Default::default()),
            "detail" => super::interfaces::queue_shortcut(ctx, Key::Detail),
            "filter" => super::open_colors(ctx, app.views[app.active].moment),
            "speed" => {
                ctx.data_mut(|d| d.insert_temp(drawer, super::ControlsPage::Playback));
            }
            "toggle" => app.toggle_radar_loop(),
            "previous" | "next" | "restart" | "seek" if !t.frames.is_empty() => {
                app.autoplay_pending = false;
                match key.as_str() {
                    "restart" => t.restart_loop(),
                    "seek" => t.scrub_to(index.min(t.frames.len() - 1), 0.),
                    _ => t.step_cut(if key == "next" { 1 } else { -1 }),
                }
            }
            code => {
                let srv = code == "SRV";
                if let Some(m) = Moment::from_code(if srv { "VEL" } else { code }) {
                    app.apply_palette(PaletteAction::SetMoment(m, srv), ctx);
                }
            }
        }
    }
    if open {
        let mut chosen = false;
        // Draw the archive directly in the slot so scrolling and pointer
        // input use the same coordinates as the rendered storm list.
        if let Some(rect) = super::arrange::dock_region("Replay panel") {
            egui::Area::new(replay.with("dock"))
                .order(egui::Order::Foreground)
                .fade_in(false)
                .constrain(false)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    ui.set_clip_rect(rect);
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    ui.painter().rect_filled(rect, 0., ui.visuals().panel_fill.to_opaque());
                    egui::Frame::new().inner_margin(8).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Replay");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    open = false;
                                }
                            });
                        });
                        ui.separator();
                        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_width(ui.available_width().max(230.));
                            chosen = app.event_library(ui);
                        });
                    });
                });
        }
        open &= !chosen && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
    }
    ctx.data_mut(|d| d.insert_temp(replay, open));
    // These plots share the renderer, map pin and native sampling logic.
    for (i, name) in ["plot:profile", "plot:history", "plot:section"].iter().enumerate() {
        let Some(rect) = super::arrange::dock_region(name) else { continue };
        if rect.width() < 160. || rect.height() < 100. { continue; }
        egui::Area::new(Id::new(name))
            .order(egui::Order::Foreground)
            .fade_in(false).constrain(false).fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(rect);
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                match i {
                    0 => app.ascent_panel(app.active, ui, true),
                    1 => app.pulse_panel(app.active, ui, true),
                    _ => app.ascent_section(app.active, ui, true),
                }
            });
    }
    let warnings = app.dock_warning();
    let flags = layers.map(|layer| *app.overlay_flag(layer));
    let (point, _) = app.forecast_target();
    let (alert_total, bulletins) = app.dock_bulletins(ctx);
    let places: Vec<_> = app.settings.markers.iter().take(12).map(|m| (&m.id, &m.name)).collect();
    let pref = app.layer_prefs();
    let v = &app.views[app.active];
    let info = app.scan_readout(false);
    let (source, angle) = app.radar_values();
    let source = if source == "Auto" && !info.level.is_empty() {
        info.level
    } else {
        source
    };
    let filter = if app.rain_map() {
        v.active_threshold()
            .map_or_else(|| "Off".to_owned(), |x| format!("{x} dBZ"))
    } else {
        "Colors".to_owned()
    };
    let pin = app
        .analysis_pin
        .filter(|_| app.interface_pin_enabled() || app.analyst_open)
        .map(|[lon, lat]| {
            format!(
                "{lat:.3}°, {lon:.3}°  ·  {}",
                app.analysis_reading(app.active, [lon, lat])
            )
        });
    let time = v
        .presented_time()
        .map(|v| crate::timefmt::fmt_clock(v, app.active_tz(), true))
        .unwrap_or_default();
    let product = if v.moment == Moment::Velocity && v.srv {
        "SRV"
    } else {
        v.moment.short_name()
    };
    let legend =
        if !national && v.show_legend && v.show_radar && !app.radar_hidden_by_layer(app.active) {
            let table = v
                .appearance
                .table(&app.palettes, v.moment, app.settings.theme);
            let (lo, hi) = match (table.stops.first(), table.stops.last()) {
                (Some(a), Some(b)) if b.value > a.value => (a.value, b.value),
                _ => v.moment.value_range(),
            };
            let (factor, units) = crate::app::display_units(v.moment, &app.settings);
            // Cache the same swatches as the Inset scale across timeline frames.
            let id = Id::new("dock palette");
            let last = ctx.data(|d| d.get_temp::<std::sync::Arc<Scale>>(id));
            let bounds = (
                v.active_threshold(),
                v.appearance.upper_bounds[v.moment.index()],
            );
            let scale = last
                .filter(|s| s.bounds == bounds && s.stops == table.stops && s.range == (lo, hi))
                .unwrap_or_else(|| {
                    let mut colors = String::with_capacity(2048);
                    for i in 0..256 {
                        use std::fmt::Write;
                        let value = lo + (hi - lo) * i as f32 / 255.;
                        let [r, g, b, mut a] = table.sample(value).unwrap_or_default();
                        if bounds.0.is_some_and(|n| value < n)
                            || bounds.1.is_some_and(|n| value > n)
                        {
                            a = a.min(50);
                        }
                        let _ = write!(colors, "{r:02x}{g:02x}{b:02x}{a:02x}");
                    }
                    let scale = std::sync::Arc::new(Scale {
                        bounds,
                        range: (lo, hi),
                        stops: table.stops.clone(),
                        colors,
                    });
                    ctx.data_mut(|d| d.insert_temp(id, scale.clone()));
                    scale
                });
            Some((lo * factor, hi * factor, units, scale.colors.clone()))
        } else {
            None
        };
    let details = serde_json::json!({
        "source":source,"tilt":angle,"filter":filter,"age":info.age,"status":info.state,
        "live":!national && v.timeline.following && !v.timeline.cut_playback,
        "speed":app.settings.source_animation_speeds.get(crate::settings::AnimationSource::Radar),
        "raised":v.camera.pitch_deg>0.,"bearing":v.camera.bearing_deg,
        "pin":pin,"picking":app.analysis_pick,
        "warnings":warnings,"locating":app.setup_locating(),"legend":legend,
        "alertsOpen":app.map_margin_open(),"replayOpen":open,
        "city":wxdata::sites::site_by_id(&info.displayed).map(|s| s.city),
        "point":[(point[0]*10000.).round()/10000.,(point[1]*10000.).round()/10000.],
        "alertTotal":alert_total, "speaking":crate::speech::reading_bulletin(),
        "bulletins":bulletins,"places":places,"overlays":flags,"opacity":(v.appearance.opacity*100.).round(),
        "layers":[pref.storm,pref.obs,pref.satellite,pref.tropical,pref.cameras,pref.models],
        "pins":app.settings.toolbar.pins.iter().map(|&k|index(k)).collect::<Vec<_>>(),
        "span":([v.timeline.frames.first(), v.timeline.frames.last()].map(|f|
            f.and_then(|f| f.date_time()).map(|t|crate::timefmt::fmt_clock(t, app.active_tz(),false))))
    });
    update_scan(
        if national { "" } else { &info.displayed },
        v.custom_product.as_deref().unwrap_or(product),
        &time,
        v.timeline.playing,
        v.timeline.playhead,
        v.timeline.frames.len(),
        &details.to_string(),
    );
}
struct Scale {
    bounds: (Option<f32>, Option<f32>),
    range: (f32, f32),
    stops: Vec<crate::colormap::PalStop>,
    colors: String,
}
