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
    let texture = ctx.load_texture(
        name,
        ColorImage::from_rgb(size, rgb.as_raw()),
        TextureOptions::LINEAR,
    );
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
