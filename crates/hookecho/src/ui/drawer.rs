//! One slide-over drawer, one page at a time, with a back-stack.
//!
//! Every browsable tool (settings, events, rules, verify, palettes…) used to be its own free
//! floating window: draggable, overlappable, and on a phone a full-screen surface pretending to
//! be a window. They are all the same thing — a page you open, read, and leave — so they all get
//! the same surface now. The map keeps the rest of the screen.
//!
//! The stack is titles, not pages: each tool still owns its `open` flag and still draws its own
//! body. Opening a second page hides the first without closing it, and leaving the second brings
//! it back. That is the whole router.
//!
//! ponytail: still `egui::Window` under the header, because it already does the fixed rect, the
//! scrolling body and the frame — the drawer only takes over the chrome and the ordering. If
//! pages ever need transitions of their own, that's the seam to cut at.

use crate::theme::glacier;
use crate::ui::{a11y::Named as _, forecast_style as fs};
use egui::{pos2, vec2, Rect};
use egui_phosphor::regular as ph;

/// The drawer's geometry on a desktop-sized screen. On a phone it takes the whole content rect,
/// which is Material 3's answer for the compact width class and what the old `phone_surface` did.
const X: f32 = crate::ui::m3::SP_3;
// Minimum clearance; grouped radar controls can reserve more space for this pass.
const TOP: f32 = 120.0;
const WIDTH: f32 = 380.0;
/// Room along the bottom edge for the floating scrubber.
const BOTTOM_CLEARANCE: f32 = 96.0;
const HEADER_H: f32 = glacier::TARGET + 12.;

/// Keep drawer controls below the actual navigation, including retained-scan explanations.
pub(crate) fn avoid_toolbar(ctx: &egui::Context, toolbar: Rect) {
    let pass = ctx.cumulative_pass_nr();
    // The station card and 2D/3D switch can sit at different heights.
    // Honor both in this pass, regardless of which was painted last.
    ctx.data_mut(|data| {
        let id = egui::Id::new("drawer_toolbar_bottom");
        let bottom = toolbar.bottom() + glacier::GAP;
        let limit = data.get_temp::<(u64, f32)>(id)
            .filter(|(frame, _)| *frame == pass)
            .map_or(bottom, |(_, prior)| prior.max(bottom));
        data.insert_temp(id, (pass, limit));
    });
}

/// Reserve the actual Inline bar, including any extra rows on phones.
pub(crate) fn avoid_footer(ctx: &egui::Context, toolbar: Rect) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| data.insert_temp(
        egui::Id::new("drawer_footer_top"),
        (pass, toolbar.top() - glacier::GAP),
    ));
}

/// Bottom limit for drawers and messages in this pass. The toolbar may
/// change height or disappear entirely when the view changes.
pub(crate) fn footer_limit(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp::<(u64, f32)>(egui::Id::new("drawer_footer_top")))
        .filter(|(pass, _)| *pass == ctx.cumulative_pass_nr())
        .map(|(_, top)| top)
}

#[derive(Clone, Copy, Default)]
struct Dock {
    right: bool,
    width: Option<f32>,
}

impl Dock {
    fn menu(&mut self, ui: &mut egui::Ui, id: egui::Id) {
        ui.menu_button(egui::RichText::new(ph::SLIDERS_HORIZONTAL).size(19.), |ui| {
            ui.set_min_width(158.);
            ui.spacing_mut().interact_size.y = 34.;
            ui.strong("Position");
            for (right, text) in [(false, "Dock left"), (true, "Dock right")] {
                if ui.selectable_value(&mut self.right, right, text).named(text).changed() {
                    ui.data_mut(|d| d.insert_temp(id, *self));
                }
            }
            ui.separator();
            ui.strong("Width");
            for (size, text) in [(Some(420.), "Compact"), (None, "Default"), (Some(760.), "Wide")] {
                if ui.selectable_value(&mut self.width, size, text).named(text).changed() {
                    ui.data_mut(|d| d.insert_temp(id, *self));
                }
            }
        }).response.named("Chart position and width");
    }
}

#[derive(Default)]
pub struct Drawer {
    pub(crate) phone: bool,
    /// Titles of every page currently open, oldest first. The last one is what shows.
    stack: Vec<String>,
    /// Titles that asked to draw this frame; a page that closed itself simply stops asking.
    seen: Vec<String>,
    /// Which frame `seen` belongs to.
    frame: u64,
    /// App time the drawer last went from empty to showing something, so the slide-in animates
    /// from where the drawer actually came from rather than from wherever egui last latched it.
    opened_at: f64,
    /// Is the top page's quick-settings row expanded? Per-page state would outlive the page it
    /// belongs to; a single flag reset on every page change is the honest scope.
    pub gear: bool,
    /// Large analysis pages can temporarily take the map workspace.
    expanded: bool,
    /// Temporarily let global search use this lane without losing the open page stack.
    search_overlay: bool,
}

impl Drawer {
    /// Prune closed pages before chrome checks `is_open`, even when no pages draw anymore.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_pass_nr();
        if frame != self.frame {
            // A page that stopped drawing has closed itself (its own ✕, a hotkey, an action).
            if !self.search_overlay {
                self.stack.retain(|t| self.seen.contains(t));
            }
            self.seen = if self.search_overlay { self.stack.clone() } else { Vec::new() };
            self.frame = frame;
        }
    }

    /// Is a page showing? The floating panel steps aside when one is: they share the same lane,
    /// and the drawer is where the panel just sent the user.
    pub fn is_open(&self) -> bool {
        !self.search_overlay && !self.stack.is_empty()
    }

    pub fn show_search(&mut self) { self.search_overlay = true; }
    pub fn resume(&mut self) { self.search_overlay = false; }

    /// The page on top, if any. What a workspace saves; the pages underneath it are a back-stack,
    /// which is a history, not an arrangement.
    pub fn top(&self) -> Option<&str> {
        self.stack.last().map(String::as_str)
    }

    /// Claim the drawer for `title`, drawing its header. Returns the window to render the page
    /// body in, or `None` when another page is on top — the caller draws nothing that frame but
    /// stays open, and comes back when the page above it closes.
    ///
    /// `open` is the caller's own flag: the header's back arrow and ✕ clear it, which is the same
    /// thing the old title bar's ✕ did.
    pub fn page<'a>(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        open: &mut bool,
        gear: bool,
        w: egui::Window<'a>,
    ) -> Option<egui::Window<'a>> {
        self.page_sized(ctx, title, open, gear, WIDTH, w)
    }

    /// Same, for a page that carries a drawing rather than a list — a hodograph, a cross-section,
    /// a 3D volume. `width` is what the old floating window asked for; the drawer still clamps it
    /// to the screen, and the phone still takes the whole thing.
    pub fn page_sized<'a>(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        open: &mut bool,
        gear: bool,
        width: f32,
        w: egui::Window<'a>,
    ) -> Option<egui::Window<'a>> {
        self.page_sized_with_header(ctx, title, open, gear, width, false, w)
    }

    /// A wide page with a quiet header: title at left, close at right, and no expand action.
    pub fn page_sized_fixed<'a>(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        open: &mut bool,
        width: f32,
        w: egui::Window<'a>,
    ) -> Option<egui::Window<'a>> {
        self.page_sized_with_header(ctx, title, open, false, width, true, w)
    }

    #[allow(clippy::too_many_arguments)]
    fn page_sized_with_header<'a>(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        open: &mut bool,
        gear: bool,
        width: f32,
        close_right: bool,
        w: egui::Window<'a>,
    ) -> Option<egui::Window<'a>> {
        // A page that isn't open doesn't get a slot: several callers reach `page` before their
        // own `open` check, and a closed page silently holding the top of the stack would hide
        // the one the user actually asked for.
        if !*open {
            return None;
        }
        self.begin_frame(ctx);
        self.seen.push(title.to_string());
        if self.stack.is_empty() {
            self.opened_at = ctx.input(|i| i.time);
        }
        if !self.stack.iter().any(|t| t == title) {
            self.search_overlay = false;
            self.stack.push(title.to_string());
            self.gear = false;
            self.expanded = false;
        }
        if self.stack.last().map(String::as_str) != Some(title) {
            return None;
        }
        if self.search_overlay { return None; }

        // These drawers own their data and may outlive a pane. Keep their
        // per-tool dock preferences for the session, separate from radar scenes.
        let desktop = !cfg!(target_os = "android") && ctx.content_rect().width() >= 820.
            && ctx.content_rect().height() >= 600. && !self.phone;
        // Forecast drawers keep the close button on the right and omit expansion.
        // Their dock menu is independent of that header choice.
        let movable = desktop && matches!(title, "Point Sounding" | "VAD wind profile"
            | "Cross-section" | "CAPPI slice" | "Warning Verification" | "Ensembles & AI" | "Forecast briefing");
        let id = egui::Id::new(("analysis dock", title));
        let mut dock = if movable { ctx.data(|d| d.get_temp::<Dock>(id)).unwrap_or_default() } else { Dock::default() };
        let (head, body) = rects(ctx, dock.width.unwrap_or(width), self.expanded);
        let (head, body) = self.slide(ctx, head, body);
        let (head, mut body) = if dock.right && !self.expanded {
            let dx = (ctx.content_rect().center().x - head.center().x) * 2.;
            (head.translate(vec2(dx,0.)),body.translate(vec2(dx,0.)))
        } else { (head,body) };
        let forecast_icon = match title {
            "Forecast tools" => Some(ph::CLOUD_SUN),
            "Point Sounding" => Some(ph::WIND),
            "Ensembles & AI" => Some(ph::CHART_LINE),
            "Forecast briefing" => Some(ph::NOTEBOOK),
            _ => None,
        };
        if forecast_icon.is_some() {
            body.min.y = head.bottom() - 1.;
        }
        // Reflow the real window and its separate header as a single unit.
        #[cfg(target_arch = "wasm32")]
        let (head, body) = if !self.expanded {
            let bounds = head.union(body);
            if let Some(transform) = crate::app::drawer_placement(&format!("{title} drawer"), bounds) {
                let mut rect = transform * bounds;
                let min_width = bounds.width().min(330.);
                if rect.width() < min_width {
                    rect.set_width(min_width);
                    rect = rect.translate(vec2((ctx.content_rect().right()-rect.right()).min(0.),0.));
                }
                let header = rect.with_max_y(rect.top()+head.height());
                (header,rect.with_min_y(header.bottom()+body.top()-head.bottom()))
            } else { (head, body) }
        } else { (head, body) };
        let depth = self.stack.len();
        let mut gear_on = self.gear;
        let mut expanded = self.expanded;
        let can_expand = (width > WIDTH || movable) && !close_right;
        let mut close = false;
        egui::Area::new(egui::Id::new("drawer_header"))
            .fixed_pos(head.min)
            .show(ctx, |ui| {
                let header = if forecast_icon.is_some() {
                    fs::apply(ui);
                    egui::Frame::new().fill(fs::PANEL)
                        .stroke(egui::Stroke::new(1., fs::EDGE))
                        .corner_radius(egui::CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 })
                } else {
                    crate::ui::style::glass(ui, 250)
                }.inner_margin(egui::Margin::symmetric(glacier::PANEL_PADDING, 5));
                let content = head.size() - header.total_margin().sum();
                header.show(ui, |ui| {
                    ui.set_width(content.x);
                    ui.spacing_mut().interact_size.y = content.y;
                    ui.spacing_mut().item_spacing.x = glacier::GAP;
                    ui.horizontal(|ui| {
                        // One button, two meanings: with a page underneath it goes back, without
                        // one it closes the drawer. Both leave this page, so both clear `open`.
                        let (glyph, hint) = if depth > 1 {
                            (egui_phosphor::regular::CARET_LEFT, "Back")
                        } else {
                            (egui_phosphor::regular::X, "Close")
                        };
                        let mut close_button = |ui: &mut egui::Ui| {
                            if ui
                                .add(glacier::header_button(glyph))
                                .named(hint)
                                .clicked()
                            {
                                close = true;
                            }
                        };
                        if let Some(icon) = forecast_icon.filter(|_| content.x >= 270.) {
                            ui.label(egui::RichText::new(icon).size(22.).color(fs::ACCENT));
                        } else if forecast_icon.is_none() && !close_right {
                            close_button(ui);
                        }
                        ui.label(
                            egui::RichText::new(title)
                                .size(if forecast_icon.is_some() { 18. } else { crate::ui::style::FONT_LG })
                                .strong(),
                        );
                        if forecast_icon.is_some() {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close_button(ui);
                                if can_expand && ui.add(glacier::header_button(
                                    if expanded { ph::ARROWS_IN } else { ph::ARROWS_OUT }
                                ))
                                    .named_toggle("Expand analysis workspace", expanded).clicked() {
                                    expanded = !expanded;
                                }
                                if movable && !expanded { dock.menu(ui, id); }
                            });
                        } else if close_right {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close_button(ui);
                            });
                        } else if gear || can_expand {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if gear
                                        && ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(
                                                        egui_phosphor::regular::GEAR,
                                                    )
                                                    .size(crate::ui::style::FONT_LG),
                                                )
                                                .fill(egui::Color32::TRANSPARENT)
                                                .stroke(egui::Stroke::NONE),
                                            )
                                            .named_toggle("Quick settings for this page", gear_on)
                                            .clicked()
                                    {
                                        gear_on = !gear_on;
                                    }
                                    if can_expand
                                        && ui
                                            .button(if expanded {
                                                egui_phosphor::regular::ARROWS_IN
                                            } else {
                                                egui_phosphor::regular::ARROWS_OUT
                                            })
                                            .named_toggle("Expand analysis workspace", expanded)
                                            .clicked()
                                    {
                                        expanded = !expanded;
                                    }
                                    if movable && !expanded { dock.menu(ui, id); }
                                },
                            );
                        }
                    });
                });
            });
        self.gear = gear_on;
        self.expanded = expanded;
        if close || (!egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))) {
            *open = false;
            return None;
        }

        let frame = crate::ui::style::window(ctx)
            .corner_radius(if cfg!(target_os = "android") {
                0
            } else {
                crate::ui::style::RADIUS_LG as u8
            })
            .shadow(egui::epaint::Shadow::NONE)
            .inner_margin(egui::Margin::symmetric(
                crate::ui::m3::SP_3 as i8,
                crate::ui::m3::SP_2 as i8,
            ));
        let frame = if forecast_icon.is_some() {
            frame.fill(fs::BASE)
                .stroke(egui::Stroke::new(1., fs::EDGE))
                .corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 14, se: 14 })
                .inner_margin(glacier::PANEL_PADDING)
        } else {
            frame
        };
        Some(
            w.title_bar(false)
                .fixed_rect(body)
                .resizable(false)
                .collapsible(false)
                .vscroll(true)
                .frame(frame),
        )
    }

    /// Walk the drawer in from the edge it lives on, overshooting a hair before it settles.
    ///
    /// ponytail: translation only — no fade, no scale. The drawer is opaque glass over a map, so
    /// sliding is the only one of the three that reads at all, and it is the one that says where
    /// the thing came from.
    fn slide(&self, ctx: &egui::Context, head: Rect, body: Rect) -> (Rect, Rect) {
        let dur = crate::ui::m3::DUR_MED as f64;
        let t = (ctx.input(|i| i.time) - self.opened_at) / dur;
        if crate::ui::motion::reduced() || t >= 1.0 {
            return (head, body);
        }
        ctx.request_repaint();
        let off = (1.0 - crate::ui::motion::ease_out_back(t as f32)) * (head.width() + X);
        (
            head.translate(vec2(-off, 0.0)),
            body.translate(vec2(-off, 0.0)),
        )
    }
}

/// Header and body rectangles for the current screen.
fn rects(ctx: &egui::Context, width: f32, expanded: bool) -> (Rect, Rect) {
    let full = ctx.content_rect();
    let footer = footer_limit(ctx);
    // A landscape phone can have less than 300 points above its wrapped bar.
    // Leave a gap below the single line of map controls in that case.
    let inset = if footer.is_some_and(|y| y - full.top() < 320.) { 98. } else { TOP };
    let chrome_top = ctx.data(|data| data.get_temp::<(u64, f32)>(egui::Id::new("drawer_toolbar_bottom")))
        .filter(|(pass, _)| *pass == ctx.cumulative_pass_nr())
        .map_or(full.top() + inset, |(_, bottom)| bottom.max(full.top() + inset));
    let inline_bottom = footer
        .map(|top| top.max(chrome_top + HEADER_H + 80.0).min(full.bottom()));
    let (x, w, top, bottom) = if cfg!(target_os = "android") || expanded {
        let top = if cfg!(target_os = "android") && inline_bottom.is_none() { full.top() } else { chrome_top };
        (full.left(), full.width(), top, inline_bottom.unwrap_or(full.bottom()))
    } else {
        (
            full.left() + X,
            width.min(full.width() - 2.0 * X),
            chrome_top,
            inline_bottom.unwrap_or_else(|| (full.bottom() - BOTTOM_CLEARANCE).max(chrome_top + 200.0)),
        )
    };
    let head = Rect::from_min_size(pos2(x, top), vec2(w, HEADER_H));
    let body = Rect::from_min_max(pos2(x, head.bottom() + 4.0), pos2(x + w, bottom));
    (head, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_closes_one_drawer_page_and_is_consumed() {
        let ctx = egui::Context::default();
        let mut drawer = Drawer::default();
        let mut open = true;
        let _ = ctx.run_ui(Default::default(), |ui| {
            drawer.page_sized_fixed(ui.ctx(), "Tool", &mut open, 400.0, egui::Window::new("Tool"));
        });
        let input = egui::RawInput { events: vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }], ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            assert!(drawer.page_sized_fixed(ui.ctx(), "Tool", &mut open, 400.0, egui::Window::new("Tool")).is_none());
            assert!(!open);
            assert!(!ui.ctx().input(|input| input.key_pressed(egui::Key::Escape)));
        });
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn drawer_clears_tall_radar_controls_on_desktop_and_phone() {
        let ctx = egui::Context::default();
        for size in [vec2(1440.0, 1000.0), vec2(390.0, 844.0)] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                let toolbar = Rect::from_min_max(pos2(16.0, 16.0), pos2(330.0, 264.0));
                avoid_toolbar(ui.ctx(), toolbar);
                avoid_toolbar(ui.ctx(), Rect::from_min_max(pos2(12., 78.), pos2(261., 140.)));
                for expanded in [false, true] {
                    let (header, body) = rects(ui.ctx(), 460.0, expanded);
                    assert!(header.top() >= toolbar.bottom() + glacier::GAP);
                    assert!(body.top() > header.bottom());
                    assert!(body.bottom() <= size.y);
                }
            });
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn drawer_header_clears_navigation_in_both_sizes() {
        let ctx = egui::Context::default();
        for size in [vec2(1280.0, 720.0), vec2(1927.0, 1286.0), vec2(800.0, 600.0)] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                for expanded in [false, true] {
                    let (header, body) = rects(ui.ctx(), 760.0, expanded);
                    assert!(header.top() >= 120.0, "keep the close button below both navigation rows");
                    assert!(body.top() > header.bottom());
                    assert!(body.bottom() <= size.y);
                }
            });
        }
    }

    #[test]
    fn drawer_clears_wrapped_inline_bar_only_on_the_reserved_pass() {
        let ctx = egui::Context::default();
        for reserved in [true, false] {
            let screen = Rect::from_min_size(pos2(0., 0.), vec2(393., 852.));
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                if reserved {
                    avoid_footer(ui.ctx(), Rect::from_min_max(pos2(4., 702.), pos2(389., 840.)));
                }
                assert_eq!(footer_limit(ui.ctx()), reserved.then_some(694.));
                let (_, body) = rects(ui.ctx(), 448., false);
                assert_eq!(body.bottom() < 702., reserved);
            });
        }
    }

    #[test]
    fn closing_last_page_releases_panel() {
        let ctx = egui::Context::default();
        let mut drawer = Drawer::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            drawer.begin_frame(ui.ctx());
            drawer.stack.push("Settings".into());
            drawer.seen.push("Settings".into());
        });
        let _ = ctx.run_ui(Default::default(), |ui| {
            drawer.begin_frame(ui.ctx());
            assert!(drawer.is_open());
            // The last tool closed: no page calls this frame.
        });
        let _ = ctx.run_ui(Default::default(), |ui| {
            drawer.begin_frame(ui.ctx());
            assert!(!drawer.is_open());
        });
    }

    #[test]
    fn search_temporarily_replaces_a_drawer_page() {
        let ctx = egui::Context::default();
        let mut drawer = Drawer::default();
        drawer.stack.push("Settings".into());
        drawer.seen.push("Settings".into());
        drawer.show_search();
        let _ = ctx.run_ui(Default::default(), |ui| drawer.begin_frame(ui.ctx()));
        assert!(!drawer.is_open());
        drawer.resume();
        let _ = ctx.run_ui(Default::default(), |ui| drawer.begin_frame(ui.ctx()));
        assert_eq!(drawer.top(), Some("Settings"));
        assert!(drawer.is_open());
    }
}
