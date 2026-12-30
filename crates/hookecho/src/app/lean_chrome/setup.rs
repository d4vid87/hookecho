//! One draft, committed only on the last choice. No changes to alert radii or data palettes.
#[cfg(target_arch = "wasm32")]
mod web;
use super::*;
use crate::workspace_style::{Colorway, Ink, PhoneLayout};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Ui};
use egui_phosphor::regular as ph;
use std::sync::mpsc::Receiver;

mod phone;
pub(super) use phone::phone_choices;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function workspaceStep(text,done) {
 if(!text) globalThis.__setup?.close();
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
    #[cfg(target_arch = "wasm32")]
    browser: Option<bool>,
    step: usize,
    mobile: bool,
    phone_layout: PhoneLayout,
    open_sky: bool,
    theme: Colorway,
    theme_chosen: bool,
    query: String,
    gps: bool,
    search: Option<Receiver<Result<wxdata::geocode::SearchChoices, String>>>,
    hits: Vec<(String, [f64; 2])>,
    error: String,
    images: [Option<egui::TextureHandle>; 2],
    announced: Option<usize>,
}
const HEADINGS: [&str; 3] = [
    "Choose your layout",
    "Choose your theme",
    "Choose your location",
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

    pub(super) fn archive(
        ui: &Ui,
        r: Rect,
        index: usize,
        handle: &mut Option<egui::TextureHandle>,
    ) {
        if !ui.is_rect_visible(r) {
            return;
        }
        if handle.is_none() {
            *handle = super::artwork::image(ui, ["sample0", "sample1"][index]);
        }
        let Some(texture) = handle else { return };
        let a = r.aspect_ratio() / texture.aspect_ratio();
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(a.min(1.), (1. / a).min(1.)));
        ui.painter().add(
            egui::epaint::RectShape::filled(
                r,
                if r.height() < 20. { 2 } else { 5 },
                Color32::WHITE,
            )
            .with_texture(texture.id(), uv),
        );
    }
    fn preview(&mut self, ui: &Ui, r: Rect) {
        let c = self.theme.ink();
        let small = r.height() < 230.;
        let h = if small { 21. } else { 35. };
        ui.painter()
            .rect(r, 12, c.bg, Stroke::new(1., c.border), StrokeKind::Inside);
        let inner = r.shrink(6.);
        let top = inner.with_max_y(inner.top() + h);
        text(
            ui,
            top.shrink2(vec2(6., 0.)),
            Align2::LEFT_CENTER,
            "KRTX",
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
        let mut map = inner.with_min_y(top.bottom() + 3.);
        if self.open_sky {
            let shelf = map.with_min_y(map.bottom() - h);
            map.max.y = shelf.top();
            for (i, name) in ["Playback", "Products", "Station", "Scale", "Views", "Tools"]
                .iter()
                .enumerate()
            {
                let cell = presets::cells(shelf, i, 6);
                text(
                    ui,
                    cell,
                    Align2::CENTER_CENTER,
                    name,
                    if r.width() < 370. { 9. } else { 11. },
                    if i == 0 {
                        c.selection_green()
                    } else {
                        c.muted()
                    },
                );
            }
        }
        self.picture(ui, map, 0);
    }

    fn categories(&mut self, ui: &mut Ui, c: Ink) {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            for (mobile, name) in [(false, "Desktop"), (true, "Mobile")] {
                if action(ui, w, 33., name, mobile == self.mobile, c) {
                    self.mobile = mobile;
                }
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, c: Ink) {
        egui::ScrollArea::vertical()
            .id_salt("themes")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                for t in Colorway::ALL {
                    let (name, detail, on) = (t.name(), t.mood(), t == self.theme);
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
                    {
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
                            detail.split(" with").next().unwrap_or(detail),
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
                        self.theme = t;
                        self.theme_chosen = true;
                    }
                }
            });
    }
}

impl HookEchoApp {
    fn setup_location(
        &mut self,
        ui: &mut Ui,
        d: &mut Setup,
        c: Ink,
        phone: bool,
    ) -> Option<(String, [f64; 2])> {
        let mut chosen = None;
        let w = ui.available_width() - 10.;
        let row_height = if phone { 48. } else { 43. };
        let submit = ui
            .horizontal(|ui| {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut d.query)
                        .hint_text(
                            RichText::new(if w < 350. {
                                "City, ZIP or radar ID"
                            } else {
                                "City, ZIP, address or radar ID"
                            })
                            .color(c.muted()),
                        )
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
            mobile: allow_mobile && (self.settings.phone_on_desktop || self.touch_prefs(ctx).dock),
            phone_layout: self.settings.phone_layout,
            open_sky: self.settings.radar_layout.open_sky(),
            theme: self.settings.colorway,
            ..Default::default()
        });
        #[cfg(target_arch = "wasm32")]
        if self.web_setup(ctx, &mut d, linked, handset, allow_mobile) {
            if self.tour.open {
                self.setup = Some(d);
            }
            return;
        }
        if d.announced != Some(d.step) {
            announce(HEADINGS[d.step], false);
            d.announced = Some(d.step);
        }
        let mut apply = false;
        let mut choice = None;
        let mut cancel = false;
        let mut back = crate::platform::take_back_pressed()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::platform::set_back_consumed(d.step > 0 || self.settings.setup_done);
        let screen = ctx.content_rect();
        // The viewport controls the picker geometry. The selected tab controls
        // which draft, theme samples and preview to use through all three steps.
        let phone = handset || d.mobile;
        let c = d.theme.ink();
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
                    super::interfaces::logo(ui, title);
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
                            &format!("{}   /   {}", if d.open_sky { "Open sky" } else { "Desktop radar" }, d.theme.name()),
                            22.,
                            c.text,
                        );
                        ui.painter().text(
                            below.min + vec2(0., 33.),
                            Align2::LEFT_TOP,
                            if d.step == 1 {
                                d.theme.mood()
                            } else if d.open_sky {
                                "Full-width radar with one control shelf below the map."
                            } else {
                                "Station controls above the map, color scale on the right."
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
                        Rect::from_center_size(
                            headline.right_center() - vec2(19., 0.),
                            vec2(28., 28.),
                        ),
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                text(
                    ui,
                    headline,
                    Align2::LEFT_CENTER,
                    HEADINGS[d.step],
                    if short || (phone && headline.width() < 322.) {
                        21.
                    } else {
                        26.
                    },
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
                        if !handset && allow_mobile && d.step == 0 {
                            d.categories(ui, c);
                        }
                        if d.step == 2 {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    choice = self.setup_location(ui, &mut d, c, phone);
                                });
                        } else if phone && d.step == 0 {
                            if !handset && d.step == 0 {
                                ui.label(
                                    RichText::new("Use phone controls on this screen.")
                                        .color(c.muted()),
                                );
                            }
                            d.phone_list(ui, c);
                        } else if d.step == 1 {
                            d.list(ui, c);
                        } else {
                            ui.add_space(8.);
                            if d.open_sky {
                                ui.label(RichText::new("Open sky").size(18.).color(c.text));
                                ui.label("Use the tabs below the map for playback, products, station, scale, views and tools.");
                                return;
                            }
                            ui.label(RichText::new("Desktop radar").size(18.).color(c.text));
                            ui.label("Change station, product, source and tilt in the top left. Read the color scale on the right and control playback below the map.");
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
        self.finish_setup(ctx, &mut d, choice, apply, cancel);
        if self.tour.open {
            self.setup = Some(d);
        }
    }

    fn finish_setup(
        &mut self,
        ctx: &egui::Context,
        d: &mut Setup,
        choice: Option<(String, [f64; 2])>,
        mut apply: bool,
        cancel: bool,
    ) {
        let allow_mobile = self.supports_phone_layouts();
        let handset = allow_mobile && Self::handset_screen(ctx);
        let phone = handset || d.mobile;
        let choice_made = choice.is_some();
        if let Some((name, [lon, lat])) = choice {
            if let Some(site) = crate::geo::nearest_nexrad_site_id(lon, lat) {
                self.open_lean_radar(ctx);
                self.goto_view(&site, lon, lat, 9., None);
                self.views[0].moment = Moment::Reflectivity;
                self.views[0].camera_motion.cancel();
                self.views[0].recenter_on_ready = false;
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
                // On first use, accepting the linked station also counts as a location
                // choice. Later "Keep current location" must preserve a manual pause.
                let start_station = choice_made || !self.settings.setup_done;
                let reset = self.phone_active != phone || start_station;
                self.settings.setup_done = true;
                self.settings.radar_lesson.clear();
                if !handset && allow_mobile {
                    // A local dock must not turn into a global preference on setup save.
                    let slot = &mut self.settings.touch_layout.slots[Self::touch_slot(ctx)];
                    if !phone {
                        slot.dock = false;
                    }
                    self.settings.phone_on_desktop = phone && !slot.dock;
                }
                if phone {
                    if reset || self.settings.phone_layout != d.phone_layout {
                        self.apply_phone_layout(ctx, d.phone_layout);
                    }
                } else if reset {
                    self.apply_layout(ctx);
                }
                if d.theme_chosen || self.settings.colorway != d.theme {
                    self.set_workspace_theme(d.theme);
                }
                let view = &mut self.views[self.active];
                if start_station
                    && view.show_radar
                    && view.site.is_some()
                    && view.timeline.following
                {
                    // Commit Play once, after the layout has restored its panes.
                    // Pause during buffering must cancel the request for good.
                    self.autoplay_pending = false;
                    view.timeline.start_live_loop();
                }
                self.settings_checked = None;
                self.request_settings_save();
            }
        }
    }
}
