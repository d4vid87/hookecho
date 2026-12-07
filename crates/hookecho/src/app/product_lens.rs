//! A movable alternate-product radar view keyed to the sweep painted beneath it.
use super::super::HookEchoApp;
use super::closest_cut;
use crate::colormap::ColorTable;
use crate::render::mercator::{world_to_lonlat, Camera};
use crate::ui::a11y::Named as _;
use chrono::{DateTime, TimeDelta, Utc};
use egui::{Color32, Pos2, Rect, Vec2};
use std::sync::{mpsc, Arc};
use wxdata::level2::{self, BinnedSweep, Moment};

const SIDE: usize = 96;

pub(super) struct ProductLens {
    pane: usize,
    center: Vec2,
    moment: Moment,
    scan: Option<LensScan>,
    keyboard_motion: Vec2,
}

struct LensScan {
    token: u64,
    base_at: DateTime<Utc>,
    lens_at: Option<DateTime<Utc>>,
    preparation: Option<Job<anyhow::Result<Arc<BinnedSweep>>>>,
    sweep: Option<Arc<BinnedSweep>>,
    palette: ColorTable,
    picture: Option<Job<(SampleArea, egui::ColorImage)>>,
    texture: Option<(SampleArea, egui::TextureHandle)>,
    failed: bool,
}

struct Job<T> {
    result: mpsc::Receiver<T>,
    abort: futures_util::future::AbortHandle,
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) { self.abort.abort(); }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SampleArea {
    camera: Camera,
    viewport: (f32, f32),
    center: Vec2,
    radius: f32,
}

impl SampleArea {
    fn point(self, column: usize, row: usize) -> Option<(f64, f64)> {
        let unit = |index| 2.0 * (index as f32 + 0.5) / SIDE as f32 - 1.0;
        let offset = egui::vec2(unit(column), unit(row));
        if offset.length_sq() > 0.96 { return None; }
        let px = self.center + offset * self.radius;
        let world = self.camera.screen_to_world((px.x, px.y), self.viewport);
        world.0.is_finite().then(|| world_to_lonlat(world.0, world.1))
    }
}

fn paint_texture(painter: &egui::Painter, hit: Rect, area: SampleArea, sampled: SampleArea, texture: &egui::TextureHandle) {
    // Old pixels still refer to the same places when the lens moves. Reproject their UVs
    // inside the moving circle; the transparent border leaves the newly exposed area blank.
    let mut mesh = egui::Mesh::with_texture(texture.id());
    let vertex = |position: Pos2| {
        let px = area.center + (position - hit.center());
        let world = area.camera.screen_to_world((px.x, px.y), area.viewport);
        let (x, y) = sampled.camera.world_to_screen(world, sampled.viewport);
        egui::epaint::Vertex {
            pos: position,
            uv: Pos2::new(0.5 + (x - sampled.center.x) / (sampled.radius * 2.0),
                0.5 + (y - sampled.center.y) / (sampled.radius * 2.0)),
            color: Color32::WHITE,
        }
    };
    mesh.vertices.push(vertex(hit.center()));
    const SIDES: u32 = 48;
    for side in 0..SIDES {
        let angle = side as f32 * std::f32::consts::TAU / SIDES as f32;
        mesh.vertices.push(vertex(hit.center() + egui::Vec2::angled(angle) * area.radius));
        mesh.add_triangle(0, side + 1, (side + 1) % SIDES + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn sample_color(area: SampleArea, sweep: &BinnedSweep, palette: &ColorTable, column: usize, row: usize) -> Color32 {
    let Some((lon, lat)) = area.point(column, row) else { return Color32::TRANSPARENT; };
    let Some(sample) = sweep.sample_at(lon, lat) else { return Color32::from_rgb(22, 31, 42); };
    if sample.folded {
        let [r, g, b] = palette.rf;
        return Color32::from_rgb(r, g, b);
    }
    sample.value.and_then(|v| palette.sample(v))
        .map_or(Color32::from_rgb(22, 31, 42), |[r, g, b, _]| Color32::from_rgb(r, g, b))
}

async fn rasterize(area: SampleArea, sweep: Arc<BinnedSweep>, palette: ColorTable) -> anyhow::Result<egui::ColorImage> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        wxdata::task::blocking(move || {
            egui::ColorImage::new([SIDE; 2], (0..SIDE * SIDE)
                .map(|index| sample_color(area, &sweep, &palette, index % SIDE, index / SIDE)).collect())
        }).await
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut pixels = Vec::with_capacity(SIDE * SIDE);
        for row in 0..SIDE {
            pixels.extend((0..SIDE).map(|column| sample_color(area, &sweep, &palette, column, row)));
            if row % 16 == 15 { wxdata::task::yield_now().await; }
        }
        Ok(egui::ColorImage::new([SIDE; 2], pixels))
    }
}

impl ProductLens {
    fn new(pane: usize, moment: Moment) -> Self {
        Self { pane, center: egui::vec2(0.5, 0.46), moment, scan: None, keyboard_motion: Vec2::ZERO }
    }

    fn footprint(&self, pane: usize, rect: Rect) -> Option<(Pos2, f32)> {
        if self.pane != pane || rect.width() < 180.0 || rect.height() < 210.0 { return None; }
        let radius = (rect.width().min(rect.height()) * 0.18).clamp(48.0, 96.0);
        let inset = rect.shrink(radius + 4.0);
        let center = Pos2::new(
            egui::lerp(rect.x_range(), self.center.x).clamp(inset.left(), inset.right()),
            egui::lerp(rect.y_range(), self.center.y).clamp(inset.top(), inset.bottom()),
        );
        Some((center, radius))
    }
}

impl HookEchoApp {
    pub(in crate::app) fn handle_product_lens_keys(&mut self, ctx: &egui::Context) {
        let Some(lens) = self.radar_comparison.lens.as_mut().filter(|lens| lens.pane == self.active) else { return; };
        let id = egui::Id::new(("product_lens", lens.pane));
        if !ctx.memory(|memory| memory.has_focus(id)) { return; }
        let (motion, close) = ctx.input_mut(|input| {
            let mut step = |key| if input.consume_key(egui::Modifiers::NONE, key) { 1.0 } else { 0.0 };
            let motion = egui::vec2(step(egui::Key::ArrowRight) - step(egui::Key::ArrowLeft),
                step(egui::Key::ArrowDown) - step(egui::Key::ArrowUp)) * 14.0;
            (motion, input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        });
        if close {
            self.radar_comparison.lens = None;
            ctx.memory_mut(|memory| memory.surrender_focus(id));
        } else {
            lens.keyboard_motion = motion;
        }
    }

    pub(in crate::app) fn product_lens_controls(&mut self, ui: &mut egui::Ui) {
        let pane = self.active;
        let view = &self.views[pane];
        if self.radar_comparison.lens.is_none()
            && (!view.show_radar || view.moment != Moment::Reflectivity || view.custom_product.is_some()) {
            return;
        }
        ui.strong("Product lens");
        ui.horizontal_wrapped(|ui| {
            for (moment, label) in [
                (Moment::Velocity, "Velocity lens"),
                (Moment::CorrelationCoefficient, "Correlation lens"),
            ] {
                let current = self.radar_comparison.lens.as_ref().is_some_and(|lens| lens.moment == moment);
                if ui.selectable_label(current, label).named(label).clicked() {
                    let center = self.radar_comparison.lens.as_ref().map(|lens| lens.center);
                    self.radar_comparison.lens = (!current).then(|| {
                        let mut lens = ProductLens::new(pane, moment);
                        if let Some(center) = center { lens.center = center; }
                        lens
                    });
                    ui.close();
                }
            }
        });
    }

    pub(in crate::app) fn lens_contains(&self, pane: usize, rect: Rect, pos: Pos2) -> bool {
        self.radar_comparison.lens.as_ref().and_then(|lens| lens.footprint(pane, rect))
            .is_some_and(|(center, radius)| Rect::from_center_size(center, Vec2::splat(radius * 2.0)).contains(pos))
    }

    pub(in crate::app) fn paint_product_lens(&mut self, ui: &mut egui::Ui, pane: usize, rect: Rect, camera: Camera) {
        let Some(mut lens) = self.radar_comparison.lens.take() else { return; };
        if lens.pane != self.active { return; }
        let Some((center, radius)) = lens.footprint(pane, rect) else {
            self.radar_comparison.lens = Some(lens);
            return;
        };
        let view = &self.views[pane];
        if !view.show_radar || view.moment != Moment::Reflectivity || view.custom_product.is_some()
            || view.timeline.forecast_hour().is_some() || camera.globe || camera.pitch_deg > 0.0 {
            return;
        }
        if self.radar_only_active() || self.radar_blink_holds(pane) {
            lens.scan = None;
            self.radar_comparison.lens = Some(lens);
            return;
        }
        let hit = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        let action = ui.interact(hit, egui::Id::new(("product_lens", pane)), egui::Sense::click_and_drag())
            .named("Move product lens").on_hover_text("Drag to move · focus and use arrow keys")
            .on_hover_cursor(egui::CursorIcon::Grab);
        if action.clicked() || action.drag_started() {
            action.request_focus();
            ui.ctx().request_repaint();
        }
        if action.has_focus() {
            ui.memory_mut(|memory| memory.set_focus_lock_filter(action.id, egui::EventFilter {
                horizontal_arrows: true, vertical_arrows: true, escape: true, ..Default::default()
            }));
        }
        let close = Rect::from_center_size(hit.right_top() + egui::vec2(-4.0, 4.0), Vec2::splat(34.0));
        let dismiss = ui.interact(close, egui::Id::new(("close_product_lens", pane)), egui::Sense::click())
            .named("Close product lens");
        if dismiss.clicked() {
            return;
        }
        let motion = action.drag_delta() + std::mem::take(&mut lens.keyboard_motion);
        if motion != Vec2::ZERO {
            let extent = rect.shrink(radius + 4.0);
            let next = (center + motion).clamp(extent.min, extent.max) - rect.min;
            lens.center = egui::vec2(next.x / rect.width(), next.y / rect.height());
            ui.ctx().request_repaint();
        }
        let (center, radius) = lens.footprint(pane, rect).expect("visible lens");
        let area = SampleArea { camera, viewport: (rect.width(), rect.height()), center: center - rect.min, radius };
        let token = view.painted_frame_details().and_then(|frame| frame["token"].as_u64());
        let valid = token.filter(|_| self.station_measurement_is_painted(pane));
        if lens.scan.as_ref().is_some_and(|scan| Some(scan.token) != valid) { lens.scan = None; }
        if lens.scan.is_none() {
            if let Some((token, base_at)) = valid.zip(view.presented_time()) {
                lens.scan = self.start_lens_scan(pane, lens.moment, token, base_at, ui.ctx());
            }
        }

        let painter = ui.painter().with_clip_rect(rect);
        let hit = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        if let Some(scan) = lens.scan.as_mut() {
            scan.update_picture(self, ui.ctx(), area);
            if let Some((sampled, texture)) = scan.texture.as_ref() {
                if *sampled == area {
                    painter.image(texture.id(), hit, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                } else {
                    paint_texture(&painter, hit, area, *sampled, texture);
                }
            }
        }
        painter.circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::from_rgb(165, 221, 255)));
        painter.circle_filled(close.center(), 15.0, Color32::from_rgb(22, 31, 42));
        painter.text(close.center(), egui::Align2::CENTER_CENTER, "×", egui::FontId::proportional(21.0), Color32::WHITE);
        let product = if lens.moment == Moment::Velocity { "Velocity" } else { "Correlation" };
        let caption = match lens.scan.as_ref() {
            Some(scan) => format!("REF {} UTC\n{product} {}", scan.base_at.format("%H:%M:%S"),
                scan.lens_at.map_or_else(|| "unavailable".into(), |at| format!("{} UTC{}", at.format("%H:%M:%S"),
                    if scan.failed { " · unavailable" } else if scan.texture.as_ref().is_none_or(|(sampled, _)| *sampled != area)
                        { " · preparing" } else { "" }))),
            None => format!("{product} · waiting for painted reflectivity"),
        };
        let font = egui::FontId::proportional(11.0);
        let text = painter.layout_no_wrap(caption.clone(), font, Color32::WHITE);
        let label_pos = Pos2::new(center.x - text.size().x / 2.0, hit.bottom() - 9.0);
        let label_rect = Rect::from_min_size(label_pos, text.size()).expand(4.0);
        let label = ui.interact(label_rect, egui::Id::new(("product_lens_times", pane)), egui::Sense::hover());
        label.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &caption));
        crate::ui::a11y::record_target(&label, &caption);
        painter.rect_filled(label_rect, 4.0, Color32::from_rgb(22, 31, 42));
        painter.galley(label_pos, text, Color32::WHITE);
        self.radar_comparison.lens = Some(lens);
    }

    fn start_lens_scan(&self, pane: usize, moment: Moment, token: u64, base_at: DateTime<Utc>, ctx: &egui::Context) -> Option<LensScan> {
        let view = &self.views[pane];
        let volume = view.volume.as_ref()?;
        let elevation = *volume.elevations.get(view.tilt)?;
        let palette = view.appearance.table(&self.palettes, moment, self.settings.theme).clone();
        let mut state = LensScan { token, base_at, lens_at: None, preparation: None, sweep: None,
            palette, picture: None, texture: None, failed: false };
        let Some((_, tilt, cut)) = closest_cut(volume, moment, elevation, base_at)
            .filter(|(_, _, cut)| (cut.elevation_deg - elevation).abs() < 0.15)
            else { return Some(state); };
        let Some(actual) = volume.observation_time(moment, tilt, Some(cut.ended_at_ms))
            .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))
            .filter(|actual| (*actual - base_at).abs() <= TimeDelta::minutes(2))
            else { return Some(state); };
        state.lens_at = Some(actual);
        let precision = view.appearance.precision;
        let key = (moment, tilt, false, Some(cut.ended_at_ms), precision);
        if let Some(cached) = volume.shared_cached_sweep(key) {
            state.sweep = Some(cached);
        } else {
            let scan = Arc::clone(&volume.scan);
            let object = volume.name.clone();
            let repaint = ctx.clone();
            let (tx, result) = mpsc::channel();
            let abort = self.spawner.spawn_abortable(async move {
                let response = level2::prepare_display(scan, moment, tilt, false, key.3, precision, object).await.map(Arc::new);
                let _ = tx.send(response);
                repaint.request_repaint();
            });
            state.preparation = Some(Job { result, abort });
        }
        Some(state)
    }
}

impl LensScan {
    fn update_picture(&mut self, app: &HookEchoApp, ctx: &egui::Context, area: SampleArea) {
        if let Some(job) = &self.preparation {
            match job.result.try_recv() {
                Ok(Ok(sweep)) => { self.sweep = Some(sweep); self.preparation = None; }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => { self.failed = true; self.preparation = None; }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(job) = &self.picture {
            match job.result.try_recv() {
                Ok((sampled, image)) => {
                    self.picture = None;
                    if sampled == area {
                        if let Some((old, texture)) = self.texture.as_mut() {
                            texture.set(image, egui::TextureOptions::NEAREST);
                            *old = sampled;
                        } else {
                            self.texture = Some((sampled, ctx.load_texture("product lens", image, egui::TextureOptions::NEAREST)));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => { self.failed = true; self.picture = None; }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.failed || self.picture.is_some() || self.texture.as_ref().is_some_and(|(sampled, _)| *sampled == area) { return; }
        let Some(sweep) = self.sweep.as_ref().map(Arc::clone) else { return; };
        let palette = self.palette.clone();
        let repaint = ctx.clone();
        let (tx, result) = mpsc::channel();
        let abort = app.spawner.spawn_abortable(async move {
            if let Ok(image) = rasterize(area, sweep, palette).await { let _ = tx.send((area, image)); }
            repaint.request_repaint();
        });
        self.picture = Some(Job { result, abort });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_pixels_align_to_the_base_camera_and_leave_corners_transparent() {
        let camera = Camera::at_lonlat(-97.0, 32.0, 9.0);
        let area = SampleArea { camera, viewport: (900.0, 600.0), center: egui::vec2(450.0, 300.0), radius: 80.0 };
        assert!(area.point(0, 0).is_none());
        let center = area.point(SIDE / 2, SIDE / 2).unwrap();
        assert!((center.0 + 97.0).abs() < 0.005);
        assert!((center.1 - 32.0).abs() < 0.005);
        assert!(area.point(SIDE / 2 + 10, SIDE / 2).unwrap().0 > center.0);
    }
}
