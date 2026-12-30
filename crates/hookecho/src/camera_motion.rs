//! Time-based wheel zoom and drag inertia. Touch pinch remains a direct camera operation.
use crate::render::mercator::{Camera, MAX_ZOOM};

#[derive(Debug, Default)]
pub struct Motion {
    zoom_impulses: Vec<ZoomImpulse>,
    box_flight: Option<BoxFlight>,
    velocity: (f32, f32),
    dragging: bool,
    fresh_input: bool,
    last_drag_move: Option<f64>,
    expected: Option<Camera>,
    viewport: Option<(f32, f32)>,
}

#[derive(Debug)]
struct ZoomImpulse {
    remaining: f64,
    velocity: f64,
    anchor: (f32, f32),
}

#[derive(Debug)]
struct BoxFlight {
    start: Camera,
    target: Camera,
    elapsed: f64,
}

impl Motion {
    pub fn active(&self) -> bool {
        self.box_flight.is_some() || self.zoom_impulses.iter().any(|impulse| impulse.remaining.abs() > 1e-5)
            || (!self.dragging && self.velocity.0.hypot(self.velocity.1) >= 8.0)
    }

    pub fn cancel(&mut self) {
        self.box_flight = None;
        self.zoom_impulses.clear();
        self.velocity = (0.0, 0.0);
        self.dragging = false;
        self.fresh_input = false;
        self.last_drag_move = None;
        self.expected = None;
    }

    /// An externally placed camera, projection change, or resized pane takes precedence.
    pub fn sync(&mut self, cam: &Camera, vp: (f32, f32)) {
        if self
            .expected
            .is_some_and(|e| e.center != cam.center || e.zoom != cam.zoom || e.globe != cam.globe || e.pitch_deg != cam.pitch_deg || e.bearing_deg != cam.bearing_deg)
            || self.viewport.is_some_and(|old| old != vp)
        {
            self.cancel();
        }
        self.viewport = Some(vp);
        self.expected = Some(*cam);
    }

    /// Normalize a raw event without using the frame arrival time as device information.
    pub fn scroll_delta(unit: egui::MouseWheelUnit, delta: f64) -> f64 {
        if !delta.is_finite() || delta == 0.0 {
            return 0.0;
        }
        let magnitude = delta.abs();
        let points = match unit {
            // Pixel units serve both wheels and touchpads. Boost small movements continuously
            // while keeping a 120-point event equivalent to one discrete notch.
            egui::MouseWheelUnit::Point => 120.0 * (magnitude / 10.0).ln_1p() / 13.0f64.ln(),
            egui::MouseWheelUnit::Line => magnitude * 40.0,
            egui::MouseWheelUnit::Page => magnitude * 120.0,
        };
        (2.0 / (1.0 + (-points * 0.004444).exp())).log2() * delta.signum()
    }

    pub fn wheel(
        &mut self,
        cam: &mut Camera,
        delta: f64,
        anchor: (f32, f32),
        vp: (f32, f32),
        reduced: bool,
    ) {
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        // Some browsers report a Page wheel unit as a whole viewport per event. A multi-page
        // burst can otherwise jump from a regional map to world view in a single frame.
        let delta = delta.clamp(-2.0, 2.0);
        self.sync(cam, vp);
        self.box_flight = None;
        self.velocity = (0.0, 0.0);
        self.dragging = false;
        if reduced {
            self.zoom_impulses.clear();
            cam.zoom_at(delta, anchor, vp);
            self.expected = Some(*cam);
            return;
        }
        let queued: f64 = self.zoom_impulses.iter().map(|impulse| impulse.remaining).sum();
        let mut remaining = (cam.zoom + queued + delta).clamp(cam.min_zoom(vp), MAX_ZOOM) - cam.zoom - queued;
        while let Some(last) = self.zoom_impulses.last_mut() {
            // Opposing events cancel unfinished zoom before introducing movement at a new anchor.
            if remaining * last.remaining < 0.0 {
                if remaining.abs() >= last.remaining.abs() {
                    remaining += last.remaining;
                    self.zoom_impulses.pop();
                    continue;
                }
                last.remaining += remaining;
                let limit = 30.0 * last.remaining.abs();
                last.velocity = last.velocity.clamp(-limit, limit);
                return;
            }
            if last.anchor == anchor {
                last.remaining += remaining;
                return;
            }
            break;
        }
        if remaining.abs() > 1e-5 {
            // Same-direction events keep their own cursor anchors as the pointer moves.
            self.fresh_input |= self.zoom_impulses.is_empty();
            if self.zoom_impulses.len() >= 32 {
                let oldest = self.zoom_impulses.remove(0);
                cam.zoom_at(oldest.remaining, oldest.anchor, vp);
                self.expected = Some(*cam);
            }
            self.zoom_impulses.push(ZoomImpulse { remaining, velocity: 0.0, anchor });
        }
    }

    /// Explicit navigation may travel farther than the wheel's per-event safety limit.
    pub fn zoom_to(&mut self, cam: &mut Camera, zoom: f64, vp: (f32, f32), reduced: bool) {
        if !zoom.is_finite() { return; }
        self.cancel();
        self.sync(cam, vp);
        let anchor = (vp.0 / 2.0, vp.1 / 2.0);
        let remaining = zoom.clamp(cam.min_zoom(vp), MAX_ZOOM) - cam.zoom;
        if reduced {
            cam.zoom_at(remaining, anchor, vp);
            self.expected = Some(*cam);
        } else if remaining.abs() > 1e-5 {
            self.fresh_input = true;
            self.zoom_impulses.push(ZoomImpulse { remaining, velocity: 0.0, anchor });
        }
    }

    /// Center and zoom together after a box is released. The rectangle is in pane-local points.
    pub fn zoom_to_box(&mut self, cam: &mut Camera, rect: egui::Rect, vp: (f32, f32), reduced: bool) {
        let Some(target) = cam.box_zoom_target(rect, vp) else { return; };
        self.cancel();
        self.sync(cam, vp);
        if reduced {
            *cam = target;
            self.expected = Some(target);
        } else if target != *cam {
            self.fresh_input = true;
            self.box_flight = Some(BoxFlight { start: *cam, target, elapsed: 0.0 });
        }
    }

    /// A diagonal trackpad gesture can contain pan and zoom in the same frame. Keep its queued
    /// zoom when applying horizontal movement; treating the pan as an external jump loses it.
    pub fn pan_input(&mut self, cam: &mut Camera, delta: (f32, f32), vp: (f32, f32)) {
        self.sync(cam, vp);
        self.box_flight = None;
        self.velocity = (0.0, 0.0);
        cam.pan_pixels(delta.0, delta.1, vp);
        self.expected = Some(*cam);
    }

    pub fn begin_drag(&mut self) {
        self.cancel();
        self.dragging = true;
    }

    pub fn drag(&mut self, cam: &mut Camera, delta: (f32, f32), dt: f32, vp: (f32, f32), now: f64) {
        self.dragging = true;
        cam.pan_pixels(delta.0, delta.1, vp);
        if delta.0 != 0.0 || delta.1 != 0.0 {
            self.last_drag_move = Some(now);
        }
        let dt = dt.clamp(0.001, 0.05);
        let weight = 1.0 - (-dt / 0.035).exp();
        let x = (delta.0 / dt).clamp(-2000.0, 2000.0);
        let y = (delta.1 / dt).clamp(-2000.0, 2000.0);
        self.velocity.0 += (x - self.velocity.0) * weight;
        self.velocity.1 += (y - self.velocity.1) * weight;
        self.expected = Some(*cam);
    }

    pub fn drag_at(&mut self, cam: &mut Camera, delta: (f32, f32), to: (f32, f32), dt: f32, vp: (f32, f32), now: f64) {
        let mut anchored = *cam;
        anchored.pan_at(delta, to, vp);
        self.drag(cam, delta, dt, vp, now);
        *cam = anchored;
        self.expected = Some(*cam);
    }

    pub fn release(&mut self, reduced: bool, now: f64) {
        self.dragging = false;
        if reduced || !now.is_finite() || self.last_drag_move.is_none_or(|last| now - last > 0.08) {
            self.velocity = (0.0, 0.0);
        }
    }

    /// Returns true while more camera frames are required. A stall finishes requested zoom,
    /// but cancels pan inertia instead of applying a large catch-up jump on resume.
    pub fn advance(&mut self, cam: &mut Camera, dt: f32, vp: (f32, f32), reduced: bool) -> bool {
        self.sync(cam, vp);
        // Box flights have a bounded duration and can resume at their elapsed time after a
        // dropped frame. Wheel impulses and drag inertia retain their own stall policy.
        let stalled = dt > 0.25 && !self.fresh_input && self.box_flight.is_none();
        if !dt.is_finite() || stalled || reduced {
            if reduced || dt.is_finite() {
                if let Some(flight) = &self.box_flight { *cam = flight.target; }
                for impulse in &self.zoom_impulses {
                    cam.zoom_at(impulse.remaining, impulse.anchor, vp);
                }
            }
            self.cancel();
            self.expected = Some(*cam);
            return false;
        }
        // A new ease must not consume the reactive idle interval preceding its input.
        let dt = if self.fresh_input && dt > 0.05 {
            1.0 / 60.0
        } else {
            dt.max(0.0)
        } as f64;
        self.fresh_input = false;
        if let Some(flight) = &mut self.box_flight {
            flight.elapsed += dt;
            let progress = (flight.elapsed / 0.24).min(1.0);
            if progress >= 1.0 {
                *cam = flight.target;
                self.box_flight = None;
            } else {
                let t = 1.0 - (1.0 - progress).powi(3);
                let start = flight.start;
                let end = flight.target;
                let dx = (end.center.0 - start.center.0 + 0.5).rem_euclid(1.0) - 0.5;
                cam.zoom = start.zoom + t * (end.zoom - start.zoom);
                // Interpolate the selected point in screen space. A world-space lerp can
                // send a small off-center box offscreen as the map beneath it magnifies.
                let center_progress = 1.0 - (1.0 - t) * (start.zoom - cam.zoom).exp2();
                cam.center = (
                    (start.center.0 + center_progress * dx).rem_euclid(1.0),
                    start.center.1 + center_progress * (end.center.1 - start.center.1),
                );
                // Keep the next pane render from correcting the center and canceling the flight.
                if cam.north_america { cam.restrict_north_america(vp); }
            }
        }
        for impulse in &mut self.zoom_impulses {
            let delta = if impulse.remaining.abs() < 1e-4 {
                impulse.remaining
            } else {
                // Analytic critical damping keeps velocity continuous across wheel events.
                let c = 30.0 * impulse.remaining - impulse.velocity;
                let decay = (-30.0 * dt).exp();
                let remaining = (impulse.remaining + c * dt) * decay;
                impulse.velocity = (impulse.velocity + 30.0 * c * dt) * decay;
                // A slow frame can cross the retirement threshold in one step.
                // Apply the full remainder before retain() drops this impulse.
                if remaining.abs() <= 1e-5 { impulse.remaining } else { impulse.remaining - remaining }
            };
            cam.zoom_at(delta, impulse.anchor, vp);
            impulse.remaining -= delta;
        }
        self.zoom_impulses.retain(|impulse| impulse.remaining.abs() > 1e-5);
        if !self.dragging && self.velocity.0.hypot(self.velocity.1) >= 8.0 {
            let decay = (-dt.min(0.05) * 7.5).exp() as f32;
            let distance = (1.0 - decay) / 7.5;
            cam.pan_pixels(self.velocity.0 * distance, self.velocity.1 * distance, vp);
            self.velocity.0 *= decay;
            self.velocity.1 *= decay;
        } else if !self.dragging {
            self.velocity = (0.0, 0.0);
        }
        self.expected = Some(*cam);
        self.active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const VP: (f32, f32) = (1000.0, 800.0);
    #[test]
    fn slow_frames_finish_each_zoom_step_before_rotation() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 9.0);
        let mut motion = Motion::default();
        for (step, target) in [(1.0, 10.0), (-1.0, 9.0)] {
            motion.wheel(&mut cam, step, (500.0, 400.0), VP, false);
            for _ in 0..10 {
                if !motion.advance(&mut cam, 0.17, VP, false) { break; }
            }
            assert!(!motion.active());
            assert!((cam.zoom - target).abs() < 1e-9, "settled at {}", cam.zoom);
        }
    }

    #[test]
    fn box_zoom_fits_off_center_selection_in_both_pane_shapes() {
        for vp in [(1000.0, 800.0), (500.0, 900.0)] {
            let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
            let rect = egui::Rect::from_min_max(egui::pos2(50.0, 60.0), egui::pos2(250.0, 260.0));
            let corner = cam.screen_to_world((50.0, 60.0), vp);
            let center = cam.screen_to_world((150.0, 160.0), vp);
            let mut motion = Motion::default();
            motion.zoom_to_box(&mut cam, rect, vp, true);
            assert!(!motion.active());
            assert_eq!(cam.center, center);
            let scale = vp.0.min(vp.1) / 200.0;
            assert!((cam.zoom - (7.0 + (scale as f64).log2())).abs() < 1e-8);
            let at = cam.world_to_screen(corner, vp);
            assert!((at.0 - (vp.0 / 2.0 - 100.0 * scale)).abs() < 0.01);
            assert!((at.1 - (vp.1 / 2.0 - 100.0 * scale)).abs() < 0.01);
        }
    }

    #[test]
    fn box_zoom_eases_across_date_line_then_yields_to_new_input() {
        let start = Camera::at_lonlat(179.7, 35.0, 7.0);
        let rect = egui::Rect::from_min_size(egui::pos2(700.0, 100.0), egui::vec2(200.0, 200.0));
        let mut motion = Motion::default();
        let mut instant = start;
        motion.zoom_to_box(&mut instant, rect, VP, true);
        assert!(instant.center.0 < 0.01);
        let mut cam = start;
        motion.zoom_to_box(&mut cam, rect, VP, false);
        assert_eq!(cam, start);
        assert!(motion.advance(&mut cam, 0.04, VP, false));
        assert!(cam.zoom > start.zoom && cam.zoom < instant.zoom);
        assert!(cam.center.0 > start.center.0 || cam.center.0 < instant.center.0);
        assert!(cam.center.1 < start.center.1 && cam.center.1 > instant.center.1);
        assert!(motion.advance(&mut cam, 0.1, VP, false));
        assert!(cam.zoom > start.zoom + 0.8 * (instant.zoom - start.zoom));
        assert!(!motion.advance(&mut cam, 0.12, VP, false));
        assert_eq!(cam, instant);

        cam = start;
        motion.zoom_to_box(&mut cam, rect, VP, false);
        motion.advance(&mut cam, 0.03, VP, false);
        assert!(!motion.advance(&mut cam, 0.3, VP, false));
        assert_eq!(cam, instant, "a dropped frame settles at the requested fit");

        cam = start;
        motion.zoom_to_box(&mut cam, rect, VP, false);
        assert!(motion.advance(&mut cam, 0.03, VP, false));
        motion.pan_input(&mut cam, (60.0, 0.0), VP);
        let after_pan = cam;
        assert!(!motion.advance(&mut cam, 0.03, VP, false));
        assert_eq!(cam, after_pan);
    }

    #[test]
    fn box_zoom_reaches_its_target_at_the_regional_edge() {
        let mut cam = Camera::at_lonlat(-10.0, 40.0, 5.0);
        cam.restrict_north_america(VP);
        let rect = egui::Rect::from_min_max(egui::pos2(760.0, 300.0), egui::pos2(1000.0, 492.0));
        let target = cam.box_zoom_target(rect, VP).unwrap();
        let mut motion = Motion::default();
        motion.zoom_to_box(&mut cam, rect, VP, false);
        for _ in 0..80 {
            // The lightweight map settles its camera again before each pane render.
            cam.restrict_north_america(VP);
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
        }
        assert_eq!(cam, target);
    }

    #[test]
    fn box_zoom_keeps_a_small_off_center_target_visible_during_the_flight() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 16.0);
        let rect = egui::Rect::from_min_size(egui::pos2(877.0, 35.0), egui::vec2(12.0, 12.0));
        let selected = cam.screen_to_world((rect.center().x, rect.center().y), VP);
        let mut motion = Motion::default();
        motion.zoom_to_box(&mut cam, rect, VP, false);
        let mut previous = f32::INFINITY;
        for _ in 0..75 {
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
            let (x, y) = cam.world_to_screen(selected, VP);
            let offset = (x - VP.0 / 2.0).hypot(y - VP.1 / 2.0);
            assert!(offset <= previous + 0.0001);
            previous = offset;
        }
        assert_eq!(cam.zoom, MAX_ZOOM);
        assert_eq!(cam.center, selected);
    }

    #[test]
    fn box_zoom_fits_pitched_and_globe_ground_and_ignores_sky() {
        let rect = egui::Rect::from_min_max(egui::pos2(225.0, 185.0), egui::pos2(525.0, 445.0));
        for globe in [false, true] {
            let mut cam = Camera::at_lonlat(-97.0, 35.0, 4.0);
            cam.set_globe(globe);
            cam.set_orientation(48.0, 24.0);
            let previous = cam;
            Motion::default().zoom_to_box(&mut cam, rect, VP, true);
            assert!(cam.zoom > previous.zoom);
            for p in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()] {
                let w = previous.pick_world((p.x, p.y), VP).unwrap();
                let (x, y) = cam.world_to_screen(w, VP);
                assert!((-0.01..=VP.0 + 0.01).contains(&x) && (-0.01..=VP.1 + 0.01).contains(&y));
            }
        }
        let mut cam = Camera::at_lonlat(0.0, 0.0, -1.0);
        cam.set_globe(true);
        let before = cam;
        Motion::default().zoom_to_box(&mut cam, rect, VP, true);
        assert_eq!(cam, before);
    }

    #[test]
    fn wheel_preserves_anchor_and_settles_at_requested_zoom() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        let anchor = (700.0, 300.0);
        let world = cam.screen_to_world(anchor, VP);
        m.wheel(&mut cam, 1.25, anchor, VP, false);
        assert_eq!(cam.zoom, 7.0);
        let mut frames = 0;
        while m.advance(&mut cam, 1.0 / 60.0, VP, false) {
            frames += 1;
            assert!(frames < 120);
        }
        assert!(frames > 5);
        assert!((cam.zoom - 8.25).abs() < 1e-4);
        let at = cam.world_to_screen(world, VP);
        assert!((at.0 - anchor.0).abs() < 0.01 && (at.1 - anchor.1).abs() < 0.01);
    }

    #[test]
    fn regional_zoom_out_reaches_the_limit_across_frame_rates() {
        let vp = (1128.0, 841.0);
        for fps in [8, 16, 30, 58, 60, 120] {
            let mut cam = Camera::at_lonlat(-96.85, 32.85, MAX_ZOOM);
            cam.restrict_north_america(vp);
            let limit = cam.min_zoom(vp);
            let mut motion = Motion::default();
            motion.zoom_to(&mut cam, limit, vp, false);
            for _ in 0..fps {
                // The lightweight renderer applies regional bounds on both sides of input.
                cam.restrict_north_america(vp);
                motion.advance(&mut cam, 1.0 / fps as f32, vp, false);
                cam.restrict_north_america(vp);
            }
            assert!((cam.zoom - limit).abs() < 1e-6, "{fps} fps stopped at {}", cam.zoom);
        }
    }

    #[test]
    fn explicit_zoom_reaches_the_limit_and_keeps_the_station_centered() {
        let vp = (1280.0, 800.0);
        for (globe, reduced) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut cam = Camera::at_lonlat(-97.277, 35.333, 5.1);
            cam.globe = globe;
            cam.set_orientation(25.0, 30.0);
            let center = cam.center;
            let mut motion = Motion::default();
            motion.wheel(&mut cam, -1.0, (50.0, 100.0), vp, false);
            motion.zoom_to(&mut cam, MAX_ZOOM + 5.0, vp, reduced);
            if reduced { assert_eq!(cam.zoom, MAX_ZOOM); }
            for _ in 0..120 { motion.advance(&mut cam, 1.0 / 60.0, vp, reduced); }
            assert!((cam.zoom - MAX_ZOOM).abs() < 1e-6);
            assert!((cam.center.0 - center.0).abs() < 1e-9);
            assert!((cam.center.1 - center.1).abs() < 1e-9);
            assert!(!motion.active());
        }
    }
    #[test]
    fn overlapping_wheel_events_keep_their_original_anchors() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut motion = Motion::default();
        let first = (250.0, 400.0);
        let second = (750.0, 400.0);
        let mut left = cam;
        left.zoom_at(1.0, first, VP);
        left.zoom_at(1.0, second, VP);
        let mut right = cam;
        right.zoom_at(1.0, second, VP);
        right.zoom_at(1.0, first, VP);
        motion.wheel(&mut cam, 1.0, first, VP, false);
        motion.advance(&mut cam, 1.0 / 60.0, VP, false);
        motion.wheel(&mut cam, 1.0, second, VP, false);
        assert_eq!(motion.zoom_impulses.len(), 2);
        assert_eq!(motion.zoom_impulses[0].anchor, first);
        assert_eq!(motion.zoom_impulses[1].anchor, second);
        for _ in 0..60 {
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
        }
        assert!(!motion.active());
        assert!((cam.zoom - 9.0).abs() < 1e-4);
        assert!(cam.center.0 >= left.center.0.min(right.center.0) - 1e-9);
        assert!(cam.center.0 <= left.center.0.max(right.center.0) + 1e-9);
        assert!((cam.center.1 - left.center.1).abs() < 1e-9);
    }
    #[test]
    fn oversized_page_wheel_stays_regional() {
        let mut cam = Camera::at_lonlat(-120.4, 34.8, 7.0);
        let mut motion = Motion::default();
        motion.wheel(&mut cam, -13.0, (570.0, 400.0), VP, false);
        for _ in 0..90 { motion.advance(&mut cam, 1.0 / 60.0, VP, false); }
        assert!((cam.zoom - 5.0).abs() < 1e-4);
        let (_, lat) = crate::render::mercator::world_to_lonlat(cam.center.0, cam.center.1);
        assert!((lat - 34.8).abs() < 5.0);
    }
    #[test]
    fn external_camera_and_resize_cancel_old_motion() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        m.wheel(&mut cam, 1.0, (500.0, 400.0), VP, false);
        cam = Camera::at_lonlat(-90.0, 40.0, 8.0);
        assert!(!m.advance(&mut cam, 0.016, VP, false));
        assert_eq!(cam.zoom, 8.0);
        m.wheel(&mut cam, 1.0, (500.0, 400.0), VP, false);
        assert!(!m.advance(&mut cam, 0.016, (800.0, 600.0), false));
        assert_eq!(cam.zoom, 8.0);
    }
    #[test]
    fn reduced_motion_is_immediate_and_has_no_coast() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        m.wheel(&mut cam, 1.0, (500.0, 400.0), VP, true);
        assert_eq!(cam.zoom, 8.0);
        assert!(!m.active());
        m.begin_drag();
        m.drag(&mut cam, (20.0, 0.0), 0.016, VP, 1.0);
        m.release(true, 1.016);
        let center = cam.center;
        m.advance(&mut cam, 0.016, VP, true);
        assert_eq!(cam.center, center);
    }
    #[test]
    fn drag_coasts_only_after_release_and_stalls_cancel() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        m.begin_drag();
        m.drag(&mut cam, (20.0, 0.0), 0.016, VP, 1.0);
        let center = cam.center;
        assert!(!m.advance(&mut cam, 0.016, VP, false));
        assert_eq!(cam.center, center);
        m.release(false, 1.016);
        assert!(m.advance(&mut cam, 0.016, VP, false));
        assert_ne!(cam.center, center);
        let center = cam.center;
        assert!(!m.advance(&mut cam, 1.0, VP, false));
        assert_eq!(cam.center, center);
    }
    #[test]
    fn zoom_curve_is_independent_of_refresh_rate_and_reverses_without_overshoot() {
        let sample = |dt: f32, frames: usize| {
            let mut c = Camera::at_lonlat(-97.0, 35.0, 7.0);
            let mut m = Motion::default();
            m.wheel(&mut c, 1.0, (600.0, 300.0), VP, false);
            for _ in 0..frames {
                m.advance(&mut c, dt, VP, false);
            }
            c.zoom
        };
        let zoom_60_hz = sample(1.0 / 60.0, 12);
        assert!((sample(1.0 / 30.0, 6) - zoom_60_hz).abs() < 1e-7);
        assert!((sample(1.0 / 120.0, 24) - zoom_60_hz).abs() < 1e-7);
        let mut c = Camera::at_lonlat(-97.0, 35.0, 19.8);
        let mut m = Motion::default();
        m.wheel(&mut c, 100.0, (500.0, 400.0), VP, false);
        for _ in 0..60 {
            m.advance(&mut c, 1.0 / 60.0, VP, false);
            assert!(c.zoom <= 20.0);
        }
        m.wheel(&mut c, -1.0, (500.0, 400.0), VP, false);
        for _ in 0..60 {
            m.advance(&mut c, 1.0 / 60.0, VP, false);
            assert!(c.zoom >= 19.0 - 1e-9);
        }
        assert!((c.zoom - 19.0).abs() < 1e-4);
    }

    #[test]
    fn slow_frame_finishes_requested_zoom_at_its_anchor() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 8.0);
        let anchor = (810.0, 350.0);
        let mut expected = cam;
        expected.zoom_at(1.0, anchor, VP);
        let mut motion = Motion::default();
        motion.wheel(&mut cam, 1.0, anchor, VP, false);
        assert!(motion.advance(&mut cam, 0.016, VP, false));
        assert!(!motion.advance(&mut cam, 0.284, VP, false));
        assert!((cam.zoom - expected.zoom).abs() < 1e-9);
        assert!((cam.center.0 - expected.center.0).abs() < 1e-9);
        assert!((cam.center.1 - expected.center.1).abs() < 1e-9);
    }

    #[test]
    fn a_new_wheel_event_after_reactive_sleep_is_not_discarded() {
        for idle in [0.1, 0.5] {
            let mut c = Camera::at_lonlat(-97.0, 35.0, 7.0);
            let mut m = Motion::default();
            m.wheel(&mut c, 0.5, (500.0, 400.0), VP, false);
            assert!(m.advance(&mut c, idle, VP, false));
            assert!(c.zoom > 7.0 && c.zoom < 7.1, "idle time must not jump through the ease");
            assert!(!m.advance(&mut c, 0.5, VP, false));
            assert!((c.zoom - 7.5).abs() < 1e-9);
        }
    }

    #[test]
    fn holding_a_drag_still_before_release_does_not_throw_the_map() {
        let mut c = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        m.begin_drag();
        m.drag(&mut c, (20.0, 0.0), 0.016, VP, 1.0);
        m.release(false, 1.2);
        let center = c.center;
        assert!(!m.advance(&mut c, 0.016, VP, false));
        assert_eq!(c.center, center);
    }

    #[test]
    fn diagonal_scroll_does_not_discard_its_zoom_component() {
        let mut c = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut m = Motion::default();
        let center = c.center;
        m.wheel(&mut c, 0.5, (500.0, 400.0), VP, false);
        m.pan_input(&mut c, (20.0, 0.0), VP);
        assert_ne!(c.center, center);
        for _ in 0..60 {
            m.advance(&mut c, 1.0 / 60.0, VP, false);
        }
        assert!((c.zoom - 7.5).abs() < 1e-4);
    }
    #[test]
    fn changing_orientation_cancels_old_inertia() {
        let mut c=Camera::at_lonlat(-97.0,35.0,8.0);
        let mut m=Motion::default();m.wheel(&mut c,1.0,(500.0,400.0),VP,false);
        c.set_orientation(45.0,90.0);
        assert!(!m.advance(&mut c,0.016,VP,false));
        assert_eq!(c.zoom,8.0);
    }

    #[test]
    fn scroll_curve_distinguishes_wheel_and_precision_input_and_bounds_large_deltas() {
        use egui::MouseWheelUnit::{Line, Page, Point};
        let wheel = Motion::scroll_delta(Point, 120.0);
        assert!((wheel - 0.333991).abs() < 1e-6);
        assert!((Motion::scroll_delta(Point, -120.0) + wheel).abs() < 1e-9);
        assert!((Motion::scroll_delta(Line, 3.0) - wheel).abs() < 1e-9);
        assert!((Motion::scroll_delta(Page, 1.0) - wheel).abs() < 1e-9);
        let precision = Motion::scroll_delta(Point, 2.0);
        assert!(precision > 0.02 && precision < 0.04);
        let gain = Motion::scroll_delta(Point, 12.0);
        assert!(gain > 0.08 && gain < 0.2, "precision scroll must remain responsive");
        assert!(Motion::scroll_delta(Page, f64::MAX) <= 1.0);
        assert!(Motion::scroll_delta(Page, -f64::MAX) >= -1.0);
        assert_eq!(Motion::scroll_delta(Point, f64::NAN), 0.0);
        assert_eq!(Motion::scroll_delta(Point, f64::INFINITY), 0.0);
    }

    #[test]
    fn repeated_input_keeps_velocity_and_reversal_does_not_overshoot() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut motion = Motion::default();
        let anchor = (650.0, 300.0);
        motion.wheel(&mut cam, 0.334, anchor, VP, false);
        motion.advance(&mut cam, 0.05, VP, false);
        let velocity = motion.zoom_impulses[0].velocity;
        assert!(velocity > 0.0);
        motion.wheel(&mut cam, 0.334, anchor, VP, false);
        assert_eq!(motion.zoom_impulses[0].velocity, velocity);
        motion.advance(&mut cam, 0.00001, VP, false);
        let before = cam.zoom;
        motion.wheel(&mut cam, -1.0, anchor, VP, false);
        let target = cam.zoom + motion.zoom_impulses[0].remaining;
        let mut previous = before;
        for _ in 0..60 {
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
            assert!(cam.zoom <= previous && cam.zoom >= target - 1e-9);
            previous = cam.zoom;
        }
        assert!((cam.zoom - target).abs() < 1e-4);
    }

    #[test]
    fn wheel_reversal_uses_the_new_cursor_without_drifting() {
        let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut motion = Motion::default();
        motion.wheel(&mut cam, 1.0, (250.0, 400.0), VP, false);
        motion.advance(&mut cam, 1.0 / 60.0, VP, false);
        let cursor = (750.0, 450.0);
        let world = cam.screen_to_world(cursor, VP);
        motion.wheel(&mut cam, -1.0, cursor, VP, false);
        for _ in 0..60 {
            let previous = cam.zoom;
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
            assert!(cam.zoom <= previous && cam.zoom >= 7.0 - 1e-9);
            let at = cam.world_to_screen(world, VP);
            assert!((at.0 - cursor.0).abs() < 0.01 && (at.1 - cursor.1).abs() < 0.01);
        }
        assert!((cam.zoom - 7.0).abs() < 1e-5);
    }

    #[test]
    fn slow_zoom_frames_use_elapsed_time_instead_of_stretching_the_animation() {
        let sample = |dt, frames| {
            let mut cam = Camera::at_lonlat(-97.0, 35.0, 7.0);
            let mut motion = Motion::default();
            motion.wheel(&mut cam, 1.0, (500.0, 400.0), VP, false);
            motion.advance(&mut cam, 1.0 / 60.0, VP, false);
            for _ in 0..frames {
                motion.advance(&mut cam, dt, VP, false);
            }
            cam.zoom
        };
        let fast = sample(1.0 / 120.0, 24);
        assert!((fast - sample(0.1, 2)).abs() < 1e-7);
        assert!(fast > 7.98 && fast < 8.0);
    }

    #[test]
    fn reduced_motion_changes_animation_without_changing_precision_scroll_gain() {
        let mut normal = Motion::default();
        let mut reduced = Motion::default();
        let mut a = Camera::at_lonlat(-97.0, 35.0, 7.0);
        let mut b = a;
        for delta in [2.0, 12.0] {
            let zoom = Motion::scroll_delta(egui::MouseWheelUnit::Point, delta);
            normal.wheel(&mut a, zoom, (500.0, 400.0), VP, false);
            reduced.wheel(&mut b, zoom, (500.0, 400.0), VP, true);
        }
        assert_eq!(a.zoom, 7.0);
        assert!(b.zoom > a.zoom && !reduced.active());
        assert!(normal.advance(&mut a, 0.5, VP, false));
        assert!(!normal.advance(&mut a, 0.5, VP, false));
        assert!((a.zoom - b.zoom).abs() < 1e-9);
    }

}
