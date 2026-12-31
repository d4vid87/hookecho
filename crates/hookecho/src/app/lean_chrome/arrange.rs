//! A moved control keeps its ordinary widget code, including popup anchors,
//! keyboard shortcuts and hit testing. Never move the underlying map layer.
use egui::{Rect, Ui};

#[cfg(target_arch = "wasm32")]
use egui::{emath::TSTransform, Context, Id, LayerId};

#[cfg(target_arch = "wasm32")]
pub(crate) fn placement(name: &str, rect: Rect) -> Option<TSTransform> {
    let scale = super::react::place(name, rect.left(), rect.top(), rect.width(), rect.height());
    if scale <= 0. || !scale.is_finite() {
        return None;
    }
    let offset = egui::vec2(super::react::placed_x(), super::react::placed_y());
    Some(TSTransform::new(offset - rect.min.to_vec2() * scale, scale))
}

/// Panels that can reflow use the full slot in egui coordinates.
#[cfg(target_arch = "wasm32")]
pub(crate) fn dock_region(name: &str) -> Option<Rect> {
    use super::react;
    if !react::wants_scan() || react::place(name, 0., 0., 1., 1.) <= 0. {
        return None;
    }
    let rect = Rect::from_min_size(
        egui::pos2(react::placed_x(), react::placed_y()),
        egui::vec2(react::placed_width(), react::placed_height()),
    );
    (rect.is_positive() && rect.is_finite()).then_some(rect)
}

/// Existing floating panels already have a dedicated layer. Reset its transform
/// when a profile is restored, the window narrows, or a different panel opens.
#[cfg(target_arch = "wasm32")]
pub(in crate::app) fn panel(ctx: &Context, name: &str, response: &egui::Response) -> Rect {
    layer(
        ctx,
        name,
        response.layer_id,
        response.rect,
        TSTransform::IDENTITY,
    )
}

#[cfg(target_arch = "wasm32")]
pub(super) fn layer(ctx: &Context, name: &str, id: LayerId, r: Rect, base: TSTransform) -> Rect {
    let transform = placement(name, base * r).unwrap_or_default() * base;
    if ctx.layer_transform_to_global(id).unwrap_or_default() != transform {
        ctx.set_transform_layer(id, transform);
    }
    transform * r
}

/// Only break a control out of its normal flow when it has an override.
/// In particular, a station field may also be moved independently of its group.
pub(super) fn control<R>(
    ui: &mut Ui,
    name: &str,
    r: Rect,
    draw: impl FnOnce(&mut Ui, Rect) -> R,
) -> R {
    #[cfg(target_arch = "wasm32")]
    {
        let ctx = ui.ctx();
        let parent = ctx
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        if let Some(moved) = placement(name, parent * r) {
            // Reflow the slot on edge drags. Keep the widget's text and icons
            // uniformly scaled even when the slot has a new aspect ratio.
            let transform = moved * parent;
            let size = egui::vec2(super::react::placed_width(), super::react::placed_height())
                / transform.scaling;
            let r = if size.x > 0. && size.y > 0. && size.is_finite() {
                Rect::from_min_size(r.min, size)
            } else {
                r
            };
            let opacity = super::react::placed_opacity();
            let mut result = None;
            let mut draw = Some(draw);
            floating(ctx, name, r, transform, &mut |ui, rect| {
                ui.multiply_opacity(opacity);
                result = Some(draw.take().unwrap()(ui, rect));
            });
            return result.unwrap();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = name;
    draw(ui, r)
}

// One copy of Area::show in the web binary regardless of widget type.
#[cfg(target_arch = "wasm32")]
#[inline(never)]
fn floating(
    ctx: &Context,
    name: &str,
    r: Rect,
    transform: TSTransform,
    draw: &mut dyn FnMut(&mut Ui, Rect),
) {
    let area = egui::Area::new(Id::new(("radar control", name)))
        .fixed_pos(egui::Pos2::ZERO)
        .constrain(false)
        .fade_in(false)
        .default_size(r.size())
        .order(egui::Order::Middle);
    ctx.set_transform_layer(
        area.layer(),
        transform * TSTransform::from_translation(r.min.to_vec2()),
    );
    area.show(ctx, |child| {
        child.set_min_size(r.size());
        child.set_max_size(r.size());
        let rect = Rect::from_min_size(child.min_rect().min, r.size());
        child.painter().rect_filled(rect, 6, egui::Color32::BLACK);
        draw(child, rect)
    });
}

// Slots are published before the radar is measured. Never reuse an old rectangle
// when a panel closes, the map is maximized or the user switches to a phone view.
pub(in crate::app) fn native_slot(ctx:&egui::Context,name:&str)->Option<Rect>{
    let pass=ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64,Rect)>(egui::Id::new(("native slot",name))))
        .filter(|(n,_)|*n==pass).map(|(_,rect)|rect)
}
