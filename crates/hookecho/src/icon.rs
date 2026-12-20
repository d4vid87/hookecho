//! HookEcho's in-app mark and native launcher artwork. Regenerate both with
//! `scripts/brand/icons.sh`. The web viewer only needs the small in-app mark.

use std::sync::OnceLock;

/// The 256 px master, decoded once per process.
///
/// ponytail: decoded eagerly on first use and kept for the process — it is ~256 KB of RGBA, and
/// the alternative (decode per call) would re-run the PNG decoder for every tray repaint.
fn master() -> &'static image::RgbaImage {
    static MASTER: OnceLock<image::RgbaImage> = OnceLock::new();
    MASTER.get_or_init(|| {
        image::load_from_memory(include_bytes!("../data/logo.png"))
            .expect("bundled logo.png decodes")
            .to_rgba8()
    })
}

/// Render the logo as `size × size` RGBA8 (row-major, straight alpha).
pub fn rgba(size: usize) -> Vec<u8> {
    resize(master(), size)
}

fn resize(m: &image::RgbaImage, size: usize) -> Vec<u8> {
    let size = size.max(1) as u32;
    if m.width() == size && m.height() == size {
        return m.as_raw().clone();
    }
    // Lanczos3 down, which is what the small launcher sizes are; it is also fine on the rare
    // upscale past 256 (`--headless-icon 512`), just soft.
    image::imageops::resize(m, size, size, image::imageops::FilterType::Lanczos3).into_raw()
}

/// The 64px window icon.
pub fn icon_data() -> egui::IconData {
    let size = 64;
    egui::IconData {
        rgba: rgba(size),
        width: size as u32,
        height: size as u32,
    }
}

/// The social profile mark, rendered beside the app name on any theme.
///
/// The handle lives in egui's own temp store keyed by size, which is already the right lifetime:
/// it dies with the context.
pub fn texture(ctx: &egui::Context, size: usize) -> egui::TextureHandle {
    let id = egui::Id::new(("app_logo_tex", size));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let mark = image::load_from_memory(include_bytes!("../data/mark.png"))
        .expect("bundled mark.png decodes")
        .into_rgba8();
    let img = egui::ColorImage::from_rgba_unmultiplied([size, size], &resize(&mark, size));
    let t = ctx.load_texture("app_logo", img, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_app_mark_is_transparent_and_cached_per_size() {
        let mark = image::load_from_memory(include_bytes!("../data/mark.png"))
            .unwrap()
            .into_rgba8();
        assert_eq!(mark.dimensions(), (128, 128));
        assert_eq!(mark.get_pixel(0, 0)[3], 0);
        assert_eq!(mark.get_pixel(64, 64)[3], 255);
        let ctx = egui::Context::default();
        let header = texture(&ctx, 64);
        assert_eq!(header.size(), [64, 64]);
        assert_eq!(header.id(), texture(&ctx, 64).id());
        assert_ne!(header.id(), texture(&ctx, 128).id());
    }

    #[test]
    fn renders_the_mark_at_any_size() {
        for s in [16usize, 64, 256] {
            let px = rgba(s);
            assert_eq!(px.len(), s * s * 4, "{s}px buffer is RGBA8");
            // And something in the middle is opaque and colored, i.e. the decode produced the
            // mark rather than an empty buffer.
            let mid = ((s / 2) * s + s / 2) * 4;
            assert_eq!(px[mid + 3], 255, "{s}px centre is opaque");
        }
    }
}
