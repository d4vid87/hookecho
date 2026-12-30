//! National Overview upper-air overlay. Trace a steady wind analysis, not a forecast trajectory.
use super::RequestLane;
use crate::render::mercator::{world_to_lonlat, Camera};
use chrono::{DateTime, Utc};
use egui::{
    vec2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};
use std::{sync::Arc, time::Duration};
use wxdata::mrms::MrmsField;

pub(super) const LANE: RequestLane = RequestLane::Feed("Jet stream");
pub(super) const MAX_AGE: Duration = Duration::from_secs(16 * 3600);
const CUTOFF_KT: f32 = 70.;
const STEP: f32 = 6.;
const INK: Color32 = Color32::BLACK;

pub(super) struct JetStream {
    pub(super) run: DateTime<Utc>,
    u: MrmsField,
    v: MrmsField,
    projected: Option<(Camera, Rect, Paths)>,
}

#[derive(Clone, Copy)]
struct Wind {
    at: Pos2,
    dir: Vec2,
    kt: f32,
}

#[derive(Default)]
struct Paths {
    ribbons: Arc<Mesh>,
    lines: Vec<Vec<Wind>>,
}

pub(super) fn color(kt: f32) -> Color32 {
    let t = ((kt - CUTOFF_KT) / 80.).clamp(0., 1.);
    Color32::from_gray((212. + 43. * t) as u8)
}

impl JetStream {
    pub(super) fn new(run: DateTime<Utc>, u: MrmsField, v: MrmsField) -> Self {
        Self {
            run,
            u,
            v,
            projected: None,
        }
    }

    pub(super) fn current(&self) -> bool {
        (Utc::now() - self.run)
            .to_std()
            .is_ok_and(|age| age < MAX_AGE)
    }

    fn sample(&self, cam: Camera, rect: Rect, at: Pos2) -> Option<Wind> {
        let vp = (rect.width(), rect.height());
        let offset = at - rect.min;
        let world = cam.screen_to_world((offset.x, offset.y), vp);
        if !world.0.is_finite() || !(0.0..=1.0).contains(&world.1) {
            return None;
        }
        let (lon, lat) = world_to_lonlat(world.0.rem_euclid(1.), world.1);
        let east = self.u.sample_bilinear(lon, lat)?;
        let north = self.v.sample_bilinear(lon, lat)?;
        let kt = east.hypot(north) * (3600. / 1852.);
        if !kt.is_finite() || kt < CUTOFF_KT {
            return None;
        }
        let dir = if cam.bearing_deg == 0. && cam.pitch_deg == 0. && !cam.globe {
            vec2(east, -north).normalized()
        } else {
            let (x, y) =
                cam.heading_on_screen(world, f64::from(east.atan2(north).to_degrees()), vp);
            vec2(x, y)
        };
        (dir.length_sq() > 0.9).then_some(Wind { at, dir, kt })
    }

    // Start in the strongest winds, then fill the flanks. A low-res occupancy
    // grid keeps neighboring paths apart and bounds the work even on large displays.
    fn project(&self, cam: Camera, rect: Rect) -> Paths {
        let bounds = rect.expand(24.);
        let spacing: f32 = if rect.width() < 600. { 9. } else { 11. };
        let spacing = spacing.max((bounds.area() / 12_000.).sqrt())
            * (1. + ((cam.zoom as f32 - 5.) * 0.3).clamp(0., 3.));
        let cell = spacing * 0.5;
        let cols = (bounds.width() / cell).ceil() as usize + 3;
        let rows = (bounds.height() / cell).ceil() as usize + 3;
        let bin = |p: Pos2| {
            let d = (p - bounds.min) / cell;
            (d.y as usize + 1) * cols + d.x as usize + 1
        };
        let mut used = vec![false; rows * cols];
        let mut seeds = Vec::new();
        for y in (1..rows - 2).step_by(2) {
            for x in (1..cols - 2).step_by(2) {
                let p = bounds.min + vec2(x as f32, y as f32) * cell;
                if bounds.contains(p) {
                    if let Some(w) = self.sample(cam, rect, p) {
                        seeds.push(w);
                    }
                }
            }
        }
        seeds.sort_unstable_by(|a, b| b.kt.total_cmp(&a.kt));
        let mut lines = Vec::new();
        let mut mesh = Mesh::default();
        for seed in seeds {
            if used[bin(seed.at)] {
                continue;
            }
            let mut line = vec![seed];
            for sign in [-1., 1.] {
                let mut w = seed;
                for _ in 0..280 {
                    let step = sign * STEP;
                    let Some(mid) = self.sample(cam, rect, w.at + w.dir * (step * 0.5)) else {
                        break;
                    };
                    let p = w.at + mid.dir * step;
                    if !bounds.contains(p) || used[bin(p)] {
                        break;
                    }
                    let Some(next) = self.sample(cam, rect, p) else {
                        break;
                    };
                    if next.dir.dot(w.dir) < 0.7 {
                        break;
                    }
                    line.push(next);
                    w = next;
                }
                if sign < 0. {
                    line.reverse();
                }
            }
            if line.len() < 9 {
                continue;
            }
            for w in &line {
                let i = bin(w.at);
                for j in [i - cols, i, i + cols] {
                    used[j - 1..=j + 1].fill(true);
                }
            }
            ribbon(&mut mesh, &line);
            lines.push(line);
        }
        Paths {
            ribbons: Arc::new(mesh),
            lines,
        }
    }

    pub(super) fn draw(&mut self, p: &Painter, cam: Camera, rect: Rect, animate: bool) {
        if !self
            .projected
            .as_ref()
            .is_some_and(|(c, r, _)| *c == cam && *r == rect)
        {
            self.projected = Some((cam, rect, self.project(cam, rect)));
        }
        let Some((_, _, paths)) = &self.projected else {
            return;
        };
        if paths.lines.is_empty() {
            return;
        }
        p.add(Shape::mesh(paths.ribbons.clone()));
        let elapsed = if animate {
            p.ctx().request_repaint_after(Duration::from_millis(50));
            p.ctx().input(|i| i.time)
        } else {
            0.
        };
        for (i, line) in paths.lines.iter().enumerate() {
            let span = (line.len() - 1) as f32;
            let count = (span * STEP / 74.).round().max(1.);
            let speed = f64::from(line[line.len() / 2].kt) * 0.32;
            let phase = if animate {
                ((elapsed * speed / f64::from(STEP * span / count) + i as f64 * 0.618).fract())
                    as f32
            } else {
                0.5
            };
            for n in 0..count as usize {
                let u = (n as f32 + phase) * span / count;
                let j = (u as usize).min(line.len() - 2);
                let w = line[j];
                let at = w.at.lerp(line[j + 1].at, u.fract());
                let opacity = (u.min(span - u) / 3.).clamp(0., 1.);
                // Follow the projected samples around bends. Keep occasional
                // direction cues for still frames and reduced motion.
                let tint = color(w.kt);
                let mut head = at;
                for k in 0..4 {
                    let t = (u - (k + 1) as f32).max(0.);
                    let ix = t as usize;
                    let tail = line[ix].at.lerp(line[ix + 1].at, t.fract());
                    let alpha = opacity * (0.92 - k as f32 * 0.22);
                    p.line_segment([tail, head], Stroke::new(1.45, tint.gamma_multiply(alpha)));
                    head = tail;
                    if t == 0. { break; }
                }
                if !animate || (i + n) % 9 == 0 {
                    arrow(p, at, w.dir, tint, opacity);
                }
            }
        }
    }

    pub(super) fn speed_labels(
        &self,
        p: &Painter,
        rect: Rect,
        pressure: &[Rect],
        controls: &[Rect],
    ) -> Vec<Rect> {
        let mut taken: Vec<Rect> = Vec::new();
        let Some((_, _, paths)) = &self.projected else {
            return taken;
        };
        let limit = (rect.area() / 300_000.).round().clamp(1., 5.) as usize;
        for line in &paths.lines {
            if taken.len() == limit {
                break;
            }
            let label = |w: &Wind| Rect::from_center_size(w.at, vec2(57., 21.));
            let Some(w) = line
                .iter()
                .filter(|w| rect.shrink(45.).contains(w.at))
                .filter(|w| !taken.iter().any(|t| t.center().distance(w.at) < 260.))
                .filter(|w| {
                    !pressure
                        .iter()
                        .chain(controls)
                        .any(|t| label(w).expand(5.).intersects(*t))
                })
                .max_by(|a, b| a.kt.total_cmp(&b.kt))
            else {
                continue;
            };
            let r = label(w);
            let tint = color(w.kt);
            p.rect(r, 6., INK, Stroke::new(1., tint), StrokeKind::Inside);
            p.text(
                w.at,
                Align2::CENTER_CENTER,
                format!("{:.0} kt", w.kt),
                FontId::proportional(12.),
                tint,
            );
            taken.push(r.expand(3.));
        }
        taken
    }
}

// Each cross-section fades out from a fine spine to transparent edges.
fn ribbon(mesh: &mut Mesh, line: &[Wind]) {
    for (i, w) in line.iter().enumerate() {
        let fade = (i.min(line.len() - 1 - i) as f32 / 5.).min(1.);
        let core = ((w.kt - CUTOFF_KT) / 65.).clamp(0., 1.);
        let width = 0.35 + core * 0.35;
        let base = mesh.vertices.len() as u32;
        for (d, a) in [
            (-3., 0.),
            (-1., 0.035),
            (-width, 0.12),
            (width, 0.12),
            (1., 0.035),
            (3., 0.),
        ] {
            let col = color(w.kt).gamma_multiply(fade * a * (0.8 + 0.9 * core));
            mesh.colored_vertex(w.at + w.dir.rot90() * d, col);
        }
        if i > 0 {
            for j in base..base + 5 {
                mesh.add_triangle(j - 6, j - 5, j);
                mesh.add_triangle(j, j - 5, j + 1);
            }
        }
    }
}

pub(super) fn arrow(p: &Painter, at: Pos2, dir: Vec2, tint: Color32, opacity: f32) {
    let tail = at - dir * 5.;
    for (width, col) in [(4., INK), (1.9, tint)] {
        let stroke = Stroke::new(width, col.gamma_multiply(opacity));
        p.line_segment([at - dir * 17., at], stroke);
        for s in [-1., 1.] {
            p.line_segment([tail + dir.rot90() * s * 4., at], stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uniform(u: f32, v: f32) -> JetStream {
        let run = Utc::now() - chrono::Duration::hours(4);
        let field = |value| MrmsField {
            nx: 2,
            ny: 2,
            values: vec![value; 4],
            lon_west: -180.,
            lon_east: 180.,
            lat_north: 90.,
            lat_south: -90.,
            time: run,
        };
        JetStream::new(run, field(u), field(v))
    }

    #[test]
    fn jet_trails_are_neutral_and_brighten_with_speed() {
        for speed in [70., 100., 150.] {
            let c = color(speed);
            assert_eq!(c.r(), c.g());
            assert_eq!(c.g(), c.b());
        }
        assert!(color(70.).r() < color(150.).r());
        assert_eq!(color(150.), Color32::WHITE);
    }

    #[test]
    fn arrows_point_downwind_and_keep_real_speed_in_a_rotated_view() {
        let jet = uniform(30., 40.);
        let r = Rect::from_min_size(egui::pos2(3., 7.), vec2(500., 300.));
        let mut cam = Camera::at_lonlat(-90., 40., 5.);
        let w = jet.sample(cam, r, r.center()).unwrap();
        assert!((w.dir - vec2(0.6, -0.8)).length() < 0.001);
        assert!((w.kt - 97.19).abs() < 0.01);
        cam.set_orientation(38., 62.);
        let rotated = jet.sample(cam, r, r.center()).unwrap();
        assert!((rotated.kt - w.kt).abs() < 0.001);
        assert!((rotated.dir - w.dir).length() > 0.4);
        let paths = jet.project(cam, r);
        assert!(!paths.lines.is_empty());
        assert!(paths.ribbons.is_valid());
        for line in paths.lines {
            assert!(line
                .windows(2)
                .all(|p| (p[1].at - p[0].at).dot(p[0].dir) > 0.));
        }
    }

    #[test]
    fn labels_yield_to_controls_and_pressure_readings() {
        let mut jet = uniform(50., 0.);
        let map = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let cam = Camera::at_lonlat(-97., 38., 4.);
        let _ = egui::Context::default().run_ui(Default::default(), |ui| {
            let p = ui.painter();
            jet.draw(p, cam, map, false);
            let first = jet.speed_labels(p, map, &[], &[]);
            assert!(!first.is_empty());
            let moved = jet.speed_labels(p, map, &[], &first);
            assert!(!moved.is_empty());
            assert!(!moved.iter().any(|m| first.iter().any(|r| r.intersects(*m))));
            assert!(jet.speed_labels(p, map, &[map], &[]).is_empty());
        });
    }

    #[test]
    fn skips_slow_missing_or_expired_winds() {
        let r = Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 500.));
        let cam = Camera::at_lonlat(-90., 40., 4.);
        for jet in [
            uniform(36., 0.),
            uniform(f32::NAN, 40.),
            uniform(50., f32::NAN),
        ] {
            assert!(jet.project(cam, r).lines.is_empty());
        }
        let mut jet = uniform(36.1, 0.);
        assert!(!jet.project(cam, r).lines.is_empty());
        assert!(jet.current());
        jet.run -= chrono::Duration::hours(12);
        assert!(!jet.current());
    }
}
