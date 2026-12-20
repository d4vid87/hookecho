//! First-use radar tour. Exercises run independently of the map underneath.
//! A replay follows the controls of the current view, including on phones.
use super::{bolt, example::Lesson, Signals, Tour, TourAnchors};
use crate::{theme::glacier, ui::a11y::record_target};
use egui::{
    pos2, vec2, Align, Align2, Button, Color32 as C, Frame, Key, Label, Modal, Rect, RichText,
    Sense, Stroke, StrokeKind, Ui,
};
use egui_phosphor::regular as ph;

const WHITE: C = C::from_rgb(244, 249, 255);
const TEXT: C = C::from_rgb(207, 223, 241);
const GOLD: C = C::from_rgb(255, 219, 102);
const PANEL: C = C::from_rgb(14, 27, 45);
const BLUE: C = C::from_rgb(145, 204, 255);
const MINT: C = C::from_rgb(105, 235, 207);
const HELLO: &str = "Welcome to HookEcho";
const INTRO: &str = "I’m Bolt. Let’s track a real storm over Moore, Oklahoma. You’ll read the radar, check a warning and make the map yours.";

pub(super) struct Stop {
    lesson: Lesson,
    title: &'static str,
    tool: &'static str,
    tip: &'static str,
    icon: &'static str,
    target: fn(&TourAnchors) -> Option<Rect>,
}

impl Stop {
    pub(super) fn key(&self) -> &'static str {
        match self.lesson {
            Lesson::Loop => "loop", Lesson::Alerts => "alerts", Lesson::Places => "places",
            Lesson::Products => "products", Lesson::Layers => "layers", Lesson::Forecast => "forecast",
            Lesson::Analysis => "analysis", Lesson::Colors => "colors",
        }
    }
}

pub(super) const STOPS: [Stop; 8] = [
    Stop {
        lesson: Lesson::Loop, tool: "Playback", title: "Which way is it moving?",
        tip: "In Radar, tap Play to loop recent scans. Open Controls to change the speed or number of frames.",
        icon: ph::PLAY_CIRCLE, target: |a| a.timeline.or(a.radar),
    },
    Stop {
        lesson: Lesson::Alerts, tool: "Warnings", title: "Is Moore in the warning?",
        tip: "A tornado warning calls for immediate shelter. Tap any warning outline on your map to read the bulletin.",
        icon: ph::BELL, target: |a| a.alerts,
    },
    Stop {
        lesson: Lesson::Places, tool: "Places", title: "How far from home?",
        tip: "Open Places, search your address and choose Home. Set the radius, then tap Save place.",
        icon: ph::MAP_PIN, target: |a| a.places,
    },
    Stop {
        lesson: Lesson::Products, tool: "Radar", title: "What do the colors mean?",
        tip: "In Radar, switch between Rain and Velocity. For a wider picture, tap MRMS to combine radar stations.",
        icon: ph::CLOUD_RAIN, target: |a| a.product.or(a.radar),
    },
    Stop {
        lesson: Lesson::Layers, tool: "Layers", title: "How windy is it nearby?",
        tip: "Open Layers and turn on Surface obs. Tap a station for wind and temperature at ground level.",
        icon: ph::STACK, target: |a| a.layers,
    },
    Stop {
        lesson: Lesson::Forecast, tool: "Forecast tools", title: "When might the rain ease?",
        tip: "In Forecast tools, choose a place or the map center. Tap Local forecast → Hourly.",
        icon: ph::CLOUD_SUN, target: |a| a.forecast,
    },
    Stop {
        lesson: Lesson::Analysis, tool: "Analysis", title: "What’s over my town?",
        tip: "Choose Analysis → Pin readings, then tap the map. Compare all four views at the same location.",
        icon: ph::SQUARES_FOUR, target: |a| a.views,
    },
    Stop {
        lesson: Lesson::Colors, tool: "Map & colors", title: "Which colors suit you?",
        tip: "In Map & colors → Rain, tap a palette and choose Done. Find me again in Controls → Replay radar tour.",
        icon: ph::PALETTE, target: |a| a.colors,
    },
];

// The web client draws into a single canvas. Announce each stop once, and
// keep the browser's install banner clear of the tour buttons.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function announce(message) {
    const status = document.getElementById('radar-tour');
    if (status) status.textContent = message;
    return matchMedia('(prefers-reduced-motion: reduce)').matches;
}
")]
extern "C" {
    pub(super) fn announce(message: &str) -> bool;
}

#[derive(Clone, Copy)]
enum Action {
    Next,
    Back,
    Skip,
    Places,
    Map,
}

impl Tour {
    pub fn show(&mut self, ctx: &egui::Context, a: &TourAnchors, _sig: Signals, _accent: C) {
        if !self.open {
            return;
        }
        let stop = self.step.checked_sub(1).map(|i| &STOPS[i]);
        let screen = ctx.content_rect();
        let mut target = stop
            .and_then(|s| (s.target)(a))
            .map(|r| r.expand(3.).intersect(screen))
            .filter(|r| r.is_positive());
        let (index,total) = if self.step <= 2 { (self.step,2) } else { (self.step-2,6) };
        let progress = format!("Radar tour {index} of {total}");
        #[cfg(target_arch = "wasm32")]
        {
            let key = (self.step, self.practice.selection());
            if self.announced != Some(key) {
                let message = match stop {
                    Some(s) => format!("{progress}. {}. {} {} {}",s.tool, s.title,self.practice.insight(s.lesson), s.tip),
                    None => format!("{HELLO}. {INTRO} Two quick lessons plus optional practice. Your settings won’t change. Press right arrow to start or Escape to skip."),
                };
                self.reduce_motion = announce(&message);
                self.announced = Some(key);
            }
        }
        let t = if self.reduce_motion || crate::ui::motion::reduced() {
            0.
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
            ctx.input(|i| i.time as f32)
        };
        let mut action = ctx.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            if pressed(Key::Escape)
                || pressed(Key::BrowserBack)
                || crate::platform::take_back_pressed()
            {
                Some(Action::Skip)
            } else if pressed(Key::ArrowLeft) {
                Some(Action::Back)
            } else if pressed(Key::ArrowRight) {
                Some(Action::Next)
            } else {
                None
            }
        });
        crate::platform::set_back_consumed(true);

        // Hold navigation still while stepping. If the chrome leaves too
        // little room for the exercise, favor the exercise over the spotlight.
        let mut available = screen.shrink(10.);
        let landscape = screen.height() < 480. && screen.width() >= 550.;
        let width = available
            .width()
            .clamp(180., if landscape { 710. } else { 524. });
        if stop.is_some() {
            let mut common = available;
            for r in STOPS.iter().filter_map(|s| (s.target)(a)) {
                if r.center().y < screen.center().y {
                    common.min.y = common.min.y.max(r.bottom() + 29.);
                } else {
                    common.max.y = common.max.y.min(r.top() - 29.);
                }
            }
            if common.height() >= 500. {
                available = common;
            } else {
                target = None;
            }
        }
        let compact = available.height() < 550.;
        let margin = if width < 400. || compact { 14 } else { 22 };
        let vertical = if compact { 8 } else { 16 };
        let id = egui::Id::new("radar_tour");
        let area = Modal::default_area(id)
            .anchor(Align2::CENTER_CENTER, available.center() - screen.center());
        Modal::new(id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(C::TRANSPARENT)
            .show(ctx, |ui| {
                spotlight(ui, target, t);
                Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1., glacier::EDGE))
                    .corner_radius(20)
                    .inner_margin(egui::Margin::symmetric(margin, vertical))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 32,
                        spread: 0,
                        color: C::from_black_alpha(95),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 2. * f32::from(margin) - 2.);
                        glacier::apply(ui);
                        ui.spacing_mut().item_spacing = vec2(8., 0.);
                        let h = available.height() - 2. * f32::from(vertical) - 2.;
                        let pad = if compact { 6. } else { 14. };
                        if let Some(stop) = stop {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().interact_size.y = 46.;
                                ui.label(RichText::new(stop.icon).size(20.).color(MINT));
                                let caption = ui.label(
                                    RichText::new(format!(
                                        "{}   ·   {} / {}",
                                        stop.tool,
                                        index, total
                                    ))
                                    .size(14.)
                                    .color(MINT)
                                    .strong(),
                                );
                                record_target(&caption, &progress);
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    if button(ui, "Save & exit", 94., ButtonStyle::Quiet) {
                                        action = Some(Action::Skip);
                                    }
                                });
                            });
                            let (line, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 4.),
                                Sense::hover(),
                            );
                            let pitch = (line.width() + 5.) / total as f32;
                            for i in 0..total {
                                let r = Rect::from_min_size(
                                    line.min + vec2(pitch * i as f32, 0.),
                                    vec2(pitch - 5., 4.),
                                );
                                let color = if i + 1 == index {
                                    GOLD
                                } else if i < index {
                                    BLUE
                                } else {
                                    glacier::TINT
                                };
                                ui.painter().rect_filled(r, 2, color);
                            }
                            ui.add_space(pad);
                            let desired = if landscape {
                                226.
                            } else if width < 400. {
                                424.
                            } else {
                                445.
                            };
                            scroll(ui, self.step, (h - 96. - 2. * pad).min(desired), |ui| {
                                if landscape {
                                    ui.columns(2, |cols| {
                                        self.practice.show(&mut cols[0], stop.lesson);
                                        let right = &mut cols[1];
                                        title(right, stop, &mut self.practice.bolt, t, true);
                                        lesson(
                                            right,
                                            &self.practice.insight(stop.lesson),
                                            stop,
                                            true,
                                        );
                                    });
                                } else {
                                    title(ui, stop, &mut self.practice.bolt, t, compact);
                                    self.practice.show(ui, stop.lesson);
                                    lesson(ui, &self.practice.insight(stop.lesson), stop, compact);
                                }
                                if self.step == 2 && self.practice.read && button(ui, "Set my warning radius", ui.available_width(), ButtonStyle::Quiet) {
                                    action = Some(Action::Places);
                                }
                            });
                            ui.add_space(pad);
                            ui.horizontal(|ui| {
                                let w = ui.available_width();
                                if self.step == 2 && self.practice.read {
                                    if button(ui, "More lessons", (w-8.)*0.46, ButtonStyle::Secondary) {
                                        action = Some(Action::Next);
                                    }
                                    if button(ui, "Go to my map", (w-8.)*0.54, ButtonStyle::Primary) {
                                        action = Some(Action::Map);
                                    }
                                    return;
                                }
                                let back = (w * 0.34).min(116.);
                                if button(ui, "Back", back, ButtonStyle::Secondary) {
                                    action = Some(Action::Back);
                                }
                                let next = if self.step == STOPS.len() {
                                    "Finish"
                                } else {
                                    "Next"
                                };
                                let ready = match self.step { 1 => self.practice.advanced, 2 => self.practice.read, _ => true };
                                if ui.add_enabled_ui(ready, |ui| button(ui, next, w - back - 8., ButtonStyle::Primary)).inner {
                                    action = Some(Action::Next);
                                }
                            });
                        } else {
                            let welcome = |ui: &mut Ui| {
                                ui.label(
                                    RichText::new("2 QUICK LESSONS  ·  6 OPTIONAL")
                                        .extra_letter_spacing(1.3)
                                        .size(12.)
                                        .strong()
                                        .color(MINT),
                                );
                                ui.add_space(6.);
                                ui.label(
                                    RichText::new(HELLO)
                                        .size(if width < 370. || compact { 22. } else { 28. })
                                        .strong()
                                        .color(WHITE),
                                );
                                ui.add_space(10.);
                                ui.label(RichText::new(INTRO).size(16.).color(TEXT));
                                ui.add_space(10.);
                                ui.label(
                                    RichText::new("Practice won’t change your map or settings.")
                                        .size(14.)
                                        .color(BLUE),
                                );
                            };
                            // Keep both actions reachable at large UI scales and in narrow windows.
                            let stack = ui.available_width() < 240.;
                            let actions_height = if stack { 154. } else { 102. };
                            egui::ScrollArea::vertical()
                                .id_salt("welcome")
                                .max_height((h - actions_height - pad).max(38.))
                                .show(ui, |ui| {
                                    if landscape {
                                        ui.columns(2, |cols| {
                                            self.practice.hero(&mut cols[0], t);
                                            welcome(&mut cols[1]);
                                        });
                                    } else {
                                        self.practice.hero(ui, t);
                                        ui.add_space(if compact { 12. } else { 20. });
                                        welcome(ui);
                                    }
                                    if self.practice.link_error {
                                        ui.label(
                                            RichText::new(crate::ui::about_window::REPO)
                                                .color(GOLD),
                                        );
                                    }
                                });
                            ui.add_space(pad);
                            if button(ui, "Start tour", ui.available_width(), ButtonStyle::Primary) {
                                action = Some(Action::Next);
                            }
                            ui.add_space(10.);
                            let star = |ui: &mut Ui| {
                                let width = ui.available_width().min(220.);
                                if button(ui, "Star on GitHub", width, ButtonStyle::Star) {
                                    self.practice.link_error =
                                        crate::platform::open_url(crate::ui::about_window::REPO)
                                            .is_err();
                                }
                            };
                            if stack {
                                ui.vertical_centered(star);
                                ui.add_space(6.);
                                if button(ui, "Skip tour", ui.available_width(), ButtonStyle::Quiet) {
                                    action = Some(Action::Skip);
                                }
                            } else {
                                ui.horizontal(|ui| {
                                    if button(ui, "Skip tour", 82., ButtonStyle::Quiet) {
                                        action = Some(Action::Skip);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), star);
                                });
                            }
                        }
                    });
            });
        let complete = match self.step { 1 => self.practice.advanced, 2 => self.practice.read, _ => false };
        if self.step > 0 {
            self.checkpoint = STOPS[self.step - 1 + usize::from(complete)].key().into();
        }
        if let Some(action) = action {
            if matches!(action, Action::Next) && matches!(self.step, 1 | 2) && !complete { return; }
            self.practice.reset();
            match action {
                Action::Next => {
                    self.next();
                    self.checkpoint = STOPS.get(self.step-1).map_or("", Stop::key).into();
                }
                Action::Map | Action::Places => {
                    self.open_places = matches!(action, Action::Places);
                    self.dismiss();
                }
                Action::Back => self.back(),
                Action::Skip => self.dismiss(),
            }
            ctx.request_repaint();
        }
    }
}

fn scroll(ui: &mut Ui, step: usize, height: f32, body: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(step)
        .auto_shrink([false, false])
        .min_scrolled_height(32.)
        .max_height(height.max(32.))
        .show(ui, body);
}

fn title(ui: &mut Ui, stop: &Stop, bolt: &mut bolt::Professor, t: f32, compact: bool) {
    let narrow = ui.available_width() < 370.;
    ui.horizontal(|ui| {
        let size = if compact || narrow { 38. } else { 50. };
        let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        bolt.draw(ui.painter(), r.center(), size, t);
        ui.add(
            Label::new(
                RichText::new(stop.title)
                    .size(if narrow { 18. } else { 22. })
                    .color(WHITE)
                    .strong(),
            )
            .wrap(),
        );
    });
    ui.add_space(if compact { 5. } else { 10. });
}

fn lesson(ui: &mut Ui, insight: &str, stop: &Stop, compact: bool) {
    let pad = if compact { 8. } else { 14. };
    ui.add_space(pad);
    ui.add(
        Label::new(
            RichText::new(insight)
                .size(if compact { 15. } else { 16. })
                .color(WHITE),
        )
        .wrap()
        .halign(egui::Align::Min),
    );
    ui.add_space(pad);
    Frame::new()
        .fill(glacier::TINT)
        .corner_radius(10)
        .inner_margin(if compact { 8 } else { 12 })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(stop.icon).size(19.).color(BLUE));
                ui.add(Label::new(RichText::new(stop.tip).color(TEXT).size(14.)).wrap());
            });
        });
}

enum ButtonStyle {
    Primary,
    Secondary,
    Quiet,
    Star,
}

fn button(ui: &mut Ui, name: &str, width: f32, style: ButtonStyle) -> bool {
    let label = match style {
        ButtonStyle::Primary => RichText::new(format!("{}   {}", name, ph::ARROW_RIGHT))
            .size(16.)
            .color(glacier::ON_ACCENT),
        ButtonStyle::Star => {
            let text = if width >= 176. {
                format!("{}  {}  {}", ph::STAR, name, ph::ARROW_SQUARE_OUT)
            } else if width >= 140. {
                format!("{}  {}", ph::STAR, name)
            } else {
                name.to_owned()
            };
            RichText::new(text)
                .size(if width < 160. { 14. } else { 16. })
                .color(glacier::ON_ACCENT)
        }
        ButtonStyle::Secondary => RichText::new(name).size(16.).color(TEXT),
        ButtonStyle::Quiet => RichText::new(name).size(14.).color(TEXT),
    };
    let button = Button::new(label.strong()).corner_radius(10).min_size(vec2(width, 46.));
    let button = match style {
        ButtonStyle::Primary => button.fill(glacier::ACCENT).stroke(Stroke::NONE),
        ButtonStyle::Star => button.fill(GOLD).stroke(Stroke::NONE),
        ButtonStyle::Quiet => button.frame(false),
        ButtonStyle::Secondary => button
            .fill(glacier::TINT)
            .stroke(Stroke::new(1., glacier::EDGE)),
    };
    let response = ui.add_sized(vec2(width, 46.), button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    if response.has_focus() || response.hovered() {
        ui.painter().rect_stroke(
            response.rect,
            10,
            Stroke::new(1.5, WHITE),
            StrokeKind::Inside,
        );
    }
    record_target(&response, name);
    response.clicked()
}

fn spotlight(ui: &Ui, target: Option<Rect>, t: f32) {
    let screen = ui.ctx().viewport_rect();
    let p = ui.ctx().layer_painter(ui.layer_id());
    let dim = C::from_rgba_unmultiplied(1, 8, 19, 164);
    let Some(r) = target else {
        p.rect_filled(screen, 0, dim);
        return;
    };
    for band in [
        Rect::from_min_max(screen.min, pos2(screen.right(), r.top())),
        Rect::from_min_max(pos2(screen.left(), r.bottom()), screen.max),
        Rect::from_min_max(pos2(screen.left(), r.top()), r.left_bottom()),
        Rect::from_min_max(r.right_top(), pos2(screen.right(), r.bottom())),
    ] {
        if band.is_positive() {
            p.rect_filled(band, 0, dim);
        }
    }
    p.rect_stroke(
        r,
        10,
        Stroke::new(7., C::from_rgba_unmultiplied(255, 213, 86, 44)),
        StrokeKind::Outside,
    );
    p.rect_stroke(r, 10, Stroke::new(2., GOLD), StrokeKind::Outside);
    let (edge, sign) = if r.center().y > screen.center().y {
        (r.center_top(), -1.)
    } else {
        (r.center_bottom(), 1.)
    };
    let point = edge + vec2(0., sign * (9. + 2. * (t * 3.).sin()));
    p.add(egui::Shape::convex_polygon(
        vec![
            point,
            point + vec2(-8., sign * 9.),
            point + vec2(8., sign * 9.),
        ],
        GOLD,
        Stroke::new(1., GOLD),
    ));
}
