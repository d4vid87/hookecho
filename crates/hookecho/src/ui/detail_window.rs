//! Detail window shown when a map overlay feature (warning, watch, outlook, MD) is clicked.

#[cfg(test)]
mod photo_tests {
    use super::{DetailImage, PhotoSource};

    #[test]
    fn chaser_details_fit_on_a_phone() {
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360., 740.));
        let detail = super::Detail {
            title: "An extremely long public chaser display name that wraps across rows".into(),
            body: "SPOTTER NETWORK  ·  5 min ago\nSTATIONARY\nVideo: Live status unknown".into(),
            stream: Some("https://www.youtube.com/@example/live".into()),
            image: None, link: None, camera: None, outlook: None, color: [0;4],
        };
        let mut choice = None;
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
            let _ = ctx.run_ui(input, |_| {
                assert!(super::camera_card(&ctx, &detail, &mut choice));
            });
        }
        assert!(choice.is_none());
        let frame = ctx.memory(|m| m.area_rect(egui::Id::new(Some("Camera details")))).unwrap();
        assert!(rect.contains_rect(frame), "{frame:?}");
        assert!(frame.top() >= 150., "clear stacked projection controls");
    }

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
    started: wxdata::clock::Instant,
}

impl DetailImage {
    pub fn new(request: u64, source: PhotoSource) -> Self {
        Self { request, source, texture: None, captured_at: None, started: wxdata::clock::Instant::now() }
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
    if detail.camera.is_some() || detail.body.starts_with("SPOTTER NETWORK") {
        return camera_card(ctx, detail, play_stream);
    }
    let max_height = (ctx.content_rect().height() - 154.0).max(220.0);
    popovers
        .card(ctx, "detail", egui::Window::new("Feature Details"))
        .open(&mut open)
        .frame(crate::ui::popover::glass_frame(ctx))
        .collapsible(false)
        .title_bar(false)
        // Preserve table width for non-outage products.
        .default_size(if outage_summary(&detail.body).is_some() {
            [420.0, 320.0]
        } else {
            [560.0, 420.0]
        })
        .max_size([560.0, max_height])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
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

// Keep the map interactive while viewing a still. A live player takes over from the card
// instead of stacking two overlapping windows on narrow screens.
fn camera_card(ctx: &egui::Context, detail: &Detail, play: &mut Option<String>) -> bool {
    use crate::ui::{a11y::Named as _, forecast_style as fs};
    use egui::{vec2, Align2, RichText, Stroke};
    use egui_phosphor::regular as ph;
    let screen = ctx.content_rect();
    let width = (screen.width() - 52.).clamp(155., 360.);
    // Narrow maps stack the 2D/3D switch below Warnings, over the usual close button.
    let narrow = screen.width() < 890.;
    let top = if narrow { 150. } else { 92. };
    let footer = if narrow { 184. } else { 102. };
    let height = (screen.height() - top - footer).max(125.);
    let mut keep = true;
    egui::Window::new("Camera details")
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_TOP, vec2(-12., top))
        .title_bar(false)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(fs::BASE)
                .stroke(Stroke::new(1., fs::EDGE))
                .corner_radius(13)
                .inner_margin(12),
        )
        .show(ctx, |ui| {
            fs::apply(ui);
            ui.set_width(width);
            let (provider, title) = detail
                .camera
                .as_ref()
                .map_or(("Spotter Network", detail.title.as_str()), |c| {
                    (c.provider.as_str(), c.site.as_str())
                });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}   {provider}", ph::VIDEO_CAMERA))
                        .color(fs::ACCENT)
                        .size(13.),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized([36., 36.], egui::Button::new(ph::X))
                        .named("Close camera")
                        .clicked()
                    {
                        keep = false;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .max_height(height - 36.)
                .show(ui, |ui| {
                    ui.label(RichText::new(title).size(18.).strong());
                    if let Some(camera) = &detail.camera {
                        if !camera.location.is_empty() {
                            fs::caption(ui, &camera.location);
                        }
                    }
                    if let Some(image) = &detail.image {
                        if let Some(tex) = &image.texture {
                            let size = tex.size_vec2();
                            ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(
                                        size * (ui.available_width() / size.x.max(1.)).min(1.),
                                    )
                                    .corner_radius(8),
                            );
                            if let Some(at) = image.captured_at {
                                let time = crate::timefmt::fmt_date_clock(at, None);
                                if (chrono::Utc::now() - at).num_minutes() >= 20 {
                                    ui.colored_label(fs::GOLD, format!("Stale image · {time}"));
                                } else {
                                    let label = match image.source {
                                        PhotoSource::Highway => "Provider update",
                                        PhotoSource::Webcam(_) | PhotoSource::Survey => "Captured",
                                    };
                                    fs::caption(ui, format!("{label} {time}"));
                                }
                            } else {
                                fs::caption(ui, "Capture time unavailable");
                            }
                        } else if image.started.elapsed().as_secs() < 20 {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                fs::caption(ui, "Requesting latest image…");
                            });
                        } else {
                            ui.colored_label(fs::GOLD, "Image unavailable · Reopen to retry");
                        }
                    }
                    let body = detail
                        .body
                        .strip_prefix("SPOTTER NETWORK  ·  ")
                        .unwrap_or(&detail.body);
                    fs::caption(ui, body.trim());
                    if let Some(url) = &detail.stream {
                        let youtube = wxdata::youtube::Target::parse(url);
                        let label = if matches!(
                            youtube,
                            Some(
                                wxdata::youtube::Target::Handle(_)
                                    | wxdata::youtube::Target::Channel(_)
                            )
                        ) {
                            "Open YouTube channel"
                        } else {
                            "Watch stream"
                        };
                        if fs::action(ui, ph::PLAY, label, true) {
                            *play = Some(url.clone());
                            keep = false;
                        }
                    }
                    if let Some((name, url)) = &detail.link {
                        let tx = url.starts_with(wxdata::dotcams::TXDOT_SNAPSHOT);
                        if detail.stream.as_ref() != Some(url)
                            && ui.button(if tx { "Open TxDOT" } else { name }).clicked()
                        {
                            let source = if tx {
                                "https://its.txdot.gov/its/"
                            } else {
                                url
                            };
                            if let Err(e) = crate::platform::open_url(source) {
                                log::warn!("Open camera provider failed: {e}");
                            }
                        }
                    }
                });
        });
    keep
}
