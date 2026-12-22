//! One draft, committed only on the last choice. No changes to alert radii or data palettes.
use super::phone::preview_ink;
use super::*;
use crate::workspace_style::{Colorway, Ink, Layout, PhoneLayout};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use std::sync::mpsc::Receiver;

mod phone;
pub(super) use phone::phone_choices;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function workspaceStep(text,done) {
 const status=document.getElementById('radar-tour');
 if(status) status.textContent=text;
 if(done){
   const url=new URL(location.href);
   if(url.searchParams.has('setup')||url.searchParams.has('tour')){
     url.searchParams.delete('setup');url.searchParams.delete('tour');
     history.replaceState(history.state,'',url);
   }
 }
}")]
extern "C" {
    fn workspaceStep(text: &str, done: bool);
}
fn announce(text: &str, done: bool) {
    #[cfg(target_arch = "wasm32")]
    workspaceStep(text, done);
    let _ = (text, done);
}

#[derive(Default)]
pub(in crate::app) struct Setup {
    step: usize,
    category: usize,
    layout: Layout,
    phone_layout: PhoneLayout,
    theme: Colorway,
    toolbar: crate::settings::ToolbarPrefs,
    editor: Option<toolbar::editor::Editor>,
    query: String,
    gps: bool,
    search: Option<Receiver<Result<wxdata::geocode::SearchChoices, String>>>,
    hits: Vec<(String, [f64; 2])>,
    error: String,
    images: [Option<egui::TextureHandle>; 8],
    announced: Option<usize>,
}
const HEADINGS: [&str; 3] = [
    "Choose your layout",
    "Choose your theme",
    "Choose your location",
];
const CATEGORIES: [&str; 5] = ["All", "Everyday", "Analysis", "Desk", "Mobile"];
const MOBILE: usize = CATEGORIES.len() - 1;
const IMAGES: [&[u8]; 8] = [
    include_bytes!("../../../data/setup/0.jpg"),
    include_bytes!("../../../data/setup/1.jpg"),
    include_bytes!("../../../data/setup/2.jpg"),
    include_bytes!("../../../data/setup/3.jpg"),
    include_bytes!("../../../data/setup/4.jpg"),
    include_bytes!("../../../data/setup/5.jpg"),
    include_bytes!("../../../data/setup/6.jpg"),
    include_bytes!("../../../data/setup/7.jpg"),
];

fn text(ui: &Ui, r: Rect, align: Align2, s: &str, size: f32, color: Color32) {
    let point = align.pos_in_rect(&r);
    ui.painter_at(r)
        .text(point, align, s, FontId::proportional(size), color);
}
fn action(ui: &mut Ui, w: f32, h: f32, s: &str, primary: bool, c: Ink) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(w, h), egui::Sense::click());
    let hot = response.hovered() || response.has_focus();
    ui.painter().rect(
        r,
        9,
        if primary {
            if hot {
                c.accent.lerp_to_gamma(c.secondary, 0.25)
            } else {
                c.accent
            }
        } else if hot {
            c.selected()
        } else {
            c.surface
        },
        Stroke::new(1., if hot || primary { c.accent } else { c.border }),
        StrokeKind::Inside,
    );
    text(
        ui,
        r,
        Align2::CENTER_CENTER,
        s,
        if h < 38. { 12. } else { 15. },
        if primary { c.bg } else { c.text },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .named(s)
        .clicked()
}
impl Setup {
    fn picture(&mut self, ui: &Ui, r: Rect, index: usize) {
        Self::archive(ui, r, index, &mut self.images[index]);
    }

    fn archive(ui: &Ui, r: Rect, index: usize, handle: &mut Option<egui::TextureHandle>) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let texture = handle.get_or_insert_with(|| {
            let image = image::load_from_memory(IMAGES[index])
                .expect("bundled archive")
                .to_rgb8();
            ui.ctx().load_texture(
                "Archive sample",
                egui::ColorImage::from_rgb(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let a = r.aspect_ratio() / texture.aspect_ratio();
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(a.min(1.), (1. / a).min(1.)));
        ui.painter()
            .add(egui::epaint::RectShape::filled(r, 5, Color32::WHITE).with_texture(texture.id(), uv));
    }
    fn preview(&mut self, ui: &Ui, r: Rect) {
        use Layout::*;
        let c = self.theme.ink();
        let l = self.layout;
        let standard = !self.toolbar.hidden && self.toolbar.is_standard();
        let small = r.height() < 230.;
        let h = if small { 21. } else { 35. };
        if self.step == 0 {
            // Keep the real workspace visible while comparing layouts. Clip the
            // photographed shortcut row when the user's version replaces it.
            let custom = !standard && !self.toolbar.hidden;
            let photo = if custom { r.with_max_y(r.bottom() - h - 3.) } else { r };
            if super::interfaces::workspace_photo(ui, l, photo, false, !standard) {
                if custom {
                    toolbar::editor::preview(ui, r.with_min_y(r.bottom() - h), &self.toolbar, toolbar::editor::View::for_layout(l), c);
                }
                return;
            }
        }
        ui.painter()
            .rect(r, 12, c.bg, Stroke::new(1., c.border), StrokeKind::Inside);
        let inner = r.shrink(6.);
        let top = inner.with_max_y(inner.top() + h);
        text(
            ui,
            top.shrink2(vec2(6., 0.)),
            Align2::LEFT_CENTER,
            if l == Atlas { "MRMS" } else { "KRTX" },
            13.,
            c.secondary,
        );
        text(
            ui,
            top,
            Align2::CENTER_CENTER,
            "ARCHIVE PREVIEW",
            11.,
            c.muted(),
        );
        text(
            ui,
            top.shrink2(vec2(6., 0.)),
            Align2::RIGHT_CENTER,
            "Warnings",
            11.,
            c.warning,
        );
        let mut map = inner.shrink2(vec2(0., h + 3.));
        if self.toolbar.hidden { map.max.y = inner.bottom(); }
        let side = match l {
            Meridian | Briefing | Watchtower | Vector | Fieldbook | Outlook | Magnet | Section => {
                0.24
            }
            Horizon | Relay => 0.08,
            _ => 0.,
        };
        if side > 0. {
            let w = map.width() * side;
            let panel = if matches!(l, Briefing | Magnet | Section) {
                let p = map.with_min_x(map.right() - w);
                map.max.x -= w + 3.;
                p
            } else {
                let p = map.with_max_x(map.left() + w);
                map.min.x += w + 3.;
                p
            };
            ui.painter().rect_filled(panel, 5, c.surface);
            if l == Section {
                self.picture(ui, panel, 7)
            } else {
                let lines = match l {
                    Watchtower => ["Places", "Home", "Work", "Alerts"],
                    Briefing => ["Warnings", "Forecast", "Sounding", "Models"],
                    Vector => ["REF", "VEL", "CC", "ZDR"],
                    Fieldbook => ["METAR", "Wind", "Pressure", "Dew point"],
                    Outlook => ["Forecast", "Profile", "CAPE", "Spread"],
                    _ => ["Radar", "Layers", "Places", "Tools"],
                };
                for (i, s) in lines.iter().enumerate() {
                    let y = panel.top() + (i as f32 + 0.5) * (panel.height() / 4.).min(46.);
                    let color = if i == 0 { c.accent } else { c.muted() };
                    if w > 65. {
                        text(
                            ui,
                            panel.with_min_y(y - 9.).with_max_y(y + 9.),
                            Align2::CENTER_CENTER,
                            s,
                            11.,
                            color,
                        )
                    } else {
                        ui.painter()
                            .circle_filled(pos2(panel.center().x, y), 3., color);
                    }
                }
            }
        }
        let panes = if l == Atlas { 2 } else { l.panes() };
        let cols = if panes > 1 { 2 } else { 1 };
        let rows = if l.panes() == 4 { 2 } else { 1 };
        let tile = vec2(map.width() / cols as f32, map.height() / rows as f32);
        for i in 0..panes {
            let t = Rect::from_min_size(
                map.min + vec2((i % cols) as f32 * tile.x, (i / cols) as f32 * tile.y),
                tile,
            )
            .shrink(1.);
            let index = match l {
                Atlas => {
                    if i == 0 {
                        5
                    } else {
                        0
                    }
                }
                Summit => 6,
                Stratus if i == 1 => 4,
                _ => i,
            };
            self.picture(ui, t, index);
            let label = t
                .shrink(4.)
                .with_max_y(t.top() + 22.)
                .with_max_x(t.left() + 52.);
            ui.painter().rect_filled(label, 4, c.bg);
            text(
                ui,
                label,
                Align2::CENTER_CENTER,
                ["REF", "VEL", "CC", "ZDR", "IR", "US", "3D", "RF"][index],
                11.,
                c.text,
            );
        }
        let dock = inner.with_min_y(inner.bottom() - h);
        if self.toolbar.hidden { return; }
        if !standard {
            toolbar::editor::preview(ui, dock, &self.toolbar, toolbar::editor::View::for_layout(l), c);
        } else if l == Reel {
            for i in 0..32 {
                let x = dock.left() + dock.width() * (i as f32 + 0.5) / 32.;
                ui.painter().vline(
                    x,
                    dock.shrink(5.).y_range(),
                    Stroke::new(2., if i < 23 { c.secondary } else { c.border }),
                );
            }
        } else {
            let labels = if l == Beacon {
                ["Rain", "Wind", "Play", "Places", "Layers"]
            } else {
                ["Radar", "Analysis", "Play", "Layers", "Places"]
            };
            for (i, s) in labels.iter().enumerate() {
                let cell = Rect::from_center_size(
                    pos2(
                        dock.left() + dock.width() * (i as f32 + 0.5) / 5.,
                        dock.center().y,
                    ),
                    vec2(dock.width() / 5. - 4., h - 2.),
                );
                if i == 0 {
                    ui.painter().rect_filled(cell, 6, c.accent);
                }
                text(
                    ui,
                    cell,
                    Align2::CENTER_CENTER,
                    s,
                    if small { 11. } else { 13. },
                    if i == 0 { c.bg } else { c.text },
                );
            }
        }
    }
    fn categories(&mut self, ui: &mut Ui, c: Ink, allow_mobile: bool) {
        let count = if allow_mobile { CATEGORIES.len() } else { MOBILE };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let w = ui.available_width() - 3. * (count - 1) as f32;
            for (i, category) in CATEGORIES[..count].iter().enumerate() {
                let fraction = if allow_mobile {
                    [0.12, 0.26, 0.24, 0.17, 0.21][i]
                } else {
                    0.25
                };
                if action(ui, w * fraction, 33., category, i == self.category, c) {
                    self.category = i;
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, c: Ink) {
        let layouts = self.step == 0;
        egui::ScrollArea::vertical()
            .id_salt(("presets", self.step, self.category))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                for i in 0..if layouts {
                    Layout::ALL.len()
                } else {
                    Colorway::ALL.len()
                } {
                    let l = Layout::ALL[i % Layout::ALL.len()];
                    let t = Colorway::ALL[i % Colorway::ALL.len()];
                    if layouts && self.category != 0 && CATEGORIES[self.category] != l.category() {
                        continue;
                    }
                    let (name, detail, on) = if layouts {
                        (l.name(), l.audience(), l == self.layout)
                    } else {
                        (t.name(), t.mood(), t == self.theme)
                    };
                    let (r, res) = ui.allocate_exact_size(
                        vec2(ui.available_width() - 10., 65.),
                        egui::Sense::click(),
                    );
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let hot = res.hovered() || res.has_focus();
                    ui.painter().rect(
                        r,
                        10,
                        if on { c.selected() } else { c.surface },
                        Stroke::new(
                            if on { 1.6 } else { 1. },
                            if hot || on { c.accent } else { c.border },
                        ),
                        StrokeKind::Inside,
                    );
                    let thumb =
                        Rect::from_center_size(pos2(r.left() + 43., r.center().y), vec2(66., 43.));
                    if layouts && super::interfaces::thumbnail(ui, l, thumb, true) {
                        // Primary choices use the same gallery previews as the map switcher.
                    } else if layouts {
                        let panes = if l == Layout::Atlas { 2 } else { l.panes() };
                        let cols = panes.min(2);
                        let dim = vec2(
                            thumb.width() / cols as f32,
                            thumb.height() / if l.panes() == 4 { 2. } else { 1. },
                        );
                        for j in 0..panes {
                            let index = match l {
                                Layout::Atlas => {
                                    if j == 0 {
                                        5
                                    } else {
                                        0
                                    }
                                }
                                Layout::Summit => 6,
                                Layout::Section => 7,
                                Layout::Stratus if j == 1 => 4,
                                _ => j,
                            };
                            self.picture(
                                ui,
                                Rect::from_min_size(
                                    thumb.min
                                        + vec2(
                                            (j % cols) as f32 * dim.x,
                                            (j / cols) as f32 * dim.y,
                                        ),
                                    dim,
                                )
                                .shrink(0.6),
                                index,
                            );
                        }
                        use Layout::*;
                        let bars = match l {
                            Horizon | Relay => (6., 6., 0., 0.),
                            Meridian | Watchtower | Vector => (16., 0., 0., 4.),
                            Briefing | Magnet => (0., 16., 5., 3.),
                            Beacon | Pocket => (0., 0., 0., 11.),
                            Reel => (0., 0., 4., 9.),
                            Outlook | Fieldbook | Stratus => (0., 0., 4., 7.),
                            Gallery => (0., 0., 7., 0.),
                            _ => (0., 0., 0., 5.),
                        };
                        for bar in [
                            thumb.with_max_x(thumb.left() + bars.0),
                            thumb.with_min_x(thumb.right() - bars.1),
                            thumb.with_max_y(thumb.top() + bars.2),
                            thumb.with_min_y(thumb.bottom() - bars.3),
                        ] {
                            if bar.is_positive() {
                                ui.painter().rect_filled(bar, 1, c.bg);
                                let unit = if bar.width() > bar.height() {
                                    vec2(9., 0.)
                                } else {
                                    vec2(0., 6.)
                                };
                                for k in -2..=2 {
                                    ui.painter().circle_filled(
                                        bar.center() + unit * k as f32,
                                        1.3,
                                        if k == 0 { c.accent } else { c.muted() },
                                    );
                                }
                            }
                        }
                    } else {
                        let p = t.ink();
                        ui.painter().rect_filled(thumb, 6, p.bg);
                        for (j, color) in [p.text, p.secondary, p.accent].iter().enumerate() {
                            ui.painter().circle_filled(
                                thumb.center() + vec2((j as f32 - 1.) * 16., 0.),
                                9.,
                                *color,
                            );
                        }
                    }
                    let body = r
                        .with_min_x(thumb.right() + 11.)
                        .with_max_x(r.right() - 28.);
                    text(
                        ui,
                        body.translate(vec2(0., -10.)),
                        Align2::LEFT_CENTER,
                        name,
                        16.,
                        if on { c.accent } else { c.text },
                    );
                    let fit = ui.painter().layout_no_wrap(
                        detail.into(),
                        FontId::proportional(12.),
                        c.muted(),
                    );
                    if fit.size().x <= body.width() {
                        text(
                            ui,
                            body.translate(vec2(0., 11.)),
                            Align2::LEFT_CENTER,
                            detail,
                            12.,
                            c.muted(),
                        );
                    } else {
                        text(
                            ui,
                            body.translate(vec2(0., 11.)),
                            Align2::LEFT_CENTER,
                            if layouts {
                                l.category()
                            } else {
                                detail.split(" with").next().unwrap_or(detail)
                            },
                            11.,
                            c.muted(),
                        );
                    }
                    if on {
                        let center = pos2(r.right() - 18., r.center().y);
                        ui.painter().circle_filled(center, 9., c.accent);
                        ui.painter().text(
                            center,
                            Align2::CENTER_CENTER,
                            ph::CHECK,
                            FontId::proportional(14.),
                            c.bg,
                        );
                    }
                    if res.named_toggle_hint(name, on, detail).clicked() {
                        if layouts {
                            self.layout = l
                        } else {
                            self.theme = t
                        }
                    }
                }
            });
    }
}

impl HookEchoApp {
    fn setup_location(&mut self, ui: &mut Ui, d: &mut Setup, c: Ink, phone: bool) -> Option<(String, [f64; 2])> {
        let mut chosen = None;
        let w = ui.available_width() - 10.;
        let row_height = if phone { 48. } else { 43. };
        let submit = ui
            .horizontal(|ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut d.query)
                        .hint_text(RichText::new(if w < 350. {
                            "City, ZIP or radar ID"
                        } else {
                            "City, ZIP, address or radar ID"
                        }).color(c.muted()))
                        .font(FontId::proportional(if phone { 16. } else { 15. }))
                        .margin(egui::Margin::symmetric(10, if phone { 14 } else { 10 }))
                        .desired_width((w - 109.).max(60.)),
                );
                crate::ui::a11y::record_target(&input, "Search workspace locations");
                if input.changed() {
                    d.search = None;
                    d.hits.clear();
                    d.error.clear();
                }
                action(ui, 78., if phone { 48. } else { 40. }, "Search", true, c)
                    || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            })
            .inner;
        let q = d.query.trim().to_ascii_uppercase();
        if submit && !q.is_empty() {
            d.gps = false;
            d.error.clear();
            d.hits.clear();
            if !wxdata::sites::all().any(|s| s.id == q && wxdata::sites::is_nexrad(s.id)) {
                let query = d.query.trim().to_string();
                let http = self.http.clone();
                let ctx = ui.ctx().clone();
                let (tx, rx) = std::sync::mpsc::channel();
                d.search = Some(rx);
                self.spawner.spawn(async move {
                    let _ = tx.send(wxdata::geocode::search_choices(&http, &query).await);
                    ctx.request_repaint();
                });
            }
        }
        if let Some(rx) = d.search.take() {
            match rx.try_recv() {
                Ok(Ok(results)) => {
                    if results.suggested {
                        d.error = "Suggested matches · Check the street before selecting.".into();
                    }
                    for (_, address, lat, lon) in results.results {
                        d.hits.push((address, [lon, lat]));
                    }
                    if d.hits.is_empty() {
                        d.error = "No matches. Try another city or radar ID.".into();
                    }
                }
                Ok(Err(e)) => d.error = e,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    d.search = Some(rx);
                    ui.label("Searching…");
                }
                Err(_) => d.error = "Search interrupted. Try again.".into(),
            }
        }
        if action(
            ui,
            w,
            row_height,
            if d.gps {
                "Locating…"
            } else {
                "Use my location"
            },
            false,
            c,
        ) && !d.gps
        {
            d.gps = true;
            d.error.clear();
            d.search = None;
            self.request_lean_fix();
        }
        if d.gps {
            if let Some(point) = self.setup_fix() {
                d.gps = false;
                chosen = Some(("Current location".into(), point));
            } else if !self.setup_locating() {
                d.error = "Location unavailable. Search or choose a station.".into();
                d.gps = false;
            }
        }
        if !d.error.is_empty() {
            ui.colored_label(c.warning, &d.error);
        }
        let mut row = |ui: &mut Ui, name: &str, point| {
            let res = ui
                .add_sized(
                    [w, row_height],
                    egui::Button::new(RichText::new(name).size(14.).color(c.text))
                        .wrap()
                        .fill(c.surface)
                        .stroke(Stroke::new(1., c.border))
                        .corner_radius(8),
                )
                .named(name);
            if res.clicked() {
                chosen = Some((name.to_owned(), point));
            }
        };
        for (name, point) in &d.hits {
            row(ui, name, *point);
        }
        if !self.settings.markers.is_empty() {
            ui.colored_label(c.secondary, "SAVED PLACES");
            for m in &self.settings.markers {
                row(ui, &m.name, [m.lon, m.lat]);
            }
        }
        if q.is_empty() {
            ui.colored_label(c.secondary, "RADAR STATIONS");
        } else {
            ui.colored_label(c.secondary, "STATION SEARCH");
        }
        let current = self.views[self.active].site.as_deref().unwrap_or("KTLX");
        let defaults = [current, "KTLX", "KFWS", "KLOT", "KTBW", "KRTX", "KOKX"];
        for site in wxdata::sites::all()
            .filter(|s| {
                wxdata::sites::is_nexrad(s.id)
                    && if q.is_empty() {
                        defaults.contains(&s.id)
                    } else {
                        s.id.contains(&q) || s.city.to_ascii_uppercase().contains(&q)
                    }
            })
            .take(15)
        {
            row(
                ui,
                &format!("{}   ·   {}", site.id, site.city),
                [site.longitude as f64, site.latitude as f64],
            );
        }
        chosen
    }

    pub(in crate::app) fn workspace_setup(&mut self, ctx: &egui::Context) {
        if !self.tour.open {
            if self.setup.take().is_some() {
                self.cancel_setup_fix();
                announce("", false);
                crate::platform::set_back_consumed(false);
            }
            return;
        }
        #[cfg(target_arch = "wasm32")]
        let linked = self
            .last_goto_hash
            .as_deref()
            .is_some_and(|h| h.starts_with("#goto=") || h.starts_with("#scene="));
        #[cfg(not(target_arch = "wasm32"))]
        let linked = false;
        let allow_mobile = self.supports_phone_layouts();
        let handset = allow_mobile && Self::handset_screen(ctx);
        let mut d = self.setup.take().unwrap_or_else(|| Setup {
            category: if allow_mobile && self.settings.phone_on_desktop { MOBILE } else { 0 },
            layout: self.settings.layout,
            phone_layout: self.settings.phone_layout,
            theme: self.settings.colorway,
            toolbar: self.settings.toolbar.clone(),
            ..Default::default()
        });
        // Editing the bar is optional within either of the first two steps.
        // The draft only becomes a preference when setup finishes.
        if let Some(editor) = d.editor.as_mut() {
            if let Some(save) = editor.show(ctx, d.theme.ink()) {
                if save { d.toolbar = std::mem::take(&mut editor.prefs); }
                d.editor = None;
                d.announced = None;
                ctx.request_repaint();
            }
            self.setup = Some(d);
            return;
        }
        if d.announced != Some(d.step) {
            announce(HEADINGS[d.step], false);
            d.announced = Some(d.step);
        }
        let mut apply = false;
        let mut choice = None;
        let mut cancel = false;
        let mut back = crate::platform::take_back_pressed() ||
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::platform::set_back_consumed(d.step > 0 || self.settings.setup_done);
        let screen = ctx.content_rect();
        // The viewport controls the picker geometry. The selected tab controls
        // which draft, theme samples and preview to use through all three steps.
        let phone = handset || d.category == MOBILE;
        let c = if phone {
            preview_ink(d.phone_layout, d.theme)
        } else {
            d.theme.ink()
        };
        let wide = !handset && screen.width() >= 830. && screen.height() > 430.;
        let pad = if wide { 34. } else { 14. };
        let mut canvas = screen.shrink2(vec2(pad, pad * 0.7));
        canvas.set_center(screen.center());
        let max_width = if handset { 540. } else { 1320. };
        if canvas.width() > max_width {
            canvas = Rect::from_center_size(canvas.center(), vec2(max_width, canvas.height()));
        }
        let short = canvas.height() < 520.;
        egui::Modal::new("workspace_picker".into())
            .frame(egui::Frame::NONE.fill(c.bg))
            .backdrop_color(c.bg)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.set_max_size(screen.size());
                let title = canvas.with_max_y(canvas.top() + if short { 28. } else { 44. });
                if wide {
                    super::interfaces::logo(ui, title, c.text);
                }
                let span = (canvas.width() / 3.).min(136.);
                for (i, s) in ["Layout", "Theme", "Location"].iter().enumerate() {
                    let x = title.center().x + (i as f32 - 1.) * span;
                    let t = Rect::from_center_size(
                        pos2(x, title.center().y),
                        vec2(span - 2., title.height()),
                    );
                    let color = if d.step == i {
                        c.accent
                    } else if d.step > i {
                        c.secondary
                    } else {
                        c.muted()
                    };
                    text(
                        ui,
                        t,
                        Align2::CENTER_CENTER,
                        &format!("{}   {}", i + 1, s),
                        14.,
                        color,
                    );
                    ui.painter().hline(
                        t.x_range(),
                        t.bottom(),
                        Stroke::new(2., if d.step >= i { color } else { c.border }),
                    );
                }
                if wide && self.settings.setup_done {
                    let rect = title.with_min_x(title.right() - 85.);
                    text(ui, rect, Align2::CENTER_CENTER, "Cancel", 14., c.muted());
                    cancel = ui
                        .interact(rect, ui.id().with("cancel"), egui::Sense::click())
                        .named("Cancel changes")
                        .clicked();
                }
                let mut left = canvas.with_min_y(title.bottom() + if wide { 30. } else { 10. });
                if wide {
                    let w = (canvas.width() * 0.36).clamp(330., 430.);
                    left.max.x = left.left() + w;
                    let right = canvas.with_min_x(left.right() + pad);
                    if phone {
                        d.phone_preview(ui, right.with_min_y(left.top()), c);
                    } else {
                        let h = (right.width() * 0.62).min(left.height() - 114.);
                        let r = Rect::from_center_size(
                            right.center() + vec2(0., -30.),
                            vec2(right.width(), h),
                        );
                        d.preview(ui, r);
                        let below = right.with_min_y(r.bottom() + 14.);
                        text(
                            ui,
                            below,
                            Align2::LEFT_TOP,
                            &format!("{}   /   {}", d.layout.name(), d.theme.name()),
                            22.,
                            c.text,
                        );
                        ui.painter().text(
                            below.min + vec2(0., 33.),
                            Align2::LEFT_TOP,
                            if d.step == 1 {
                                d.theme.mood()
                            } else {
                                d.layout.concept()
                            },
                            FontId::proportional(if right.width() < 500. { 12. } else { 14. }),
                            c.muted(),
                        );
                    }
                }
                let headline = left.with_max_y(left.top() + if short { 29. } else { 42. });
                if handset && !short {
                    let image = crate::icon::texture(ui.ctx(), 64);
                    ui.painter().image(
                        image.id(),
                        Rect::from_center_size(headline.right_center() - vec2(19., 0.), vec2(28., 28.)),
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                text(
                    ui,
                    headline,
                    Align2::LEFT_CENTER,
                    HEADINGS[d.step],
                    if short || (phone && headline.width() < 322.) { 21. } else { 26. },
                    c.text,
                );
                left.min.y = headline.bottom() + 6.;
                if handset && left.height() > 570. {
                    let tip = match d.step {
                        0 => "Switch layouts anytime on the map.",
                        1 => "Radar colors stay the same in every theme.",
                        _ => "Use GPS or search by address or station.",
                    };
                    text(ui, left, Align2::LEFT_TOP, tip, 14., c.muted());
                    left.min.y += 31.;
                }
                if !phone && !wide && !short && d.step != 2 {
                    let r = left.with_max_y(left.top() + (left.height() * 0.26).min(200.));
                    d.preview(ui, r);
                    left.min.y = r.bottom() + 10.;
                }
                let footer = left.with_min_y(left.bottom() - 46.);
                left.max.y = footer.top() - 10.;
                ui.scope_builder(
                    egui::UiBuilder::new().id_salt(d.step).max_rect(left),
                    |ui| {
                        ui.set_clip_rect(left);
                        ui.spacing_mut().item_spacing = vec2(7., 8.);
                        ui.visuals_mut().override_text_color = Some(c.text);
                        ui.visuals_mut().extreme_bg_color = c.surface;
                        if !handset && d.step == 0 {
                            d.categories(ui, c, allow_mobile);
                        }
                        if d.step == 2 {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    choice = self.setup_location(ui, &mut d, c, phone);
                                });
                        } else if handset || d.category == MOBILE {
                            if !handset && d.step == 0 {
                                ui.label(RichText::new("Use phone controls on this screen.").color(c.muted()));
                            }
                            d.phone_list(ui, c);
                        } else {
                            if toolbar::editor::shortcut(ui, &d.toolbar, c) {
                                d.editor = Some(toolbar::editor::Editor::new(
                                    &d.toolbar,
                                    toolbar::editor::View::for_layout(d.layout),
                                ));
                                announce("Customize bottom bar", false);
                                ctx.request_repaint();
                            }
                            d.list(ui, c);
                        }
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(footer)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        if d.step > 0 {
                            back |= action(ui, 68., 45., "Back", false, c);
                        } else if self.settings.setup_done && !wide {
                            cancel |= action(ui, 73., 45., "Cancel", false, c);
                        }
                        let w = ui.available_width();
                        if d.step < 2 {
                            if action(
                                ui,
                                w,
                                45.,
                                if d.step == 0 {
                                    "Choose theme"
                                } else {
                                    "Choose location"
                                },
                                true,
                                c,
                            ) {
                                d.step += 1;
                            }
                        } else if self.settings.setup_done || linked {
                            apply = action(
                                ui,
                                w,
                                45.,
                                if self.settings.setup_done {
                                    "Keep current location"
                                } else {
                                    "Use linked location"
                                },
                                true,
                                c,
                            );
                        } else {
                            ui.label(
                                RichText::new("Select a place to open live radar.")
                                    .size(13.)
                                    .color(c.muted()),
                            );
                        }
                    },
                );
            });
        if back {
            if d.step == 0 {
                cancel = self.settings.setup_done;
            } else {
                d.step -= 1;
                d.gps = false;
                d.search = None;
            }
        }
        let choice_made = choice.is_some();
        if let Some((name, [lon, lat])) = choice {
            if let Some(site) = crate::geo::nearest_nexrad_site_id(lon, lat) {
                self.open_lean_radar(ctx);
                self.goto_view(&site, lon, lat, 9., None);
                self.views[0].moment = Moment::Reflectivity;
                self.views[0].camera_motion.cancel();
                self.views[0].recenter_on_ready = false;
                self.autoplay_pending = true;
                self.settings.default_site = site.clone();
                let (x, y) = self.views[0].camera.center;
                self.settings.last_view = Some(crate::settings::StartView {
                    site,
                    x,
                    y,
                    zoom: 9.,
                });
                self.setup_place(name, [lon, lat]);
                apply = true;
            } else {
                d.error = "Outside NEXRAD range. Choose a nearby radar station.".into();
            }
        }
        if apply || cancel {
            self.cancel_setup_fix();
            self.tour.dismiss();
            announce("", true);
            crate::platform::set_back_consumed(false);
            if apply {
                let reset = self.phone_active != phone || !self.settings.setup_done || choice_made;
                self.settings.colorway = d.theme;
                self.settings.setup_done = true;
                self.settings.radar_lesson.clear();
                if !handset && allow_mobile {
                    self.settings.phone_on_desktop = phone;
                }
                if phone {
                    if reset || self.settings.phone_layout != d.phone_layout {
                        self.apply_phone_layout(ctx, d.phone_layout);
                    }
                } else {
                    let changed = self.settings.layout != d.layout;
                    if changed { self.record_interface_change(ctx); }
                    self.settings.layout = d.layout;
                    self.settings.toolbar = d.toolbar;
                    if reset || changed {
                        self.apply_layout(ctx);
                    }
                }
                self.settings_checked = None;
                self.request_settings_save();
            }
        } else {
            self.setup = Some(d);
        }
    }
}
