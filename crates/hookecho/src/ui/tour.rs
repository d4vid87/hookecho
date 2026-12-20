//! The default radar tour and the optional guide for the full analyst viewer.
//! Both follow the controls drawn in the current frame, including on narrow maps.

#[cfg(feature = "lightweight-viewer")]
mod radar;
#[cfg(feature = "lightweight-viewer")]
mod bolt;
#[cfg(feature = "lightweight-viewer")]
mod example;

use wxdata::level2::Moment;

#[cfg(not(feature = "lightweight-viewer"))]
use crate::ui::style;

/// Where the chrome actually drew the controls the tour points at, this frame.
///
/// Cleared before chrome runs and re-registered by the draw sites, desktop and mobile alike; a
/// stop whose anchor is `None` (hidden chrome, obs mode, a collapsed sheet) still shows its card,
/// centered and without a hole.
#[derive(Default, Clone, Copy)]
pub struct TourAnchors {
    pub timeline: Option<egui::Rect>,
    pub product: Option<egui::Rect>,
    pub menu: Option<egui::Rect>,
    pub alerts: Option<egui::Rect>,
    pub places: Option<egui::Rect>,
    pub layers: Option<egui::Rect>,
    pub colors: Option<egui::Rect>,
    pub forecast: Option<egui::Rect>,
    pub views: Option<egui::Rect>,
    pub radar: Option<egui::Rect>,
}

/// The live product state used to make the guide copy specific to the current view.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Signals {
    pub moment: Moment,
    pub srv: bool,
    pub playhead: usize,
    pub following: bool,
}

#[cfg(feature = "lightweight-viewer")]
const STEP_COUNT: usize = radar::STOPS.len() + 1; // Include the welcome card.
#[cfg(not(feature = "lightweight-viewer"))]
const STEP_COUNT: usize = TITLES.len();

#[cfg(not(feature = "lightweight-viewer"))]
const TITLES: [&str; 4] = [
    "Time travel",
    "The products",
    "Find your tools",
    "Radar or Analyst",
]; // len = the "(n/4)" denominator

#[derive(Default)]
pub struct Tour {
    pub open: bool,
    step: usize,
    pub(crate) checkpoint: String,
    pub(crate) open_places: bool,
    #[cfg(feature = "lightweight-viewer")]
    reduce_motion: bool,
    #[cfg(feature = "lightweight-viewer")]
    practice: example::Practice,
    #[cfg(all(feature = "lightweight-viewer", target_arch = "wasm32"))]
    announced: Option<(usize, usize)>,
}

impl Tour {
    /// Start (or restart) at the first stop.
    pub fn start(&mut self) {
        self.open = true;
        self.step = 0;
        self.open_places = false;
        self.checkpoint.clear();
        #[cfg(feature = "lightweight-viewer")]
        { self.practice = example::Practice::default(); }
    }

    pub(crate) fn resume(&mut self, checkpoint: &str) {
        self.start();
        #[cfg(feature = "lightweight-viewer")]
        if let Some(idx) = radar::STOPS.iter().position(|s| s.key() == checkpoint) {
            self.step = idx + 1;
            self.checkpoint = checkpoint.into();
        }
        let _ = checkpoint;
    }

    fn next(&mut self) {
        self.step += 1;
        if self.step >= STEP_COUNT {
            self.dismiss();
        }
    }

    pub fn dismiss(&mut self) {
        self.open = false;
        #[cfg(all(feature = "lightweight-viewer", target_arch = "wasm32"))]
        if self.announced.take().is_some() {
            radar::announce("");
        }
        #[cfg(feature = "lightweight-viewer")]
        {
            self.practice = example::Practice::default();
            crate::platform::set_back_consumed(false);
        }
    }

    fn back(&mut self) {
        self.step = self.step.saturating_sub(1);
    }

    /// The guide no longer moves app chrome underneath itself.
    pub fn wants_sheet(&self) -> bool {
        false
    }

    /// Keep the desktop panel stable while the centered guide is open.
    pub fn wants_panel(&self) -> bool {
        false
    }

    #[cfg(not(feature = "lightweight-viewer"))]
    fn body(&self, sig: Signals, phone: bool) -> String {
        match self.step {
            0 => if phone {
                "Drag the scrubber to walk back through the storm, or tap Return to live to snap to the \
                 newest scan. Every overlay — warnings, reports, lightning — follows you back in \
                 time."
            } else {
                "Drag the scrubber along the bottom to walk back through the storm, or click Return to live \
                 to snap to the newest scan. Every overlay — warnings, reports, lightning — \
                 follows you back in time."
            }
            .to_string(),
            1 => {
                let p = crate::products::info(sig.moment);
                let how = if phone {
                    "Tap another product chip"
                } else {
                    "Pick another product, or press its number key"
                };
                format!(
                    "You're looking at {}: {}.\n\n{} — the tilt row beside them is how high above \
                     the ground the beam is aimed.",
                    p.name, p.blurb, how
                )
            }
            2 => if phone {
                "The bottom bar opens Radar, Layers, Alerts, and Tools. Tap the search icon above \
                 the map to find places, sites, products, and tools. Tap a section again to close it."
            } else {
                "Open the menu for Radar, Layers, Alerts, and Tools. Press Ctrl+S to search \
                 products, tools, and places. Settings is always in the top bar; Escape closes \
                 the menu."
            }.to_string(),
            _ => if phone {
                "Open Analyst from More. Its pane tabs show one map at a time; More holds presets, \
                 linking, and Inspector. Tap Back to Radar to restore your original view."
            } else {
                "Radar keeps one clear map. Switch to Analyst in the top bar for linked panes, \
                 presets, and the Inspector. Switch back to restore your radar view."
            }.to_string(),
        }
    }

    #[cfg(not(feature = "lightweight-viewer"))]
    /// Draw a readable guide and outline its target without obscuring the map.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        anchors: &TourAnchors,
        sig: Signals,
        accent: egui::Color32,
    ) {
        if !self.open {
            return;
        }
        let step = self.step.min(TITLES.len() - 1);
        let screen = ctx.viewport_rect();
        let target = match step {
            0 => anchors.timeline,
            1 => anchors.product,
            2 | 3 => anchors.menu,
            _ => None,
        };
        if let Some(rect) = target {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("tour_highlight"),
            ));
            painter.rect_stroke(
                rect.expand(4.0),
                style::RADIUS_SM,
                egui::Stroke::new(2.0, accent),
                egui::StrokeKind::Outside,
            );
        }

        let card_w = 420.0_f32.min(screen.width() - 32.0);
        let body = self.body(sig, ctx.content_rect().size().min_elem() < 600.0);
        let mut act = 0_i8;
        let window = egui::Window::new("60-second guide")
            .id(egui::Id::new("tour_card"))
            .frame(style::window(ctx).fill(ctx.style_of(ctx.theme()).visuals.window_fill))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO);
        crate::ui::phone_surface(ctx, window).show(ctx, |ui| {
            ui.set_width(card_w);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("60-second guide")
                        .size(style::FONT_TITLE)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized([44.0, 44.0], egui::Button::new("×"))
                        .on_hover_text("Close guide")
                        .clicked()
                    {
                        act = -2;
                    }
                });
            });
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(TITLES[step])
                    .size(style::FONT_LG)
                    .strong()
                    .color(accent),
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new(body).size(style::FONT_BASE));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 72.0).max(0.0) / 2.0);
                for i in 0..TITLES.len() {
                    ui.label(
                        egui::RichText::new(if i == step { "●" } else { "○" }).color(
                            if i == step {
                                accent
                            } else {
                                ui.visuals().weak_text_color()
                            },
                        ),
                    );
                }
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if step > 0
                    && ui
                        .add_sized([88.0, 44.0], egui::Button::new("Back"))
                        .clicked()
                {
                    act = -1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let last = step + 1 == TITLES.len();
                    if ui
                        .add_sized(
                            [112.0, 44.0],
                            egui::Button::new(if last { "Done" } else { "Next" }).fill(accent),
                        )
                        .clicked()
                    {
                        act = 1;
                    }
                });
            });
        });
        match act {
            1 => self.next(),
            -1 => self.back(),
            -2 => self.open = false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_navigation_is_bounded() {
        let mut t = Tour::default();
        t.start();
        t.back();
        assert_eq!(t.step, 0);
        t.next();
        t.back();
        assert_eq!(t.step, 0);
        for _ in 0..STEP_COUNT {
            t.next();
        }
        assert!(!t.open);
    }

    #[test]
    fn start_resets_a_finished_tour() {
        let mut t = Tour::default();
        t.start();
        t.step = 3;
        t.start();
        assert!(t.open && t.step == 0);
    }
}
