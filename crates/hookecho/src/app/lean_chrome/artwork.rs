//! Native apps bundle the gallery. The web shell caches the same hashed JPEGs
//! offline, while the viewer only decodes an image once it becomes visible.
use egui::{ColorImage, Context, Id, TextureHandle, TextureOptions, Ui};

pub(super) fn image(ui: &Ui, name: &'static str) -> Option<TextureHandle> {
    let id = Id::new(("interface artwork", name));
    if let Some(texture) = ui.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(texture);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let bytes: &[u8] = match name {
            "wordmark" => include_bytes!("../../../data/interfaces/wordmark.jpg"),
            "live" => include_bytes!("../../../data/interfaces/live.jpg"),
            "archive" => include_bytes!("../../../data/interfaces/archive.jpg"),
            "console" => include_bytes!("../../../data/interfaces/console.jpg"),
            "sweep" => include_bytes!("../../../data/interfaces/sweep.jpg"),
            "brief" => include_bytes!("../../../data/interfaces/brief.jpg"),
            "pulse" => include_bytes!("../../../data/interfaces/pulse.jpg"),
            "dispatch" => include_bytes!("../../../data/interfaces/dispatch.jpg"),
            "places" => include_bytes!("../../../data/interfaces/places.jpg"),
            "scope" => include_bytes!("../../../data/interfaces/scope.jpg"),
            "column" => include_bytes!("../../../data/interfaces/column.jpg"),
            "current" => include_bytes!("../../../data/interfaces/current.jpg"),
            "cove" => include_bytes!("../../../data/interfaces/cove.jpg"),
            "arc" => include_bytes!("../../../data/interfaces/arc.jpg"),
            "beacon" => include_bytes!("../../../data/interfaces/beacon.jpg"),
            "reel" => include_bytes!("../../../data/interfaces/reel.jpg"),
            "tandem" => include_bytes!("../../../data/interfaces/tandem.jpg"),
            "almanac" => include_bytes!("../../../assets/almanac.jpg"),
            _ => return None,
        };
        decode(ui.ctx(), id, name, bytes)
    }

    #[cfg(target_arch = "wasm32")]
    {
        // Reserve the slot before yielding. A gallery repaint cannot enqueue
        // another request while the first is pending.
        let key = id.with("request");
        if !ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
            ui.data_mut(|d| d.insert_temp(key, true));
            let ctx = ui.ctx().clone();
            wasm_bindgen_futures::spawn_local(async move {
                if fetch(&ctx, id, name).await.is_none() {
                    // Allow another attempt after a transient connection loss.
                    crate::fonts::sleep_ms(30_000).await;
                    ctx.data_mut(|d| d.remove::<bool>(key));
                }
                ctx.request_repaint();
            });
        }
        None
    }
}

fn decode(ctx: &Context, id: Id, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let rgb = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .ok()?
        .to_rgb8();
    let size = [rgb.width() as usize, rgb.height() as usize];
    let mut image = ColorImage::from_rgb(size, rgb.as_raw());
    if name == "wordmark" {
        // The artwork is on black. Fade its dark background into the current
        // theme, keeping the original premultiplied colors of the radar glow.
        for pixel in &mut image.pixels {
            let [r, g, b, _] = pixel.to_array();
            let alpha = r.max(g).max(b).saturating_mul(3);
            *pixel = egui::Color32::from_rgba_premultiplied(r, g, b, alpha);
        }
    }
    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

#[cfg(target_arch = "wasm32")]
async fn fetch(ctx: &Context, id: Id, name: &str) -> Option<TextureHandle> {
    let urls = js_sys::Reflect::get(&js_sys::global(), &"__interfaceUrls".into()).ok()?;
    let path = js_sys::Reflect::get(&urls, &name.into())
        .ok()?
        .as_string()?;
    let origin = web_sys::window()?.location().origin().ok()?;
    let response = reqwest::get(format!("{origin}{path}")).await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    decode(ctx, id, name, &response.bytes().await.ok()?)
}

// The console sheet uses 112px cells in row-major order. Half-texel insets
// keep adjacent icons out of the sample when a map is scaled to fractional DPI.
#[derive(Clone, Copy)]
pub(super) enum Tile {
    // Retain the original sheet offsets for the remaining map and station art.
    Flat = 10,
    Raised = 11,
    Lightning = 20,
}

impl Tile {
    pub(super) fn paint(self, ui: &Ui, rect: egui::Rect) -> bool {
        let Some(sheet) = image(ui, "console") else {
            return false;
        };
        self.draw(ui, &sheet, rect, egui::Color32::WHITE);
        true
    }

    pub(super) fn draw(
        self,
        ui: &Ui,
        sheet: &TextureHandle,
        rect: egui::Rect,
        tint: egui::Color32,
    ) {
        let i = self as usize;
        let center = egui::pos2(((i % 7) as f32 + 0.5) / 7., ((i / 7) as f32 + 0.5) / 3.);
        let uv = egui::Rect::from_center_size(center, egui::vec2(1. / 7., 1. / 3.) * (111. / 112.));
        let corners = match self {
            Self::Flat => egui::CornerRadius {
                nw: 19,
                sw: 19,
                ne: 0,
                se: 0,
            },
            Self::Raised => egui::CornerRadius {
                ne: 19,
                se: 19,
                nw: 0,
                sw: 0,
            },
            Self::Lightning => egui::CornerRadius {
                nw: 16,
                sw: 16,
                ne: 0,
                se: 0,
            },
        };
        ui.painter()
            .add(egui::epaint::RectShape::filled(rect, corners, tint).with_texture(sheet.id(), uv));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn console_sheet_is_complete_and_cached() {
        let ctx = Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let wordmark = image(ui, "wordmark").unwrap();
            assert_eq!(wordmark.size(), [480, 180]);
            assert_eq!(image(ui, "live").unwrap().size(), [300, 102]);
            assert_eq!(image(ui, "archive").unwrap().size(), [300, 102]);
            let sheet = image(ui, "console").unwrap();
            assert_eq!(sheet.size(), [7 * 112, 3 * 112]);
            assert_eq!(image(ui, "console").unwrap().id(), sheet.id());
            assert_eq!(Tile::Flat as usize, 10);
            assert_eq!(Tile::Raised as usize, 11);
            assert_eq!(Tile::Lightning as usize, 20);
        });
    }
}
