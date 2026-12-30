//! Labeled map tools. Animate the artwork, keeping the touch targets stationary.
use super::*;
use crate::theme::glacier;
use egui::{Align2, Button, FontId, Sense, Stroke, StrokeKind};

const GAP: f32 = m3::SP_1;
const HIT: f32 = glacier::TARGET;

pub(in crate::app) struct Choice {
    pub(in crate::app) name: &'static str,
    label: &'static str,
    pub(in crate::app) icon: &'static str,
    pub(in crate::app) hint: &'static str,
    tool: MapTool,
    shape: Shape,
}

pub(in crate::app) const CHOICES: [Choice; 6] = [
    Choice {
        name: "Pen",
        label: "Pen",
        icon: ph::PENCIL_SIMPLE,
        hint: "Draw a freehand line",
        tool: MapTool::Draw,
        shape: Shape::Pen,
    },
    Choice {
        name: "Circle",
        label: "Circle",
        icon: ph::CIRCLE,
        hint: "Mark an area from the center out",
        tool: MapTool::Draw,
        shape: Shape::Circle,
    },
    Choice {
        name: "Arrow",
        label: "Arrow",
        icon: ph::ARROW_UP_RIGHT,
        hint: "Point to a feature on the map",
        tool: MapTool::Draw,
        shape: Shape::Arrow,
    },
    Choice {
        name: "Measure",
        label: "Measure",
        icon: ph::RULER,
        hint: "Find the distance and direction between two points",
        tool: MapTool::Measure,
        shape: Shape::Pen,
    },
    Choice {
        name: "Storm track",
        label: "Track",
        icon: ph::PATH,
        hint: "Project storm motion from two points you choose",
        tool: MapTool::StormTrack,
        shape: Shape::Pen,
    },
    Choice {
        name: "Identify",
        label: "Identify",
        icon: ph::CROSSHAIR,
        hint: "Find coordinates and nearby map features",
        tool: MapTool::Interrogate,
        shape: Shape::Pen,
    },
];

impl Choice {
    fn button(&self, ui: &Ui, rect: Rect, selected: bool, progress: f32) -> bool {
        let id = ui.id().with(self.name);
        let response = ui
            .interact(rect, id, Sense::click())
            .named_toggle_hint(self.name, selected, self.hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hover = motion::rise(
            ui.ctx(),
            id.with("hover"),
            response.hovered() || response.has_focus(),
            m3::DUR_SHORT,
            motion::ease_out_cubic,
        );
        let on = motion::rise(
            ui.ctx(),
            id.with("selected"),
            selected,
            m3::DUR_MED,
            motion::ease_out_cubic,
        );
        let tint = match self.tool {
            MapTool::Measure => fs::GOLD,
            _ => fs::ACCENT,
        };
        let p = ui.painter();
        let raised = motion::ease_out_back(progress);
        let bg = fs::PANEL
            .lerp_to_gamma(glacier::SELECTED, hover * 0.46)
            .lerp_to_gamma(tint, on);
        p.rect_filled(rect, 9, bg);
        let edge = fs::EDGE.lerp_to_gamma(tint, hover.max(on));
        p.rect_stroke(rect, 9, Stroke::new(1., edge), StrokeKind::Inside);
        if response.has_focus() {
            p.rect_stroke(
                rect.expand(1.),
                10,
                Stroke::new(1.5, fs::INK),
                StrokeKind::Outside,
            );
        }
        let ink = tint.lerp_to_gamma(glacier::ON_ACCENT, on);
        let dy = (1. - raised) * 8. - hover * 1.5 + f32::from(response.is_pointer_button_down_on());
        p.text(
            rect.center_top() + vec2(0., 18. + dy),
            Align2::CENTER_CENTER,
            self.icon,
            FontId::proportional(15. + 6. * raised + 1.5 * hover),
            ink,
        );
        p.text(
            rect.center_bottom() - vec2(0., 13.),
            Align2::CENTER_CENTER,
            self.label,
            FontId::proportional(12.5),
            fs::INK.lerp_to_gamma(glacier::ON_ACCENT, on),
        );
        response.clicked()
    }
}

impl HookEchoApp {
    pub(in crate::app) fn map_choice_selected(&self, choice: &Choice) -> bool {
        match choice.tool {
            MapTool::Interrogate => self.map_tools.identifying(),
            MapTool::Draw => self.tool == MapTool::Draw && self.map_tools.shape == choice.shape,
            _ => self.tool == choice.tool,
        }
    }
    pub(in crate::app) fn choose_map_tool(&mut self, choice: &Choice) {
        let selected = self.map_choice_selected(choice);
        self.finish_map_tools();
        if !selected && choice.tool == MapTool::Interrogate {
            self.start_identifying();
        } else {
            self.map_tools.open = true;
            if !selected {
                self.tool = choice.tool;
                self.map_tools.shape = choice.shape;
            }
        }
    }

    pub(super) fn map_tool_palette(&mut self, ui: &mut Ui, arrival: f32) {
        ui.spacing_mut().item_spacing = vec2(GAP, glacier::GAP);
        ui.spacing_mut().button_padding.x = 3.;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = HIT;
            self.palette_header(ui);
        });
        let cols = if ui.available_width() < 344. { 3 } else { 6 };
        for row in CHOICES.chunks(cols) {
            let (_, strip) = ui.allocate_space(vec2(ui.available_width(), 54.));
            let step = (strip.width() + GAP) / cols as f32;
            for (i, choice) in row.iter().enumerate() {
                let at = strip.min + vec2(step * i as f32, 0.);
                let rect = Rect::from_min_size(at, vec2(step - GAP, strip.height()));
                let selected = self.map_choice_selected(choice);
                let progress = (arrival - i as f32 * 0.07) / 0.65;
                if choice.button(ui, rect, selected, progress) {
                    self.choose_map_tool(choice);
                }
            }
        }
        #[cfg(all(feature = "storm-volume", target_arch = "wasm32"))]
        if self.views.len() == 1
            && self.views[self.active]
                .site
                .as_deref()
                .is_some_and(wxdata::sites::is_nexrad)
            && self.volume_object().is_some()
            && crate::storm_volume::available()
            && !self.lean_national_active()
            && ui
                .add_sized(
                    [ui.available_width(), 36.],
                    Button::new((ph::CUBE, "Draw 3D area")),
                )
                .named("Draw 3D area")
                .clicked()
        {
            self.finish_map_tools();
            self.tool = MapTool::BoxZoom;
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("draw_volume"), true));
            return;
        }
        if self.views[self.active].moment == Moment::Velocity && self.velocity_pin_menu(ui) {
            self.finish_map_tools();
            return;
        }
        if self.map_tools.identifying() {
            self.identify_readout(ui);
            return;
        }
        match self.tool {
            MapTool::Draw => {
                self.ink_controls(ui);
                fs::caption(
                    ui,
                    match self.map_tools.shape {
                        Shape::Pen => "Drag to draw. Select Pen again to pan.",
                        Shape::Circle => "Drag from the center to the edge of the circle.",
                        Shape::Arrow => "Drag from the tail to the tip of the arrow.",
                    },
                );
            }
            MapTool::Measure => match self.measure.as_slice() {
                [a, b] => {
                    let (km, bearing) = great_circle(*a, *b);
                    ui.label(
                        RichText::new(format!(
                            "{:.1} mi  ·  {km:.1} km  ·  {bearing:.0}° {}",
                            km / crate::geo::KM_PER_MILE,
                            crate::geo::compass(bearing as f32)
                        ))
                        .strong()
                        .color(fs::GOLD),
                    );
                }
                [_] => fs::caption(
                    ui,
                    "2 of 2   ·   Tap the end point for distance and direction.",
                ),
                _ => fs::caption(ui, "1 of 2   ·   Tap the starting point on the map."),
            },
            MapTool::StormTrack => {
                let track = &mut self.manual_storm_track;
                ui.horizontal(|ui| {
                    let wide = ui.available_width() >= 320.;
                    ui.label(if wide { "Project ahead" } else { "Time" });
                    let w = ((ui.available_width() - GAP * 2.) / 3.).floor();
                    for min in [30, 60, 90] {
                        let label = format!("{min} min");
                        let selected = track.horizon_min == min;
                        if ui
                            .add_sized(
                                [w, HIT],
                                Button::new(&label).selected(selected).corner_radius(8),
                            )
                            .named_toggle(&label, selected)
                            .clicked()
                        {
                            track.horizon_min = min;
                        }
                    }
                });
                if track.endpoint_set {
                    ui.label(
                        RichText::new(format!(
                            "Your estimate  ·  {:.0} kt toward {:.0}° {}",
                            track.speed_kt,
                            track.bearing_deg,
                            crate::geo::compass(track.bearing_deg as f32)
                        ))
                        .color(fs::ACCENT)
                        .strong(),
                    );
                } else if track.origin.is_some() {
                    fs::caption(
                        ui,
                        format!(
                            "2 of 2   ·   Tap where you expect it in {} min.",
                            track.horizon_min
                        ),
                    );
                } else {
                    fs::caption(ui, "1 of 2   ·   Tap the storm’s current center.");
                }
            }
            _ => fs::caption(ui, "Choose a tool. Select it again to return to panning."),
        }
    }

    fn palette_header(&mut self, ui: &mut Ui) {
        let undo_point = self.tool == MapTool::Measure && !self.measure.is_empty();
        let track = &mut self.manual_storm_track;
        let undo_track = self.tool == MapTool::StormTrack && track.origin.is_some();
        let can_clear =
            !self.strokes.is_empty() || !self.measure.is_empty() || track.origin.is_some();
        ui.horizontal(|ui| {
            let title = if ui.available_width() < 286. {
                "Tools"
            } else {
                "Map tools"
            };
            ui.label(RichText::new(title).strong().size(19.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut action = |glyph: &str, name: &str, enabled: bool| {
                    let button = Button::new(RichText::new(glyph).size(20.).color(fs::MUTED))
                        .min_size(vec2(HIT, HIT))
                        .frame_when_inactive(false)
                        .corner_radius(9);
                    ui.add_enabled(enabled, button).named(name).clicked()
                };
                if action(ph::X, "Done drawing", true) {
                    self.finish_map_tools();
                    return;
                }
                if action(ph::TRASH, "Clear map drawings", can_clear) {
                    self.measure.clear();
                    self.manual_storm_track = Default::default();
                    if !self.strokes.is_empty() {
                        self.draw_undo.push(std::mem::take(&mut self.strokes));
                        if self.draw_undo.len() > 16 {
                            self.draw_undo.remove(0);
                        }
                    }
                    self.map_tools.fading = None;
                    self.draw_redo.clear();
                }
                if action(ph::ARROW_U_UP_RIGHT, "Redo", !self.draw_redo.is_empty()) {
                    if let Some(next) = self.draw_redo.pop() {
                        self.draw_undo
                            .push(std::mem::replace(&mut self.strokes, next));
                    }
                }
                if action(
                    ph::ARROW_U_UP_LEFT,
                    "Undo",
                    undo_point || undo_track || !self.draw_undo.is_empty(),
                ) {
                    if undo_point {
                        self.measure.pop();
                    } else if undo_track {
                        if !self.manual_storm_track.endpoint_set {
                            self.manual_storm_track.origin = None;
                        }
                        self.manual_storm_track.endpoint_set = false;
                    } else if let Some(old) = self.draw_undo.pop() {
                        self.draw_redo
                            .push(std::mem::replace(&mut self.strokes, old));
                    }
                }
            });
        });
    }

    fn ink_controls(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let narrow = ui.available_width() < 287.;
            for (col, title) in DRAW_COLORS
                .into_iter()
                .zip(["Red", "Gold", "Blue", "White"])
            {
                let selected = col == self.draw_color;
                let (rect, r) = ui.allocate_exact_size(vec2(HIT, HIT), Sense::click());
                let r = r
                    .named_toggle(title, selected)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let growth = motion::rise(
                    ui.ctx(),
                    r.id.with("swatch"),
                    selected || r.hovered() || r.has_focus(),
                    m3::DUR_SHORT,
                    motion::ease_out_back,
                );
                let p = ui.painter();
                p.circle_filled(rect.center(), 10. + 2. * growth, col);
                if selected {
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        ph::CHECK,
                        FontId::proportional(17.),
                        fs::BASE,
                    );
                }
                if growth > 0. {
                    p.circle_stroke(
                        rect.center(),
                        15.5,
                        Stroke::new(1.5, col.gamma_multiply(growth.min(1.))),
                    );
                }
                if r.clicked() {
                    self.draw_color = col;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let timed = self.map_tools.timed;
                let label = if narrow { "15s" } else { "Fade 15s" };
                if ui
                    .add(
                        Button::new((ph::TIMER, label))
                            .min_size(vec2(HIT, HIT))
                            .selected(timed)
                            .corner_radius(9),
                    )
                    .named_toggle_hint("Fade 15s", timed, "Fade drawings after 15 seconds")
                    .clicked()
                {
                    self.map_tools.timed = !timed;
                    self.map_tools.fading = None;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_shows_one_hint_without_repeating_its_label() {
        for choice in CHOICES {
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(egui::pos2(40., 40.), vec2(68., 54.));
            let frame = |time| {
                ctx.run_ui(
                    egui::RawInput {
                        events: if time == 0.1 {
                            vec![egui::Event::PointerMoved(rect.center())]
                        } else {
                            Vec::new()
                        },
                        time: Some(time),
                        ..Default::default()
                    },
                    |ui| {
                        choice.button(ui, rect, false, 1.);
                    },
                )
            };
            // Lay out the target, allow the hover delay and let the tooltip size itself.
            for t in [0., 0.1, 1., 1.1] {
                frame(t);
            }
            let output = frame(1.3);
            let text: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                text,
                [choice.icon, choice.label, choice.hint],
                "{}",
                choice.name
            );
        }
    }
}
