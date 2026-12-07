//! Detail window shown when a map overlay feature (warning, watch, outlook, MD) is clicked.

#[cfg(test)]
mod photo_tests {
    use super::{DetailImage, PhotoSource};

    #[test]
    fn a_closed_or_reopened_photo_discards_the_previous_request_before_upload() {
        let ctx = egui::Context::default();
        let manager = ctx.tex_manager();
        let initial = manager.read().num_allocated();
        let photo = || egui::ColorImage::filled([8, 8], egui::Color32::RED);
        let mut image = DetailImage::new(1, PhotoSource::Highway);
        image.receive(&ctx, 1, photo());
        image.receive(&ctx, 1, photo());
        assert_eq!(manager.read().num_allocated(), initial + 1);
        drop(image);
        let mut image = DetailImage::new(2, PhotoSource::Highway);
        image.receive(&ctx, 1, photo());
        assert_eq!(manager.read().num_allocated(), initial);
        assert!(image.texture.is_none());
        image.receive(&ctx, 2, photo());
        assert!(image.texture.is_some());
    }
}

/// The currently-open detail popup.
pub struct Detail {
    pub(crate) outlook: Option<crate::app::outlook::Selection>,
    pub(crate) camera: Option<CameraIdentity>,
    pub title: String,
    pub body: String,
    pub color: [u8; 4],
    pub image: Option<DetailImage>,
    /// `(label, url)` for a "see this on its own site" button. Windy's webcam terms require every
    /// image to link back to the camera's page, so for those this is not decoration.
    pub link: Option<(String, String)>,
    /// Published live camera URL. The caller routes it to the platform's stream player.
    pub stream: Option<String>,
}

pub(crate) struct CameraIdentity {
    pub site: String,
    pub location: String,
    pub provider: String,
    pub point: [f64; 2],
    pub bearing: Option<f32>,
    pub horizontal_fov: Option<f32>,
}

impl CameraIdentity {
    pub(crate) fn paint_pin(
        &self,
        painter: &egui::Painter,
        camera: crate::render::mercator::Camera,
        rect: egui::Rect,
    ) {
        let project = |[lon, lat]: [f64; 2]| {
            let (x, y) = camera.world_to_screen(
                crate::render::mercator::lonlat_to_world(lon, lat),
                (rect.width(), rect.height()),
            );
            rect.min + egui::vec2(x, y)
        };
        let pin = project(self.point);
        if !rect.contains(pin) { return; }
        let color = egui::Color32::from_rgb(154, 222, 255);
        if let Some(bearing) = self.bearing.filter(|bearing| bearing.is_finite()) {
            let heading = project(crate::geo::destination_point(self.point, f64::from(bearing), 1.0)) - pin;
            if heading.length_sq() > 0.0 {
                if let Some(fov) = self.horizontal_fov.filter(|fov| (1.0..=179.0).contains(fov)) {
                    let mut points = vec![pin];
                    for step in 0..=12 {
                        let angle = f64::from(bearing + fov * (step as f32 / 12.0 - 0.5));
                        let direction = project(crate::geo::destination_point(self.point, angle, 1.0)) - pin;
                        points.push(pin + direction.normalized() * 31.0);
                    }
                    painter.add(egui::Shape::convex_polygon(points, color.gamma_multiply(0.16), egui::Stroke::new(1.3, color)));
                } else {
                    painter.arrow(pin, heading.normalized() * 26.0, egui::Stroke::new(2.0, color));
                }
            }
        }
        painter.circle_stroke(pin, 10.0, egui::Stroke::new(3.0, egui::Color32::BLACK));
        painter.circle_stroke(pin, 10.0, egui::Stroke::new(1.5, color));
    }
}

#[derive(Clone, Copy)]
pub enum PhotoSource {
    Webcam(u64),
    Highway,
    Survey,
}

pub struct DetailImage {
    pub request: u64,
    pub source: PhotoSource,
    pub texture: Option<egui::TextureHandle>,
    pub captured_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl DetailImage {
    pub fn new(request: u64, source: PhotoSource) -> Self {
        Self { request, source, texture: None, captured_at: None }
    }

    pub fn receive(&mut self, ctx: &egui::Context, request: u64, image: egui::ColorImage) {
        if request != self.request { return; }
        match &mut self.texture {
            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("detail photo", image, egui::TextureOptions::LINEAR)),
        }
    }
}

/// Show the detail window. Returns `false` when it should close.
pub fn show(
    ctx: &egui::Context,
    detail: &Detail,
    popovers: &mut crate::ui::popover::Popovers,
    play_stream: &mut Option<String>,
    open_ero_discussion: &mut bool,
) -> bool {
    let mut open = true;
    let mut close = false;
    let mesoscale = detail.title.starts_with("Mesoscale Discussion");
    let spotter = detail.body.starts_with("SPOTTER NETWORK");
    let max_height = (ctx.content_rect().height() - 154.0).max(220.0);
    popovers
        .card(ctx, "detail", egui::Window::new("Feature Details"))
        .open(&mut open)
        .frame(crate::ui::popover::glass_frame(ctx))
        .collapsible(false)
        .title_bar(false)
        // Preserve table width for non-outage products.
        .default_size(if spotter {
            [350.0, 210.0]
        } else if outage_summary(&detail.body).is_some() {
            [420.0, 320.0]
        } else {
            [560.0, 420.0]
        })
        .max_size([560.0, max_height])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if spotter {
                    ui.label(
                        egui::RichText::new("SPOTTER NETWORK  /  SIGNAL BEACON")
                            .size(10.0)
                            .strong()
                            .color(egui::Color32::from_rgb(119, 208, 255)),
                    );
                }
                if mesoscale {
                    ui.weak("SPC MESOSCALE DISCUSSION");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Close ×").clicked();
                });
            });
            if let Some((place, count, rest)) = outage_summary(&detail.body) {
                ui.label(
                    egui::RichText::new(format!(
                        "{}  POWER OUTAGE",
                        egui_phosphor::regular::LIGHTNING
                    ))
                    .color(egui::Color32::from_rgb(246, 194, 105))
                    .strong(),
                );
                ui.add_space(12.0);
                ui.label(egui::RichText::new(place).size(23.0));
                ui.label(egui::RichText::new(count).size(46.0).strong());
                ui.label("Customers without power");
                ui.add_space(12.0);
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut lines = rest.lines();
                    let tier = lines.next().unwrap_or_default();
                    let stats = lines.next().unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        for stat in stats.split(", ") {
                            ui.label(egui::RichText::new(stat).size(18.0).strong());
                            ui.separator();
                        }
                        ui.label(egui::RichText::new(tier).size(16.0));
                    });
                    ui.add_space(10.0);
                    for line in lines {
                        ui.add(egui::Label::new(egui::RichText::new(line).size(13.0)).wrap());
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                let c = detail.color;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                ui.heading(&detail.title);
            });
            ui.separator();
            if let Some(camera) = &detail.camera {
                ui.strong(&camera.site);
                ui.weak(if camera.location.is_empty() { camera.provider.clone() }
                    else { format!("{} · {}", camera.location, camera.provider) });
            }
            if let Some(image) = &detail.image {
                match image.texture.as_ref() {
                    Some(tex) => {
                        let size = tex.size_vec2();
                        // Never wider than the image really is. Windy's webcam terms allow their
                        // stills at original size or smaller and forbid stretching, and their
                        // previews are often narrower than this window.
                        let w = ui.available_width().min(size.x);
                        let h = if size.x > 0.0 {
                            w * size.y / size.x
                        } else {
                            0.0
                        };
                        ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(w, h)));
                        if detail.camera.is_some() {
                            ui.weak(image.captured_at.map_or_else(|| "Capture time unavailable".to_owned(), |at| {
                                let time = crate::timefmt::fmt_date_clock(at, None);
                                if (chrono::Utc::now() - at).num_minutes() >= 20 {
                                    format!("Camera still is stale · last capture {time}")
                                } else { format!("Captured {time}") }
                            }));
                        }
                    }
                    // Offline, or the camera posted nothing recently: the text below still stands.
                    None => {
                        ui.weak("loading image\u{2026}");
                    }
                }
                ui.separator();
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Monospace keeps L3 attribute-table columns aligned.
                let text =
                    egui::RichText::new(&detail.body).size(if mesoscale { 16.0 } else { 14.0 });
                ui.add(
                    egui::Label::new(if mesoscale { text } else { text.monospace() }).wrap(),
                );
            });
            if detail.title.starts_with("ERO D") && !detail.body.starts_with("Archived")
                && ui.button("Read NOAA rainfall discussion").clicked() {
                *open_ero_discussion = true;
            }
            if let Some(url) = &detail.stream {
                ui.add_space(6.0);
                let label = if cfg!(target_os = "android") {
                    "Open stream"
                } else {
                    "Watch stream"
                };
                if ui.button(label).clicked() {
                    *play_stream = Some(url.clone());
                }
                if cfg!(target_os = "android") {
                    ui.weak("Live HLS opens in an external player on Android.");
                }
            }
            // A button rather than `ui.hyperlink_to`: Android needs the JNI ACTION_VIEW path in
            // platform::open_url, which egui's own hyperlink does not go through.
            if let Some((label, url)) = &detail.link {
                ui.add_space(6.0);
                if ui.button(label).clicked() {
                    if let Err(e) = crate::platform::open_url(url) {
                        log::warn!("could not open {url}: {e}");
                    }
                }
            }
        });
    open && !close
}

// ODIN's existing display format; other feature bodies retain their table formatting.
fn outage_summary(body: &str) -> Option<(&str, &str, String)> {
    if !body.contains("Source: ODIN (DOE/ORNL)") {
        return None;
    }
    let (place, remainder) = body.split_once('\n')?;
    let (count, remainder) = remainder.split_once(" customers without power ")?;
    let (tier, rest) = remainder.split_once('\n')?;
    Some((
        place,
        count,
        format!("{}\n{}", tier.trim_matches(['(', ')']), rest),
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn outage_card_preserves_counts_caveats_and_optional_details() {
        let body = "Harris, Texas\n1,205 customers without power (scattered)\n15 incidents, 1 utility\nCause: storm\n\nSource: ODIN (DOE/ORNL) — participating utilities only.";
        let (place, count, rest) = super::outage_summary(body).unwrap();
        assert_eq!((place, count), ("Harris, Texas", "1,205"));
        assert!(rest.contains("15 incidents, 1 utility"));
        assert!(rest.contains("Cause: storm"));
        assert!(rest.contains("participating utilities only"));
        assert!(super::outage_summary("A different feature").is_none());
    }
}
