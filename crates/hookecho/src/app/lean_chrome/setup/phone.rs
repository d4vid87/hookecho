//! Shared picker for first launch and the live map. Only the selected interface
//! changes. The archive thumbnails are local and never request a live scan.
use super::*;

pub(in crate::app::lean_chrome) fn phone_choices(
    ui: &mut Ui,
    current: PhoneLayout,
) -> Option<PhoneLayout> {
    choices(ui, current, crate::workspace_style::active(), 95.)
}

fn choices(ui: &mut Ui, current: PhoneLayout, c: Ink, max_height: f32) -> Option<PhoneLayout> {
    let id = egui::Id::new("phone layout thumbnails");
    type Samples = [Option<egui::TextureHandle>; 2];
    let mut images = ui
        .data_mut(|d| d.remove_temp::<Samples>(id))
        .unwrap_or_default();
    let mut pick = None;
    let w = (ui.available_width() - 5.).max(1.);
    let h = ((ui.available_height() - 34.) / 5.).clamp(72., max_height);
    ui.spacing_mut().item_spacing.y = 8.;
    for layout in PhoneLayout::ALL {
        let (r, response) = ui.allocate_exact_size(vec2(w, h), egui::Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let on = current == layout;
        let hot = response.hovered() || response.has_focus();
        ui.painter().rect(
            r,
            16,
            if on { c.selected() } else { c.surface },
            Stroke::new(
                if on { 1.6 } else { 1. },
                if hot || on { c.accent } else { c.border },
            ),
            StrokeKind::Inside,
        );
        let height = (h - 14.).min(89.);
        let width = (height * 0.62).min(w * 0.17);
        let thumb = Rect::from_center_size(
            pos2(r.left() + 12. + width / 2., r.center().y),
            vec2(width, height),
        );
        miniature(ui, thumb, layout, &mut images);
        let body = r
            .with_min_x(thumb.right() + 13.)
            .with_max_x(r.right() - 40.);
        let detail = ui.painter().layout(
            layout.description().into(),
            FontId::proportional(13.),
            c.muted(),
            body.width().max(1.),
        );
        let top = body.center().y - (detail.size().y + 26.) / 2.;
        ui.painter_at(body).text(
            pos2(body.left(), top),
            Align2::LEFT_TOP,
            layout.name(),
            FontId::proportional(18.),
            if on { c.accent } else { c.text },
        );
        ui.painter_at(body)
            .galley(pos2(body.left(), top + 26.), detail, c.muted());
        let mark = pos2(r.right() - 22., r.center().y);
        if on {
            check(ui, mark, c);
        } else {
            ui.painter()
                .circle_stroke(mark, 9., Stroke::new(1.3, c.border));
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .named_toggle_hint(layout.name(), on, layout.description())
            .clicked()
        {
            pick = Some(layout);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, images));
    pick
}

fn check(ui: &Ui, mark: egui::Pos2, c: Ink) {
    ui.painter().circle_filled(mark, 10., c.accent);
    ui.painter().text(
        mark,
        Align2::CENTER_CENTER,
        ph::CHECK,
        FontId::proportional(15.),
        c.bg,
    );
}

fn miniature(ui: &Ui, r: Rect, layout: PhoneLayout, images: &mut [Option<egui::TextureHandle>]) {
    use PhoneLayout::*;
    let p = ui.painter_at(r);
    let tint = layout.accent();
    let panel = if layout == Beacon {
        Color32::from_rgb(244, 247, 250)
    } else {
        Color32::from_rgb(9, 22, 35)
    };
    let pt = |x, y| r.lerp_inside(vec2(x, y));
    let box_at = |x, y, w, h| Rect::from_min_max(pt(x, y), pt(x + w, y + h));
    let line = |x, y, w, h, color| {
        p.rect_filled(box_at(x, y, w, h), 2, color);
    };
    let dot = |x, y, radius| {
        p.circle_filled(pt(x, y), r.width() * radius, tint);
    };
    p.rect_filled(r, 7, panel);
    let top = match layout {
        Beacon | Reel => 0.14,
        Tandem => 0.1,
        _ => 0.02,
    };
    let end = match layout {
        Arc => 0.89,
        Beacon | Reel => 0.64,
        Tandem => 0.49,
        Cove => 0.74,
    };
    Setup::archive(ui, box_at(0.04, top, 0.92, end - top), 0, &mut images[0]);
    if layout == Tandem {
        Setup::archive(ui, box_at(0.04, 0.51, 0.92, 0.34), 1, &mut images[1]);
    }
    line(0.09, 0.045, 0.32, 0.04, tint);
    match layout {
        Cove => {
            dot(0.18, 0.82, 0.065);
            line(0.32, 0.8, 0.56, 0.03, tint);
            for i in 0..4 {
                dot(0.15 + i as f32 * 0.23, 0.93, 0.035);
            }
        }
        Arc => {
            for (x, y) in [(0.79, 0.53), (0.60, 0.62), (0.51, 0.74)] {
                p.circle_filled(pt(x, y), r.width() * 0.094, panel);
                dot(x, y, 0.046);
            }
            dot(0.8, 0.79, 0.099);
            line(0.11, 0.92, 0.78, 0.025, tint);
        }
        Beacon => {
            line(0.1, 0.7, 0.8, 0.062, Color32::from_rgb(189, 53, 67));
            line(0.1, 0.8, 0.5, 0.035, tint);
            line(0.1, 0.9, 0.8, 0.024, tint);
        }
        Reel => {
            for i in 0..4 {
                line(
                    0.1 + i as f32 * 0.21,
                    0.7,
                    0.16,
                    0.09,
                    if i == 1 {
                        tint
                    } else {
                        tint.gamma_multiply(0.4)
                    },
                );
            }
            dot(0.5, 0.9, 0.072);
        }
        Tandem => {
            dot(0.82, 0.50, 0.07);
            dot(0.18, 0.91, 0.05);
            line(0.31, 0.89, 0.54, 0.03, tint);
        }
    }
    p.rect_stroke(
        r,
        7,
        Stroke::new(1., Color32::from_gray(92)),
        StrokeKind::Inside,
    );
}

impl Setup {
    /// Use the same on-demand archive gallery as desktop, with the phone
    /// miniature as an immediate fallback while offline or still loading.
    pub(super) fn phone_preview(&mut self, ui: &Ui, bounds: Rect, c: Ink) {
        use PhoneLayout::*;
        let name = match self.phone_layout {
            Cove => "cove",
            Arc => "arc",
            Beacon => "beacon",
            Reel => "reel",
            Tandem => "tandem",
        };
        let image = super::super::artwork::image(ui, name);
        let aspect = image.as_ref().map_or(393. / 852., |t| t.aspect_ratio());
        let h = (bounds.height() - 96.)
            .min(820.)
            .min((bounds.width() - 24.) / aspect);
        let r = Rect::from_center_size(bounds.center() - vec2(0., 32.), vec2(h * aspect, h));
        ui.painter().rect(
            r.expand(6.),
            20,
            c.surface,
            Stroke::new(1., c.border),
            StrokeKind::Inside,
        );
        if let Some(image) = image {
            let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            ui.painter().add(
                egui::epaint::RectShape::filled(r, 15, Color32::WHITE).with_texture(image.id(), uv),
            );
        } else {
            miniature(ui, r, self.phone_layout, &mut self.images);
        }
        let title = bounds.with_min_y(r.bottom() + 20.);
        text(
            ui,
            title,
            Align2::CENTER_TOP,
            self.phone_layout.name(),
            21.,
            c.text,
        );
        text(
            ui,
            title.with_min_y(title.top() + 30.),
            Align2::CENTER_TOP,
            "Archive preview  ·  Signal theme",
            13.,
            c.muted(),
        );
    }

    pub(super) fn phone_list(&mut self, ui: &mut Ui, c: Ink) {
        egui::ScrollArea::vertical()
            .id_salt(("phone setup", self.step))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.step == 0 {
                    if let Some(next) = choices(ui, self.phone_layout, c, 116.) {
                        self.phone_layout = next;
                    }
                } else {
                    self.phone_themes(ui, c);
                }
            });
    }

    fn phone_themes(&mut self, ui: &mut Ui, c: Ink) {
        let w = (ui.available_width() - 5.).max(1.);
        let height = ui.available_height();
        if height > 416. {
            let (r, _) = ui.allocate_exact_size(
                vec2(w, (height * 0.23).min(height - 334.).min(155.)),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(r, 14, c.surface);
            let img = r.shrink(7.).with_max_x(r.left() + w * 0.42);
            self.picture(ui, img, 0);
            let details = r.with_min_x(img.right() + 12.).with_max_x(r.right() - 5.);
            let label = format!("{}  ·  {}", self.phone_layout.name(), self.theme.name());
            text(
                ui,
                details.translate(vec2(0., -19.)),
                Align2::LEFT_CENTER,
                &label,
                15.,
                c.text,
            );
            text(
                ui,
                details.translate(vec2(0., 4.)),
                Align2::LEFT_CENTER,
                "KRTX  ·  Archive preview",
                12.,
                c.muted(),
            );
            let play = pos2(details.left() + 8., details.center().y + 24.);
            ui.painter().circle_filled(play, 8., c.accent);
            ui.painter().text(
                play,
                Align2::CENTER_CENTER,
                ph::PLAY,
                FontId::proportional(10.),
                c.bg,
            );
            let end = details.right() - 10.;
            ui.painter()
                .hline(play.x + 17. ..=end, play.y, Stroke::new(2., c.border));
            ui.painter().hline(
                play.x + 17. ..=details.center().x,
                play.y,
                Stroke::new(2., c.secondary),
            );
            ui.painter()
                .circle_filled(pos2(details.center().x, play.y), 3.5, c.secondary);
        }
        let h = ((ui.available_height() - 34.) / 5.).clamp(58., 88.);
        for pair in Colorway::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for theme in pair {
                    let p = preview_ink(self.phone_layout, *theme);
                    let selected = *theme == self.theme;
                    let (r, res) =
                        ui.allocate_exact_size(vec2((w - 8.) / 2., h), egui::Sense::click());
                    ui.painter().rect(
                        r,
                        13,
                        p.surface,
                        Stroke::new(
                            if selected { 2. } else { 1. },
                            if selected || res.hovered() || res.has_focus() {
                                p.accent
                            } else {
                                p.border
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    let left = r.left() + 12.;
                    let y = r.center().y + 12.;
                    ui.painter().text(
                        pos2(left, r.center().y - 11.),
                        Align2::LEFT_CENTER,
                        theme.name(),
                        FontId::proportional(15.),
                        p.text,
                    );
                    for (i, color) in [p.accent, p.muted(), p.text, p.warning]
                        .into_iter()
                        .enumerate()
                    {
                        ui.painter()
                            .circle_filled(pos2(left + 7. + i as f32 * 18., y), 6., color);
                    }
                    if selected {
                        check(ui, pos2(r.right() - 18., r.center().y), p);
                    }
                    if res
                        .named_toggle_hint(theme.name(), selected, theme.mood())
                        .clicked()
                    {
                        self.theme = *theme;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_picker_fits_every_choice_and_description() {
        // Usable list space after progress, heading and navigation at 320x568 and 390x844.
        for size in [vec2(292., 390.), vec2(362., 635.)] {
            let ctx = egui::Context::default();
            let mut setup = Setup {
                phone_layout: PhoneLayout::Tandem,
                theme: Colorway::FrontPage,
                ..Default::default()
            };
            let ink = preview_ink(setup.phone_layout, setup.theme);
            for step in [0, 1] {
                setup.step = step;
                let bounds = Rect::from_min_size(egui::Pos2::ZERO, size);
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing = vec2(7., 8.);
                        setup.phone_list(ui, ink);
                    },
                );
                let mut labels = Vec::new();
                for shape in &output.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        let r = Rect::from_min_size(t.pos, t.galley.size());
                        let clip = bounds.intersect(shape.clip_rect).expand(1.);
                        assert!(
                            clip.contains_rect(r),
                            "Clipped {} at {size:?}",
                            t.galley.text()
                        );
                        labels.push(t.galley.text());
                    }
                }
                if step == 0 {
                    for choice in PhoneLayout::ALL {
                        assert!(labels.contains(&choice.name()));
                        assert!(labels.contains(&choice.description()));
                    }
                } else {
                    for choice in Colorway::ALL {
                        assert!(labels.contains(&choice.name()));
                    }
                }
            }
        }
    }
}
