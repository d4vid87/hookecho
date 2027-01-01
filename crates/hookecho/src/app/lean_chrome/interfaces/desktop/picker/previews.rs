//! Use the web picker's Dallas replay images offline. Keep thumbnails only
//! while browsing and one full-size texture while comparing screenshots.
use super::*;
use egui::TextureHandle;
use std::collections::BTreeMap;

#[derive(Default, Clone)]
pub(super) struct Gallery {
    category: &'static str,
    thumbs: BTreeMap<Factory, Option<TextureHandle>>,
    enlarged: Option<(usize, Option<TextureHandle>)>,
}

fn screenshot(id: Factory, large: bool) -> Option<&'static [u8]> {
    macro_rules! shot {
        ($name:literal) => {
            if large {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/web/bundler/previews/",
                    $name,
                    ".webp"
                ))
            } else {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../scripts/web/bundler/previews/",
                    $name,
                    "-thumb.webp"
                ))
            }
        };
    }
    let bytes: &[u8] = match id {
        Factory::OpenSky => shot!("focus"),
        Factory::Station => shot!("station"),
        Factory::Watch => shot!("watch"),
        Factory::Compare => shot!("compare"),
        Factory::Replay => shot!("replay"),
        Factory::Field => shot!("field"),
        Factory::Layers => shot!("layers"),
        Factory::Volume => shot!("volume"),
        Factory::Forecast => shot!("forecast"),
        Factory::Wide => shot!("wide"),
        _ => return None,
    };
    Some(bytes)
}

fn texture(ctx: &Context, t: &Template, large: bool) -> Option<TextureHandle> {
    let image =
        image::load_from_memory_with_format(screenshot(t.id, large)?, image::ImageFormat::WebP)
            .ok()?
            .into_rgb8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgb(size, image.as_raw());
    Some(ctx.load_texture(&t.name, pixels, egui::TextureOptions::LINEAR))
}

fn picture(ui: &Ui, r: Rect, t: &Template, image: Option<&TextureHandle>, c: Ink) {
    if let Some(image) = image {
        let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        ui.painter().image(image.id(), r, uv, Color32::WHITE);
    } else {
        diagram(ui, t, r.center(), c.muted());
    }
}

impl Gallery {
    pub(super) fn back(&mut self) -> bool {
        self.enlarged.take().is_some()
    }

    fn items(&self) -> Vec<&'static Template> {
        templates()
            .iter()
            .filter(|t| self.category.is_empty() || t.category == self.category)
            .collect()
    }

    pub(super) fn show(&mut self, ui: &mut Ui, selected: Option<Factory>, c: Ink) -> Action {
        let h = (ui.ctx().content_rect().height() - 60.).min(900.);
        ui.spacing_mut().item_spacing.y = 8.;
        let gap = ui.spacing().item_spacing.y;
        let (_, header) = ui.allocate_space(vec2(ui.available_width(), 36.));
        let back = if self.enlarged.is_some() {
            "Back to previews"
        } else {
            "Back to radar layouts"
        };
        if presets::key(
            ui,
            header.with_max_x(header.left() + 36.),
            ph::CARET_LEFT,
            back,
            false,
        )
        .clicked()
        {
            return if self.back() {
                Action::Stay
            } else {
                Action::Compact
            };
        }
        if presets::key(
            ui,
            header.with_min_x(header.right() - 36.),
            ph::X,
            "Close previews",
            false,
        )
        .clicked()
        {
            return Action::Close;
        }
        let heading = header.shrink2(vec2(44., 0.));
        if heading.width() >= 450. {
            ui.painter().text(
                heading.right_center(),
                Align2::RIGHT_CENTER,
                "Dallas replay · Oct 20, 2019",
                FontId::proportional(13.),
                c.muted(),
            );
        }
        if let Some((i, _)) = self.enlarged {
            let items = self.items();
            label(ui, heading, &items[i].name, 19., c.text);
            return self.detail(ui, &items, i, h - 36. - gap, c);
        }

        label(ui, heading, "Radar layout previews", 19., c.text);
        let (_, filters) = ui.allocate_space(vec2(ui.available_width().min(430.), 34.));
        for (i, name) in ["All", "Everyday", "Analysis", "Monitoring"]
            .into_iter()
            .enumerate()
        {
            let category = if i == 0 { "" } else { name };
            if presets::key(
                ui,
                cells(filters, i, 4),
                name,
                name,
                category == self.category,
            )
            .clicked()
            {
                self.category = category;
            }
        }
        let mut result = Action::Stay;
        let mut load_one = true;
        egui::ScrollArea::vertical()
            .id_salt(("layout previews", self.category))
            .auto_shrink([false, false])
            .max_height((h - 70. - 2. * gap).max(80.))
            .show(ui, |ui| {
                let columns = (ui.available_width() / 245.).floor().clamp(1., 3.) as usize;
                for (row, group) in self.items().chunks(columns).enumerate() {
                    ui.columns(columns, |cols| {
                        for (col, &t) in group.iter().enumerate() {
                            let ui = &mut cols[col];
                            let (card, zoom) =
                                self.card(ui, t, selected == Some(t.id), c, &mut load_one);
                            if zoom.clicked() {
                                self.enlarge(ui.ctx(), row * columns + col, t);
                            } else if card.clicked() {
                                result = Action::Use(t.id);
                            }
                        }
                    });
                }
            });
        result
    }

    fn card(
        &mut self,
        ui: &mut Ui,
        t: &Template,
        on: bool,
        c: Ink,
        load_one: &mut bool,
    ) -> (egui::Response, egui::Response) {
        let width = ui.available_width();
        let height = (width - 12.) * 333. / 514.;
        let hint = ui.painter().layout(
            t.hint.clone(),
            FontId::proportional(13.),
            c.muted(),
            width - 24.,
        );
        let (_, r) = ui.allocate_space(vec2(width, height + 49. + hint.size().y));
        let card = ui
            .interact(r, ui.id().with(t.id), Sense::click())
            .named_toggle_hint(&format!("Use {}", t.name), on, &t.hint)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hot = card.hovered() || card.has_focus() || on;
        let color = if hot { c.selection_green() } else { c.text };
        ui.painter().rect(
            r,
            8,
            if hot { c.selected() } else { c.surface },
            Stroke::new(1., if hot { color } else { c.border }),
            StrokeKind::Inside,
        );
        let image = r.shrink(6.).with_max_y(r.top() + 6. + height);
        // Decode at most one visible thumbnail per frame.
        if ui.is_rect_visible(image) && *load_one {
            self.thumbs.entry(t.id).or_insert_with(|| {
                *load_one = false;
                ui.ctx().request_repaint();
                texture(ui.ctx(), t, false)
            });
        }
        picture(
            ui,
            image,
            t,
            self.thumbs.get(&t.id).and_then(Option::as_ref),
            c,
        );
        let title = r
            .shrink2(vec2(12., 0.))
            .with_min_y(image.bottom())
            .with_max_y(image.bottom() + 32.);
        label(ui, title, &t.name, 16., color);
        if on {
            label(
                ui,
                title.with_min_x(title.right() - 24.),
                ph::CHECK,
                17.,
                color,
            );
        }
        ui.painter().galley(title.left_bottom(), hint, c.muted());
        let zoom = Rect::from_min_size(image.right_top() + vec2(-40., 4.), vec2(36., 36.));
        ui.painter().rect_filled(zoom, 7, c.bg);
        let enlarge = presets::key(
            ui,
            zoom,
            ph::MAGNIFYING_GLASS_PLUS,
            &format!("Enlarge {}", t.name),
            false,
        );
        (card, enlarge)
    }

    fn enlarge(&mut self, ctx: &Context, index: usize, t: &Template) {
        let photo = texture(ctx, t, true).or_else(|| self.thumbs.get(&t.id).cloned().flatten());
        self.enlarged = Some((index, photo));
    }

    fn detail(&mut self, ui: &mut Ui, items: &[&Template], i: usize, h: f32, c: Ink) -> Action {
        let t = items[i];
        let hint = ui.label(egui::RichText::new(&t.hint).color(c.muted()));
        let space = (h - 40. - hint.rect.height() - 2. * ui.spacing().item_spacing.y).max(48.);
        let height = space.min(ui.available_width() * 950. / 1468.);
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), height));
        let r = Rect::from_center_size(row.center(), vec2(height * 1468. / 950., height));
        let photo = self.enlarged.as_ref().and_then(|(_, p)| p.as_ref());
        picture(ui, r, t, photo, c);
        let (_, bar) = ui.allocate_space(vec2(ui.available_width(), 40.));
        let prev = bar.with_max_x(bar.left() + 40.);
        let next = prev.translate(vec2(44., 0.));
        let use_layout = bar.with_min_x(bar.right() - 110.);
        let count = format!("{} / {}", i + 1, items.len());
        label(
            ui,
            bar.with_min_x(next.right() + 10.),
            &count,
            14.,
            c.muted(),
        );
        let previous = presets::key(ui, prev, ph::CARET_LEFT, "Previous screenshot", false)
            .clicked()
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
        let forward = presets::key(ui, next, ph::CARET_RIGHT, "Next screenshot", false).clicked()
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
        if presets::key(ui, use_layout, "Use layout", "Use layout", true).clicked() {
            return Action::Use(t.id);
        }
        if previous || forward {
            let index = (i + if previous { items.len() - 1 } else { 1 }) % items.len();
            self.enlarge(ui.ctx(), index, items[index]);
        }
        Action::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_click_and_arrow_keys_wrap_inside_the_filter_until_use() {
        use egui::{Event, Modifiers, PointerButton};
        let ctx = Context::default();
        let mut gallery = Gallery::default();
        let mut frame = |events: Vec<Event>| {
            let mut choice = Action::Stay;
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(680., 520.))),
                    events,
                    ..Default::default()
                },
                |ui| choice = gallery.show(ui, Some(Factory::OpenSky), active()),
            );
            (choice, out)
        };
        let click = |out: &egui::FullOutput, text: &str| {
            let pos = out
                .shapes
                .iter()
                .find_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    let center = t.visual_bounding_rect().center();
                    (t.galley.text() == text && s.clip_rect.contains(center)).then_some(center)
                })
                .unwrap_or_else(|| panic!("missing visible {text}"));
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), button(true), button(false)]
        };
        let (_, all) = frame(vec![]);
        assert_eq!(frame(click(&all, "Monitoring")).0, Action::Stay);
        let (_, filtered) = frame(vec![]);
        assert_eq!(
            frame(click(&filtered, ph::MAGNIFYING_GLASS_PLUS)).0,
            Action::Stay
        );
        let (_, first) = frame(vec![]);
        // Arrow keys should only change the preview.
        assert!(first.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Warning desk")
        ));
        let left = [true, false].map(|pressed| Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        assert_eq!(frame(left.into()).0, Action::Stay);
        let (_, last) = frame(vec![]);
        assert_eq!(
            frame(click(&last, "Use layout")).0,
            Action::Use(Factory::Wide)
        );
    }

    #[test]
    fn all_layouts_have_both_preview_sizes() {
        for t in templates() {
            for (large, size) in [(false, (514, 333)), (true, (1468, 950))] {
                let data = std::io::Cursor::new(screenshot(t.id, large).unwrap());
                let image = image::ImageReader::with_format(data, image::ImageFormat::WebP);
                assert_eq!(image.into_dimensions().unwrap(), size, "{}", t.name);
            }
        }
    }

    #[test]
    fn closing_an_enlarged_preview_preserves_the_filter() {
        let mut gallery = Gallery {
            category: "Monitoring",
            enlarged: Some((1, None)),
            ..Default::default()
        };
        assert_eq!(
            gallery.items().iter().map(|t| t.id).collect::<Vec<_>>(),
            [Factory::Watch, Factory::Wide]
        );
        assert!(gallery.back());
        assert_eq!(gallery.category, "Monitoring");
        assert!(!gallery.back());
        assert!(gallery.thumbs.is_empty());
    }
}
