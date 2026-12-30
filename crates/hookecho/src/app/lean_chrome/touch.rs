//! Tap-only layout editing. Keep the editor outside the sheet/drawer so
//! neither changing a tab order nor rotating re-enters a Field session.
use super::*;
use crate::settings::touch_layout::Layout;
use egui::{vec2, Button, Context, Id, RichText, Ui};
use egui_phosphor::regular as ph;

const EDIT: &str = "touch layout draft";

#[derive(Clone, Default)]
struct Draft {
    slot: usize,
    layout: Layout,
    tab: usize,
}

fn group(ui: &mut Ui, title: &str, labels: &[&str], value: usize) -> usize {
    let ink = crate::workspace_style::active();
    ui.label(RichText::new(title).size(13.).color(ink.muted()));
    let mut next = value;
    ui.horizontal(|ui| {
        let w = (ui.available_width() + 6.) / labels.len() as f32 - 6.;
        for (i, label) in labels.iter().enumerate() {
            let on = i == value;
            let mut b = Button::new(RichText::new(*label).size(14.).color(if on {
                ink.selection_green()
            } else {
                ink.text
            }))
            .stroke(egui::Stroke::new(1., ink.border))
            .corner_radius(9);
            if on {
                b = b.fill(ink.surface.lerp_to_gamma(ink.selection_green(), 0.14));
            }
            if ui
                .add_sized([w, 44.], b)
                .named_toggle(&format!("{title} {label}"), on)
                .clicked()
            {
                next = i;
            }
        }
    });
    next
}

fn order(ui: &mut Ui, labels: &[&str], items: &mut [usize]) {
    let ink = crate::workspace_style::active();
    for i in 0..items.len() {
        let name = labels[items[i]];
        ui.horizontal(|ui| {
            let w = ui.available_width() - 100.;
            ui.add_sized(
                [w, 44.],
                egui::Label::new(RichText::new(format!("{}    {name}", i + 1)).color(ink.text))
                    .halign(egui::Align::Min)
                    .truncate(),
            );
            for (icon, dir, j) in [
                (ph::ARROW_UP, "up", i.wrapping_sub(1)),
                (ph::ARROW_DOWN, "down", i + 1),
            ] {
                ui.add_enabled_ui(j < items.len(), |ui| {
                    if ui
                        .add_sized([44., 44.], Button::new(icon))
                        .named(&format!("Move {name} {dir}"))
                        .clicked()
                    {
                        items.swap(i, j);
                    }
                });
            }
        });
    }
}

impl HookEchoApp {
    pub(super) fn touch_slot(ctx: &Context) -> usize {
        let r = ctx.content_rect();
        let base = if Self::handset_screen(ctx) {
            0
        } else if Self::touch_device(ctx) {
            2
        } else {
            4
        };
        base + usize::from(r.width() > r.height())
    }

    pub(in crate::app) fn touch_prefs(&self, ctx: &Context) -> Layout {
        self.settings.touch_layout.slots[Self::touch_slot(ctx)]
    }

    pub(super) fn edit_touch(&self, ctx: &Context, field: bool) {
        let slot = Self::touch_slot(ctx);
        let layout = self.settings.touch_layout.slots[slot];
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new(EDIT),
                Draft {
                    slot,
                    layout,
                    tab: usize::from(field),
                },
            )
        });
        ctx.request_repaint();
    }

    pub(super) fn touch_editor(&mut self, ctx: &Context) {
        let id = Id::new(EDIT);
        let Some(mut d) = ctx.data_mut(|data| data.remove_temp::<Draft>(id)) else {
            return;
        };
        let screen = ctx.content_rect();
        let ink = crate::workspace_style::active();
        let mut done = false;
        let mut cancel = false;
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(
                egui::Frame::NONE
                    .fill(ink.bg)
                    .stroke(egui::Stroke::new(1., ink.border))
                    .inner_margin(14)
                    .corner_radius(16),
            )
            .show(ctx, |ui| {
                glacier::apply(ui);
                ui.set_width((screen.width() - 44.).clamp(236., 392.));
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                ui.spacing_mut().interact_size.y = 20.;
                let device = ["Phone", "Tablet", "Desktop"][d.slot / 2];
                let orientation = if d.slot % 2 == 0 {
                    "portrait"
                } else {
                    "landscape"
                };
                ui.heading("Touch layout");
                ui.label(RichText::new(format!("{device}  ·  {orientation}")).color(ink.muted()));
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 12.) / 3.;
                    for (tab, title) in ["Radar", "Compass", "More tools"].into_iter().enumerate() {
                        if ui
                            .add_sized([width, 44.], Button::new(title).selected(d.tab == tab))
                            .named_toggle(&format!("Arrange {title}"), d.tab == tab)
                            .clicked()
                        {
                            d.tab = tab;
                        }
                    }
                });
                ui.separator();
                let l = &mut d.layout;
                egui::ScrollArea::vertical()
                    .id_salt(("layout options", d.tab))
                    .auto_shrink([false, true])
                    .max_height((screen.height() - 220.).clamp(70., 512.))
                    .show(ui, |ui| {
                        if d.tab == 2 {
                            ui.label(
                                RichText::new(
                                    "Phone sheet order · Dock shortcuts stay in the dock.",
                                )
                                .color(ink.muted()),
                            );
                            let names = super::phone::TOOLS.map(|a| a.info().1);
                            order(ui, &names, &mut l.tools);
                        } else if d.tab == 1 {
                            l.field_side = group(
                                ui,
                                "Compass dock",
                                &["Auto", "Left", "Right", "Below"],
                                l.field_side as usize,
                            ) as u8;
                            l.field_size = group(
                                ui,
                                "Panel size",
                                &["Standard", "Compact", "Large"],
                                l.field_size as usize,
                            ) as u8;
                            ui.label(
                                RichText::new("Narrow screens use a bottom sheet.")
                                    .color(ink.muted()),
                            );
                            ui.separator();
                            ui.label("Tool order");
                            order(
                                ui,
                                &["Target", "Watch", "Route", "Log", "Offline"],
                                &mut l.tabs,
                            );
                        } else {
                            if d.slot >= 2 && !self.settings.phone_on_desktop {
                                l.dock = group(
                                    ui,
                                    "Radar controls",
                                    &["Desktop", "Touch dock"],
                                    l.dock as usize,
                                ) == 1;
                            }
                            if d.slot < 2 || l.dock || self.settings.phone_on_desktop {
                                l.left =
                                    group(ui, "Thumb side", &["Right", "Left"], l.left as usize)
                                        == 1;
                                l.large = group(
                                    ui,
                                    "Button size",
                                    &["Standard", "Large"],
                                    l.large as usize,
                                ) == 1;
                                if self.settings.phone_layout
                                    == crate::workspace_style::PhoneLayout::Midnight
                                    && !self.analysis_grid()
                                {
                                    l.scale = group(
                                        ui,
                                        "Color scale",
                                        &["Dock", "Left", "Right"],
                                        l.scale as usize,
                                    ) as u8;
                                    l.playback_first = group(
                                        ui,
                                        "Playback",
                                        &["Below product", "Above product"],
                                        l.playback_first as usize,
                                    ) == 1;
                                }
                                ui.separator();
                                ui.label("Shortcut order");
                                let names = self.base_shortcuts().map(|a| a.info().1);
                                order(ui, &names, &mut l.shortcuts);
                            }
                            l.camera_right = group(
                                ui,
                                "3D map controls",
                                &["Left", "Right"],
                                l.camera_right as usize,
                            ) == 1;
                            ui.label(
                                RichText::new("Storm volume has its own layout under Display.")
                                    .color(ink.muted()),
                            );
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 12.) / 3.;
                    if ui
                        .add_sized([w, 44.], Button::new("Reset"))
                        .named("Reset placement")
                        .clicked()
                    {
                        let factory = Layout::default();
                        if d.tab == 2 {
                            l.tools = factory.tools;
                        } else if d.tab == 1 {
                            l.tabs = factory.tabs;
                            l.field_side = 0;
                            l.field_size = 0;
                        } else {
                            *l = Layout {
                                tools: l.tools,
                                tabs: l.tabs,
                                field_side: l.field_side,
                                field_size: l.field_size,
                                ..factory
                            };
                        }
                    }
                    cancel = ui
                        .add_sized([w, 44.], Button::new("Cancel"))
                        .named("Cancel placement")
                        .clicked();
                    done = ui
                        .add_sized(
                            [w, 44.],
                            Button::new(RichText::new("Save").strong().color(ink.bg))
                                .fill(ink.selection_green()),
                        )
                        .named("Save placement")
                        .clicked();
                });
            });
        self.mobile_occlusion.push(screen);
        if done {
            self.settings.touch_layout.slots[d.slot] = d.layout;
            self.request_settings_save();
        } else if !cancel && !modal.should_close() && !crate::platform::take_back_pressed() {
            ctx.data_mut(|data| data.insert_temp(id, d));
            return;
        }
        ctx.request_repaint();
    }
}
