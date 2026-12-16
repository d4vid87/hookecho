//! Professor Bolt. The bundled portrait has clear lenses so the eyes can blink.
//! Regenerate from the vector master with scripts/brand/bolt.sh.
use egui::{vec2, Color32, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions};

const PORTRAIT: &[u8] = include_bytes!("../../../data/professor-bolt.png");

/// Keep the texture only while the tour is open. Rasterize at the actual display
/// size so the fine frames stay legible even on the 38-point lesson avatar.
#[derive(Default)]
pub(super) struct Professor {
    texture: Option<TextureHandle>,
}

impl Professor {
    pub(super) fn draw(&mut self, p: &Painter, center: Pos2, size: f32, t: f32) {
        let pixels = (size * p.pixels_per_point()).round().clamp(1., 360.) as usize;
        if self
            .texture
            .as_ref()
            .is_some_and(|tex| tex.size()[0] != pixels)
        {
            self.texture = None;
        }
        let texture = self.texture.get_or_insert_with(|| {
            let image = crate::image_load::decode(PORTRAIT).expect("bundled Professor Bolt PNG");
            let image = image::imageops::resize(
                &image,
                pixels as u32,
                pixels as u32,
                image::imageops::FilterType::Triangle,
            );
            p.ctx().load_texture(
                "Professor Bolt",
                egui::ColorImage::from_rgba_unmultiplied([pixels; 2], image.as_raw()),
                TextureOptions::LINEAR,
            )
        });

        // Coordinates match the 200 x 200 viewBox in assets/brand/professor-bolt.svg.
        let scale = size / 200.;
        let center = center + vec2(0., 2.5 * scale * (t * 2.).sin());
        let rect = Rect::from_center_size(center, vec2(size, size));
        p.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );

        let ink = Color32::from_rgb(26, 33, 48);
        let blink = t > 0. && (t + 0.9) % 5.4 < 0.135;
        for x in [80., 123.] {
            let eye = rect.min + vec2(x, 80.) * scale;
            if blink {
                let dx = vec2(6.3 * scale, 0.);
                p.line_segment([eye - dx, eye + dx], Stroke::new(4. * scale, ink));
            } else {
                p.add(Shape::ellipse_filled(eye, vec2(6.3, 9.) * scale, ink));
                p.circle_filled(eye + vec2(1., -3.5) * scale, 2.4 * scale, Color32::WHITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn professor_has_transparent_margins_and_clear_lenses_for_animated_eyes() {
        let image = crate::image_load::decode(PORTRAIT).unwrap();
        assert_eq!(image.dimensions(), (360, 360));
        assert_eq!(image.get_pixel(0, 0)[3], 0);
        for x in [144, 221] {
            let [r, g, _, a] = image.get_pixel(x, 144).0;
            assert!(r > 220 && g > 190 && a == 255);
        }
    }
}
