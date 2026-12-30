use super::*;

/// Only begin navigation on a fresh, unmodified press. A key held across a
/// dialog, window switch or Ctrl+S must not resume movement afterwards.
#[derive(Default)]
pub(super) struct MapKeys {
    pan: [bool; 4],
    zoom_hold: Option<(i32, f64)>,
}

fn map_keys_enabled(i: &egui::InputState, blocked: bool) -> bool {
    !blocked && i.focused && i.modifiers.is_none() && !i.pointer.any_down()
}

fn zoom_steps(i: &egui::InputState, blocked: bool) -> i32 {
    if !map_keys_enabled(i, blocked) { return 0; }
    // One level per press, even if the release arrived in the same frame.
    i.events.iter().map(|event| match event {
        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none() => match key {
            egui::Key::Z | egui::Key::PageUp => 1,
            egui::Key::X | egui::Key::PageDown => -1,
            _ => 0,
        },
        _ => 0,
    }).sum()
}

impl MapKeys {
    /// Tap once immediately, then move continuously without relying on OS key repeat.
    fn zoom(&mut self, i: &egui::InputState, blocked: bool) -> (i32, f64) {
        use egui::Key::{PageDown, PageUp, X, Z};
        let steps = zoom_steps(i, blocked);
        // Both shortcuts share one continuous zoom, even when held together.
        let zoom_in = i.key_down(Z) || i.key_down(PageUp);
        let zoom_out = i.key_down(X) || i.key_down(PageDown);
        if !map_keys_enabled(i, blocked) || zoom_in == zoom_out {
            self.zoom_hold = None;
            return (steps, 0.);
        }
        let sign = if zoom_in { 1 } else { -1 };
        if steps != 0 {
            self.zoom_hold = (steps.signum() == sign).then_some((sign, i.time + 0.30));
        }
        let Some((held, last)) = &mut self.zoom_hold else { return (steps, 0.); };
        if *held != sign {
            self.zoom_hold = None;
            return (steps, 0.);
        }
        // Cap the distance after a slow frame or suspended tab.
        let dt = (i.time - *last).clamp(0., 0.10);
        if dt > 0. { *last = i.time; }
        (steps, f64::from(sign) * dt * 3.5)
    }

    fn delta(&mut self, i: &egui::InputState, blocked: bool) -> egui::Vec2 {
        use egui::Key::{A, D, S, W};
        if !map_keys_enabled(i, blocked) {
            self.pan.fill(false);
            return egui::Vec2::ZERO;
        }
        let mut direction = egui::Vec2::ZERO;
        let mut fresh = false;
        for (held, (key, axis)) in self.pan.iter_mut().zip([
            (W, egui::Vec2::Y), (A, egui::Vec2::X),
            (S, -egui::Vec2::Y), (D, -egui::Vec2::X),
        ]) {
            let start = i.events.iter().any(|event| matches!(event,
                egui::Event::Key { key: k, pressed: true, repeat: false, modifiers, .. }
                if *k == key && modifiers.is_none()
            ));
            *held = (*held || start) && i.key_down(key);
            if *held || start { direction += axis; }
            fresh |= start;
        }
        // A tap should still move the map when press and release share a frame.
        let pixels = if fresh { 18. } else { 480. * i.unstable_dt.min(0.08) };
        direction.normalized() * pixels
    }
}

impl HookEchoApp {
    /// Buttons, spoken commands and keys all zoom around the active pane's center.
    /// Queue steps like wheel input so fast repeated taps aren't lost during easing.
    pub(super) fn zoom_active_map(&mut self, delta: f64) {
        let v = &mut self.views[self.active];
        let vp = self.last_viewport;
        v.camera_motion.wheel(
            &mut v.camera, delta, (vp.0 * 0.5, vp.1 * 0.5), vp, crate::ui::motion::reduced(),
        );
    }

    pub(super) fn navigate_with_keys(&mut self, ctx: &egui::Context, blocked: bool) {
        if !LIGHTWEIGHT_VIEWER { return; } // Workbench has its own customizable bindings.
        let blocked = blocked || self.capture_key || self.layout_draft.is_some()
            || self.setup.is_some() || self.site_dialog.is_some() || self.lean_warnings.location_open
            || self.monitor.is_some() || self.show_3d || ctx.text_edit_focused();
        let (d, (steps, continuous)) = ctx.input(|i| (self.map_keys.delta(i, blocked), self.map_keys.zoom(i, blocked)));
        for _ in 0..steps.unsigned_abs() {
            self.zoom_active_map(steps.signum().into());
        }
        if continuous != 0. {
            // Direct input keeps the map from coasting past the key release.
            let v = &mut self.views[self.active];
            let vp = self.last_viewport;
            v.camera_motion.wheel(&mut v.camera, continuous, (vp.0 * 0.5, vp.1 * 0.5), vp, true);
        }
        if steps != 0 || self.map_keys.zoom_hold.is_some() { ctx.request_repaint(); }
        if d != egui::Vec2::ZERO {
            let view = &mut self.views[self.active];
            view.recenter_on_ready = false;
            view.camera_motion.pan_input(&mut view.camera, (d.x, d.y), self.last_viewport);
            self.follow_cell = None;
            ctx.request_repaint();
        }
    }
}

/// Raw map gestures must not pass through floating controls or their empty space.
pub(super) fn map_input_at(ctx: &egui::Context, pos: egui::Pos2, occlusion: &[egui::Rect]) -> bool {
    !occlusion.iter().any(|rect| rect.contains(pos))
        && ctx.layer_id_at(pos).is_none_or(|layer| layer.order == egui::Order::Background)
}

pub(super) fn map_gesture_on_map(ctx: &egui::Context, occlusion: &[egui::Rect]) -> bool {
    let (live, pos) = ctx.input(|i| (
        map_gesture_live(i),
        i.multi_touch().map(|touch| touch.center_pos).or_else(|| {
            // Keep a map-origin drag classified as a map gesture even when it crosses a
            // floating control. Conversely, dragging a control over the map must not pause
            // playback or starve map uploads.
            if i.pointer.any_down() {
                i.pointer.press_origin().or_else(|| i.pointer.interact_pos())
            } else {
                i.pointer.interact_pos()
            }
        }),
    ));
    live && pos.is_some_and(|pos| map_input_at(ctx, pos, occlusion))
}

/// Apply the limit per raw wheel event so frame batching cannot discard zoom input.
pub(super) fn apply_map_scroll(
    i: &egui::InputState,
    line_speed: f32,
    view: &mut MapView,
    cursor: (f32, f32),
    vp: (f32, f32),
    reduced: bool,
) -> (bool, bool) {
    let mut zoomed = false;
    let mut pan = 0.0;
    for event in &i.raw.events {
        let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
        // Ctrl/cmd wheel is already represented by zoom_delta and remains direct.
        if modifiers.ctrl || modifiers.command { continue; }
        let mut delta = *delta;
        if modifiers.shift { delta = egui::vec2(delta.x + delta.y, 0.0); }
        pan += delta.x * match unit {
            egui::MouseWheelUnit::Point => 1.0,
            egui::MouseWheelUnit::Line => line_speed,
            egui::MouseWheelUnit::Page => vp.1,
        };
        let zoom = crate::camera_motion::Motion::scroll_delta(*unit, delta.y as f64);
        if zoom != 0.0 {
            view.camera_motion.wheel(&mut view.camera, zoom, cursor, vp, reduced);
            zoomed = true;
        }
    }
    let panned = pan.is_finite() && pan != 0.0;
    if panned {
        view.camera_motion.pan_input(&mut view.camera, (pan, 0.0), vp);
    }
    (zoomed, panned)
}

pub(super) fn map_gesture_live(i: &egui::InputState) -> bool {
    i.pointer.any_down()
        || i.any_touches()
        || i.raw.events.iter().any(|event| match event {
            egui::Event::MouseWheel { delta, .. } => *delta != egui::Vec2::ZERO,
            egui::Event::Zoom(scale) => (*scale - 1.0).abs() > f32::EPSILON,
            _ => false,
        })
}

// Accumulate the net twist, so slow turns work but a slightly uneven pinch
// keeps its bearing. Discard the slop once, avoiding a jump at the threshold.
#[derive(Clone, Default)]
struct Twist {
    started: f64,
    pending: f64,
    turning: bool,
}

impl Twist {
    fn turn(&mut self, started: f64, degrees: f64) -> f64 {
        if started != self.started {
            *self = Self { started, ..Self::default() };
        }
        if self.turning { return degrees; }
        self.pending += degrees;
        if self.pending.abs() <= 5.0 { return 0.0; }
        self.turning = true;
        self.pending - self.pending.signum() * 5.0
    }
}

pub(super) struct PaneInput {
    pub(super) response: egui::Response,
    pub(super) map_input: bool,
    pub(super) box_claimed: bool,
}

impl HookEchoApp {
    /// A site change or an opened station card ends this pane's pass immediately.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_pane_input(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        idx: usize,
        prect: egui::Rect,
        pane_style: crate::tiles::BasemapStyle,
        pane_overlay: &PaneOverlay,
        analysis: bool,
        radar_only: bool,
    ) -> Option<PaneInput> {
        let vp = (prect.width(), prect.height());
        let touring = LIGHTWEIGHT_VIEWER && (self.tour.open || self.layout_draft.is_some());
        let map_input = !touring && ui.input(|i| i.pointer.interact_pos())
            .is_none_or(|pos| map_input_at(ui.ctx(), pos, &self.mobile_occlusion)
                && !self.lens_contains(idx, prect, pos));
        let response = ui.interact(
            prect.intersect(ui.clip_rect()),
            egui::Id::new(("pane", idx)),
            if map_input || self.compass.picking() { egui::Sense::click_and_drag() } else { egui::Sense::hover() },
        );
        if analysis {
            crate::ui::a11y::record_target(&response, &format!("Analysis map {}", idx + 1));
        }
        // Raw wheel, pinch and tool shortcuts bypass egui's modal hit testing.
        // Keep painting the pane, but leave camera and tool state untouched.
        if touring {
            return Some(PaneInput { response, map_input, box_claimed: false });
        }

        let dt = ctx.input(|i| i.unstable_dt);
        let reduced = self.settings.reduce_motion;
        {
            let view = &mut self.views[idx];
            view.camera_motion.sync(&view.camera, vp);
            if !ctx.input(|i| i.viewport().focused.unwrap_or(true))
                || ctx.input(|i| i.pointer.any_pressed()) {
                view.camera_motion.cancel();
            }
        }
        // --- Input (mutates this pane's camera / selects it active) ---
        // During a multi-touch gesture the first finger still drives the egui pointer, so a pinch
        // would ALSO register as a drag and fight the zoom — the gesture block below owns both
        // pan and zoom while two fingers are down.
        let gesture = ui.input(|i| i.multi_touch());
        if gesture.is_some() {
            self.views[idx].camera_motion.cancel();
            self.last_gesture_end = Some(wxdata::clock::Instant::now());
        }
        // A finger still down after the other lifted is the tail of a pinch, not a new drag or a
        // tap on the map. 150 ms is long enough to cover a normal two-finger lift and short
        // enough to be invisible when you really did mean to tap.
        let gesture_tail = self
            .last_gesture_end
            .is_some_and(|t| t.elapsed().as_millis() < 150);
        let quiet = gesture.is_none() && !gesture_tail;
        let box_claimed = self.handle_box_zoom(ctx, idx, prect, quiet);
        let placing_pin = self.compass.picking() || (idx == self.active && self.velocity_pin_pick_pending())
            || self.storm_inspector.is_picking(idx);
        let can_turn = LIGHTWEIGHT_VIEWER && !self.views[idx].camera.globe
            && self.tool == MapTool::Interrogate
            && !self.map_tools.identifying() && !placing_pin && !box_claimed
            && !(analysis && self.analysis_pick);
        if map_input && response.hovered() && (self.tool == MapTool::BoxZoom || box_claimed || (analysis && self.analysis_pick) ||
            placing_pin || (self.map_tools.is_open() && (self.tool != MapTool::Interrogate || self.map_tools.identifying())) ||
            (self.tool == MapTool::Interrogate && ctx.input(|i| i.modifiers.shift_only()))) {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let double_click_zoom = !box_claimed && !placing_pin && quiet && map_input && self.tool == MapTool::Interrogate && !self.map_tools.identifying()
            && response.double_clicked_by(egui::PointerButton::Primary);
        if double_click_zoom {
            self.station_inspector_due = None;
            if let Some(pos) = response.interact_pointer_pos() {
                let cursor = (pos.x - prect.left(), pos.y - prect.top());
                let prior_site = self.last_site_tap.take()
                    .filter(|(pane, site)| *pane == idx && self.views[idx].site.as_deref() == Some(*site))
                    .map(|(_, site)| site);
                let site = self.show_radar_sites.then(|| prior_site.or_else(||
                    self.radar_site_at(idx, pos, self.views[idx].camera, prect, vp))).flatten()
                    .and_then(wxdata::sites::site_by_id);
                let view = &mut self.views[idx];
                if let Some(site) = site {
                    self.active = idx;
                    view.camera_placed = view.loaded_site.as_deref() != Some(site.id);
                    view.site = Some(site.id.to_string());
                    view.recenter_on_ready = false;
                    view.camera.center = crate::render::mercator::lonlat_to_world(
                        site.longitude as f64, site.latitude as f64);
                    view.camera_motion.zoom_to(&mut view.camera, crate::render::mercator::MAX_ZOOM, vp, reduced);
                    self.cell_popup = None;
                    self.warning_popup = None;
                    self.detail = None;
                } else if view.camera.pick_world(cursor, vp).is_some() {
                    self.active = idx;
                    view.recenter_on_ready = false;
                    view.camera_motion.cancel();
                    view.camera_motion.wheel(&mut view.camera, 1.0, cursor, vp, reduced);
                }
                self.last_tap = None;
            }
        }
        // Watch-zone tool: a double-click (or Enter) closes the ring being clicked out.
        if self.tool == MapTool::AlertZone
            && self.zone_pts.len() >= 3
            && (response.double_clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            let mut ring = std::mem::take(&mut self.zone_pts);
            // The two clicks of the closing double-click each dropped a vertex on the same spot.
            ring.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
            let n = self.settings.alert_polygons.len() + 1;
            self.zone_naming = Some((ring, format!("Zone {n}")));
            self.tool = MapTool::Interrogate;
        }
        // The draw tool takes the drag away from the pan, the same deal the measure tool makes
        // with the click: while it's armed, a drag draws. Disarm it (Esc / another tool) to pan.
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.draw_gesture_active = false;
            self.draw_erase_last = None;
        }
        if self.tool == MapTool::Draw && quiet && !box_claimed {
            if response.dragged() {
                self.active = idx;
                if let Some(pos) = response.interact_pointer_pos().filter(|pos| self.views[idx].camera.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp).is_some()) {
                    let cam = self.views[idx].camera;
                    let px = (pos.x - prect.left(), pos.y - prect.top());
                    let w = cam.screen_to_world(px, vp);
                    let ll = crate::render::mercator::world_to_lonlat(w.0, w.1);
                    if self.draw_eraser {
                        let before = (!self.draw_gesture_active).then(|| self.strokes.clone());
                        let last = self.draw_erase_last.replace(px);
                        if erase_strokes_along(&mut self.strokes, &cam, vp, last, px)
                            && !self.draw_gesture_active
                        {
                            self.draw_undo.push(before.expect("new eraser gesture has a snapshot"));
                            if self.draw_undo.len() > 16 { self.draw_undo.remove(0); }
                            self.draw_redo.clear();
                            self.draw_gesture_active = true;
                        }
                    } else {
                        self.draw_erase_last = None;
                        let new_stroke = !self.draw_gesture_active;
                        if new_stroke {
                            self.draw_undo.push(self.strokes.clone());
                            if self.draw_undo.len() > 16 { self.draw_undo.remove(0); }
                            self.draw_redo.clear();
                            self.draw_gesture_active = true;
                        }
                        let start = (LIGHTWEIGHT_VIEWER && new_stroke).then(|| ctx.input(|i| i.pointer.press_origin()))
                            .flatten().filter(|pos| prect.contains(*pos))
                            .and_then(|pos| cam.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp));
                        if let Some((x,y)) = start {
                            let (lon,lat) = crate::render::mercator::world_to_lonlat(x,y);
                            self.draw_map_shape([lon,lat], true, ctx);
                        }
                        self.draw_map_shape([ll.0, ll.1], new_stroke && start.is_none(), ctx);
                    }
                }
            }
        } else if can_turn && quiet && response.dragged_by(egui::PointerButton::Secondary) {
            self.active = idx;
            let d = response.drag_delta();
            let view = &mut self.views[idx];
            view.camera_motion.cancel();
            // Turn about the map center. Vertical movement only tilts an already
            // raised map, so an uneven right-drag never switches 2D into 3D.
            let mut pitch = view.camera.pitch_deg;
            if pitch > 0.0 {
                pitch = (pitch - f64::from(d.y) * 0.25).max(2.0);
            }
            view.camera.set_orientation(pitch, view.camera.bearing_deg + f64::from(d.x) * 0.4);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.dragged() && quiet && !box_claimed && self.tool != MapTool::BoxZoom {
            if response.drag_started() { self.views[idx].camera_motion.begin_drag(); }
            self.active = idx;
            self.views[idx].recenter_on_ready = false;
            let d = response.drag_delta();
            match self.tap_zoom {
                // Double-tap-drag: the map zoom every phone map has, and the only one you can do
                // one-handed. Drag up to zoom in, anchored on the point that was tapped, so the
                // thing you double-tapped is the thing that stays put.
                Some(anchor) => {
                    let cursor = (anchor.x - prect.left(), anchor.y - prect.top());
                    self.views[idx]
                        .camera
                        .zoom_at(-d.y as f64 * 0.01, cursor, vp);
                }
                None => {
                    let view = &mut self.views[idx];
                    let to = response.interact_pointer_pos().map(|p| (p.x - prect.left(), p.y - prect.top())).unwrap_or((vp.0 / 2.0, vp.1 / 2.0));
                    view.camera_motion.drag_at(&mut view.camera, (d.x, d.y), to, dt, vp, ctx.input(|i| i.time));
                    self.follow_cell = None; // a manual pan takes over the camera
                }
            }
        }
        if !box_claimed && response.drag_stopped() {
            self.views[idx].camera_motion.release(reduced, ctx.input(|i| i.time));
        }
        if !box_claimed && cfg!(target_os = "android") {
            if response.drag_started() {
                // Within a third of a second of the last tap and within a thumb's width of it:
                // this is the second tap, still down. Anything else is an ordinary drag.
                self.tap_zoom = response.interact_pointer_pos().filter(|p| {
                    self.last_tap.is_some_and(|(t, at)| {
                        ui.input(|i| i.time) - t < 0.35 && at.distance(*p) < 44.0
                    })
                });
            }
            if response.drag_stopped() {
                self.tap_zoom = None;
                // One zoom per double tap: the next one has to be armed by a fresh tap.
                self.last_tap = None;
            }
        }
        // Wheel, trackpad, and pinch all land here. `zoom_delta` is a scale factor carrying the
        // macOS/precision-touchpad pinch gesture (and ctrl+wheel, which egui folds into the same
        // signal and subtracts from the scroll delta, so the two never double-apply). Horizontal
        // scroll pans: on a trackpad a two-finger swipe is the obvious way to move the map, and on
        // a mouse it is a tilt wheel nobody was using.
        let zoom = ui.input(|i| i.zoom_delta());
        let line_speed = ctx.options(|o| o.input_options.line_scroll_speed);
        if let Some(pos) = response.hover_pos().filter(|pos| self.views[idx].camera.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp).is_some()).filter(|p| prect.contains(*p) && map_input && !box_claimed) {
            let cursor = (pos.x - prect.left(), pos.y - prect.top());
            // `zoom_delta()` reports a live touchscreen pinch too, which the gesture block below
            // already owns (and it is the one that knows about the mobile chrome) — skip it here
            // or a phone pinch zooms twice.
            if gesture.is_none() && (zoom - 1.0).abs() > f32::EPSILON {
                self.active = idx;
                self.views[idx].camera_motion.cancel();
                self.views[idx].camera.zoom_at((zoom as f64).log2(), cursor, vp);
            }
            let (wheel_zoom, wheel_pan) = ui.input(|i| {
                apply_map_scroll(i, line_speed, &mut self.views[idx], cursor, vp, reduced)
            });
            if wheel_zoom || wheel_pan {
                self.active = idx;
            }
            if wheel_pan {
                self.follow_cell = None; // a manual pan takes over the camera
            }
        }
        // Two-finger gesture (touchscreens): pan by the gesture's translation, and zoom by the
        // pinch. `zoom_delta` is a scale factor, so its log2 is the change in the camera's log2
        // zoom level; anchor it at the gesture center so the pinched point stays put. Fires for
        // the pane the gesture centers over. No-op with no touch.
        if let Some(mt) = gesture {
            // The mobile chrome floats over the map, and `multi_touch()` is raw input with no
            // notion of which layer the fingers are on — so a pinch on the bottom sheet used to
            // zoom the map underneath it. The chrome publishes what it covers; skip those rects.
            // Explicit rects cover the always-on chrome; the layer test covers every window and
            // popup on top of it, which is what keeps a pinch on a Skew-T or a full-screen
            // settings surface from also zooming the map behind it.
            // `is_pointer_over_egui()` cannot be used here: it tests egui's single pointer
            // position, which during a two-finger gesture is one arbitrary finger, and it treats
            // the map's own background layer as "over egui" once the central panel has consumed
            // the root ui's available rect — so it answered true over bare map and killed every
            // pinch. Ask about the gesture's own center instead: any layer above the background
            // there is real chrome.
            if prect.contains(mt.center_pos) && ui.clip_rect().contains(mt.center_pos)
                && map_input_at(ui.ctx(), mt.center_pos, &self.mobile_occlusion) {
                self.active = idx;
                let cursor = (mt.center_pos.x - prect.left(), mt.center_pos.y - prect.top());
                let t = mt.translation_delta;
                let zoom = if mt.zoom_delta.is_finite() && mt.zoom_delta > 0.
                    && (mt.zoom_delta - 1.).abs() > f32::EPSILON {
                    f64::from(mt.zoom_delta).log2()
                } else { 0. };
                if can_turn && self.views[idx].camera.pitch_deg > 0.0 && mt.num_touches == 2 {
                    // Touch angles increase clockwise in screen space. A clockwise
                    // twist moves north to the right, decreasing camera bearing.
                    let turn = ctx.data_mut(|data| {
                        data.get_temp_mut_or_default::<Twist>(response.id.with("twist"))
                            .turn(mt.start_time, -f64::from(mt.rotation_delta).to_degrees())
                    });
                    if zoom != 0. || turn != 0. || t != egui::Vec2::ZERO {
                        self.views[idx].camera.planar_gesture(
                            zoom, turn, (cursor.0 - t.x, cursor.1 - t.y), cursor, vp,
                        );
                    }
                } else {
                    // Preserve normal zoom and pan for flat maps and active tools.
                    if zoom != 0. { self.views[idx].camera.zoom_at(zoom, cursor, vp); }
                    if t != egui::Vec2::ZERO { self.views[idx].camera.pan_at((t.x, t.y), cursor, vp); }
                }
                if t != egui::Vec2::ZERO {
                    self.follow_cell = None; // a manual pan takes over the camera (pinch-zoom does not)
                }
            }
        }
        {
            let view = &mut self.views[idx];
            if view.camera_motion.advance(&mut view.camera, dt, vp, reduced) {
                self.gesture_live = true;
                ctx.request_repaint();
            }
        }
        // Long-press inspects, whatever tool is armed. A phone has no right-click and no hover,
        // and arming Interrogate first to ask "what is that" is a step nobody discovers — so the
        // press that means "tell me about this" is the press people already try.
        let long_press = !box_claimed && cfg!(target_os = "android") && response.long_touched();
        if long_press {
            // Before anything is drawn: the buzz is what says the press was heard.
            crate::platform::haptic(crate::platform::Haptic::Press);
        }
        if (response.clicked() || long_press) && quiet && !double_click_zoom && !box_claimed && self.tool != MapTool::BoxZoom {
            self.last_site_tap = None;
            self.active = idx;
            // What this press means. A long press is always an interrogation; anything else is
            // whatever the toolbar says.
            let tool = if long_press {
                MapTool::Interrogate
            } else {
                self.tool
            };
            let cam = self.views[idx].camera;
            let map_click = response.interact_pointer_pos().and_then(|pos| {
                let w = cam.pick_world((pos.x - prect.left(), pos.y - prect.top()), vp)?;
                Some((pos, crate::render::mercator::world_to_lonlat(w.0, w.1)))
            }).filter(|&(_, (lon, lat))| {
                if !long_press && self.compass_click([lon, lat], prect) {
                    ctx.request_repaint();
                    return false;
                }
                if self.map_tools.identifying() && !long_press && tool == MapTool::Interrogate {
                    self.identify_point(idx, [lon, lat], ctx);
                    return false;
                }
                // Pin mode explicitly asks for the reading underneath a warning or
                // marker. Ordinary taps continue through the normal hit tests.
                if (analysis || self.interface_pin_enabled()) && self.analysis_pick && !long_press && tool == MapTool::Interrogate {
                    self.analysis_pin = Some([lon, lat]);
                    self.analysis_pick = false;
                    ctx.request_repaint();
                    return false;
                }
                long_press || !(self.storm_inspector.place_target(idx, [lon, lat])
                    || self.handle_velocity_pin_click(idx, [lon, lat]))
            });
            if let Some((pos, (lon, lat))) = map_click {
                let lean_national = self.lean_national_active();
                // Remember the tap for the double-tap-drag zoom below.
                self.last_tap = Some((ui.input(|i| i.time), pos));
                self.storm_inspector.clear_selection();
                self.clear_environment_point();
                // Your own markers win over everything else on the map: you put them at a place you
                // chose, so a tap there means that pin, not whatever the radar drew underneath.
                // Nearest wins, so clustered markers stay individually reachable.
                let (center_lon, _) = crate::render::mercator::world_to_lonlat(cam.center.0, cam.center.1);
                let marker_hit = matches!(tool, MapTool::Interrogate | MapTool::Marker)
                    .then(|| {
                        self.settings
                            .markers
                            .iter()
                            .enumerate()
                            .filter_map(|(i, m)| {
                                let w = crate::render::mercator::lonlat_to_world(overlay::longitude_near(m.lon, center_lon), m.lat);
                                let (sx, sy) = cam.world_to_screen(w, vp);
                                let anchor = prect.min + egui::vec2(sx, sy);
                                let center = self.settings.place_style.center(anchor);
                                let d2 = anchor.distance_sq(pos).min(center.distance_sq(pos));
                                (d2 <= tap_r2(14.0)).then_some((i, d2))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(i, _)| i)
                    })
                    .flatten();
                // Let visible weather readings go through the shared bulletin
                // and layer hit tests, including near a radar site on MRMS.
                let inspect_layers = LIGHTWEIGHT_VIEWER && !long_press && !radar_only
                    && tool == MapTool::Interrogate && marker_hit.is_none();
                if inspect_layers && self.layer_cameras_on() && self.tap_camera_pin(ctx, pos, cam, prect) {
                    return None;
                }
                let layer_station = (inspect_layers && self.layer_obs_on())
                    .then(|| self.weather_layers.obs.station_at(idx, pos)).flatten();
                let layer_cell = inspect_layers.then(|| self.storm_layer_hit(idx, pos, prect, &cam)).flatten();
                let layer_hit = layer_station.is_some() || layer_cell.is_some();
                if marker_hit.is_none() && !layer_hit && lean_national && tool == MapTool::Interrogate
                    && ((self.show_radar_sites && self.try_pick_site(ctx, idx, pos, cam, prect, vp))
                        || self.open_lean_warning_on_map(ctx, lon, lat))
                {
                    return None;
                }
                // A chase partner's dot, if they published a stream with their position.
                let peer_hit = (marker_hit.is_none() && tool == MapTool::Interrogate)
                    .then(|| {
                        self.peers
                            .values()
                            .filter(|p| !p.video_url.trim().is_empty())
                            .find(|p| {
                                let w = crate::render::mercator::lonlat_to_world(p.lon, p.lat);
                                let (sx, sy) = cam.world_to_screen(w, vp);
                                let (dx, dy) =
                                    (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                dx * dx + dy * dy <= tap_r2(12.0)
                            })
                            .map(|p| (p.name.clone(), p.video_url.trim().to_string()))
                    })
                    .flatten();
                // A watch zone under the click, when nothing more specific is there.
                let zone_hit =
                    (marker_hit.is_none() && peer_hit.is_none() && tool == MapTool::Interrogate)
                        .then(|| {
                            self.settings
                                .alert_polygons
                                .iter()
                                .position(|z| point_in_ring_ll(&z.ring, lon, lat))
                        })
                        .flatten();
                // Interrogate + a click on a radar-site ring switches radars (storm features win,
                // handled inside try_pick_site). Consumes the click so no popup opens underneath.
                let picked_site = !lean_national && !layer_hit && marker_hit.is_none()
                    && tool == MapTool::Interrogate
                    && self.show_radar_sites
                    && self.try_pick_site(ctx, idx, pos, cam, prect, vp);
                // A camera site under an interrogate click wins over everything below it: the
                // markers are sparse, so a tap on one is never ambiguous.
                let cam_site = (marker_hit.is_none()
                    && !picked_site
                    && tool == MapTool::Interrogate
                    && !LIGHTWEIGHT_VIEWER && self.show_webcams && !radar_only)
                    .then(|| {
                        self.webcams
                            .iter()
                            .find(|s| {
                                let w = crate::render::mercator::lonlat_to_world(s.lon, s.lat);
                                let (sx, sy) = cam.world_to_screen(w, vp);
                                let (dx, dy) =
                                    (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                dx * dx + dy * dy <= tap_r2(12.0)
                            })
                            .cloned()
                    })
                    .flatten();
                // A live station under an interrogate click. Ranked above the FAA cameras: where
                // both sit on one airport, the card carries the camera and the telemetry.
                let station_hit = (marker_hit.is_none()
                    && !picked_site
                    && tool == MapTool::Interrogate
                    && self.show_stations)
                    .then(|| {
                        let to_screen = |lon: f64, lat: f64| {
                            let w = crate::render::mercator::lonlat_to_world(lon, lat);
                            let (sx, sy) = cam.world_to_screen(w, vp);
                            egui::pos2(prect.left() + sx, prect.top() + sy)
                        };
                        self.stations.hit(pos, tap_r2(12.0), to_screen)
                    })
                    .flatten();
                let cam_site = if station_hit.is_some() {
                    None
                } else {
                    cam_site
                };
                let dotcam_hit = (marker_hit.is_none()
                    && !picked_site
                    && station_hit.is_none()
                    && cam_site.is_none()
                    && tool == MapTool::Interrogate
                    && !LIGHTWEIGHT_VIEWER && self.show_webcams && !radar_only)
                    .then(|| {
                        self.stations.cams.iter()
                            .map(|site| {
                                let w = crate::render::mercator::lonlat_to_world(site.lon, site.lat);
                                let (sx, sy) = cam.world_to_screen(w, vp);
                                let dx = prect.left() + sx - pos.x;
                                let dy = prect.top() + sy - pos.y;
                                (site, dx * dx + dy * dy)
                            })
                            .filter(|(_, distance2)| *distance2 <= tap_r2(12.0))
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(site, _)| site.clone())
                    })
                    .flatten();
                // A surveyed damage point under an interrogate click, same rule as the cameras.
                let dat_hit = (marker_hit.is_none()
                    && !picked_site
                    && cam_site.is_none()
                    && dotcam_hit.is_none()
                    && tool == MapTool::Interrogate
                    && self.dat_request.shows(self.damage_survey_key(idx, vp)))
                    .then(|| {
                        self.dat_points
                            .iter()
                            .find(|p| {
                                let w = crate::render::mercator::lonlat_to_world(p.lon, p.lat);
                                let (sx, sy) = cam.world_to_screen(w, vp);
                                let (dx, dy) =
                                    (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                dx * dx + dy * dy <= tap_r2(10.0)
                            })
                            .cloned()
                    })
                    .flatten();
                if let Some(ob) = station_hit {
                    self.cell_popup = None;
                    self.warning_popup = None;
                    let (rt, http) = (self.spawner.clone(), self.http.clone());
                    self.stations.open_card(ob, &rt, &http, ctx);
                    return None;
                }
                match tool {
                    MapTool::BoxZoom => {} // Handled from press through release above.
                    MapTool::StormTrack => {
                        self.manual_storm_track.click([lon, lat]);
                    }
                    // Also catches the drop tool: a second marker within a finger's width of an
                    // existing one is never what someone meant, and this makes a stray drop undoable.
                    _ if marker_hit.is_some() => {
                        let marker = marker_hit.map(|i| self.settings.markers[i].id.clone());
                        if LIGHTWEIGHT_VIEWER { self.open_lean_location(marker); }
                        else { self.marker_popup = marker; }
                        self.cell_popup = None;
                        self.detail = None;
                    }
                    _ if peer_hit.is_some() => {
                        let (name, url) = peer_hit.expect("checked Some");
                        self.cell_popup = None;
                        self.watch_stream(name, url);
                    }
                    _ if zone_hit.is_some() => {
                        self.zone_popup = zone_hit;
                        self.cell_popup = None;
                    }
                    _ if picked_site => {}
                    _ if cam_site.is_some() => {
                        self.cell_popup = None;
                        self.warning_popup = None;
                        let site = cam_site.expect("checked Some");
                        self.open_webcam(&site, ctx);
                    }
                    _ if dotcam_hit.is_some() => {
                        self.cell_popup = None;
                        self.warning_popup = None;
                        let site = dotcam_hit.expect("checked Some");
                        self.open_dotcam(&site, ctx);
                    }
                    _ if dat_hit.is_some() => {
                        self.cell_popup = None;
                        self.warning_popup = None;
                        let p = dat_hit.expect("checked Some");
                        self.open_damage_point(&p, ctx);
                    }
                    MapTool::Measure => {
                        if self.measure.len() >= 2 {
                            self.measure.clear();
                        }
                        self.measure.push([lon, lat]);
                    }
                    MapTool::RegionStats => {
                        if self.region_points.len() >= 2 {
                            self.region_points.clear();
                            self.region_analysis = None;
                            self.region_pending_field = None;
                            self.radar_scatter = None;
                            self.radar_time_series = None;
                        }
                        self.region_points.push([lon, lat]);
                        if self.region_points.len() == 2 {
                            self.measure_region_field(idx);
                            let view = &self.views[idx];
                            let other = if view.moment == Moment::Reflectivity {
                                Moment::CorrelationCoefficient
                            } else {
                                Moment::Reflectivity
                            };
                            self.radar_scatter = view.volume.as_ref().filter(|_| view.show_radar).and_then(|volume| {
                                wxdata::level2::moment_pairs_in_box(
                                    &volume.scan,
                                    view.tilt,
                                    view.moment,
                                    other,
                                    self.region_points[0],
                                    self.region_points[1],
                                )
                            });
                            let center = [
                                (self.region_points[0][0] + self.region_points[1][0]) * 0.5,
                                (self.region_points[0][1] + self.region_points[1][1]) * 0.5,
                            ];
                            let moment = view.moment;
                            let tilt = view.tilt;
                            let frame_names = view
                                .timeline
                                .frames
                                .iter()
                                .map(|frame| frame.name().to_string())
                                .collect::<Vec<_>>();
                            let samples = wxdata::level2::native_time_series(
                                frame_names.iter().filter_map(|name| {
                                    self.scan_cache.peek(name).filter(|_| view.show_radar).map(std::convert::AsRef::as_ref)
                                }),
                                moment,
                                tilt,
                                center[0],
                                center[1],
                            );
                            self.radar_time_series = (!samples.is_empty()).then_some(RadarTimeSeries {
                                moment,
                                lon: center[0],
                                lat: center[1],
                                samples,
                            });
                        }
                    }
                    MapTool::Marker if LIGHTWEIGHT_VIEWER => self.new_lean_pin(lon, lat),
                    MapTool::Marker => {
                        let n = self.settings.markers.len() + 1;
                        let id = crate::settings::new_marker_id();
                        self.settings.markers.push(crate::settings::Marker {
                            id: id.clone(),
                            name: format!("Marker {n}"),
                            lat,
                            lon,
                            icon: None,
                            alert_radius_mi: crate::settings::default_alert_radius_mi(),
                            video_url: String::new(),
                            home: false,
                        });
                        if cfg!(target_arch = "wasm32") {
                            self.marker_window.open_marker(&id);
                        }
                    }
                    MapTool::CrossSection => {
                        if self.xsection_pts.len() >= 2 {
                            self.xsection_pts.clear();
                        }
                        self.xsection_pts.push([lon, lat]);
                        self.build_xsection(idx, ctx);
                    }
                    MapTool::Sounding => self.fetch_sounding(lon, lat),
                    MapTool::Forecast => self.fetch_point_forecast(ctx, lon, lat),
                    MapTool::Chase => {
                        self.chase_mode = true;
                        self.chase_pos = Some((lon, lat));
                    }
                    MapTool::Route => {
                        if self.route_waypoints.len() >= 32 {
                            self.route_waypoints.clear();
                            self.routes.clear();
                        }
                        self.route_waypoints.push([lon, lat]);
                    }
                    MapTool::Climatology => self.query_climatology(lon, lat),
                    // Drawing happens on drag, not on click; a bare click leaves no mark.
                    MapTool::Draw => {}
                    MapTool::AlertZone => self.zone_pts.push([lon, lat]),
                    // Labelled so the storm-marker shortcut below can bail out of the hit-test
                    // chain without returning from `render_pane` and costing this pane its
                    // tiles and radar for the frame.
                    MapTool::Interrogate => 'interrogate: {
                        // A tropical cyclone's own marker sits above everything else: it is the
                        // one feature whose words matter more than its geometry, and the cone
                        // polygon underneath would otherwise swallow the click.
                        let storm_hit = self
                            .show_tropical
                            .then(|| {
                                self.tropical.as_ref().and_then(|t| {
                                    t.storms
                                        .iter()
                                        .find(|s| {
                                            let w = crate::render::mercator::lonlat_to_world(
                                                s.lon, s.lat,
                                            );
                                            let (sx, sy) = cam.world_to_screen(w, vp);
                                            let (dx, dy) = (
                                                prect.left() + sx - pos.x,
                                                prect.top() + sy - pos.y,
                                            );
                                            dx * dx + dy * dy <= tap_r2(14.0)
                                        })
                                        .map(|s| s.id.clone())
                                })
                            })
                            .flatten();
                        if let Some(id) = storm_hit {
                            self.tropical_window.open = true;
                            self.tropical_window.storm_id = Some(id.clone());
                            let product = self.tropical_window.product;
                            self.fetch_tropical_text(&id, product);
                            break 'interrogate;
                        }
                        // Storm reports sit on top: a click near a report dot opens its detail.
                        let report = self
                            .show_storm_reports
                            .then(|| {
                                self.active_storm_reports().iter().find(|r| {
                                    let w = crate::render::mercator::lonlat_to_world(r.lon, r.lat);
                                    let (sx, sy) = cam.world_to_screen(w, vp);
                                    let (dx, dy) =
                                        (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                    dx * dx + dy * dy <= tap_r2(12.0)
                                })
                            })
                            .flatten()
                            .cloned();
                        // Fire incident points sit alongside the reports in the same hit test.
                        let fire = self
                            .show_fires
                            .then(|| {
                                self.fire_incidents.iter().find(|f| {
                                    let w = crate::render::mercator::lonlat_to_world(f.lon, f.lat);
                                    let (sx, sy) = cam.world_to_screen(w, vp);
                                    let (dx, dy) =
                                        (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                    dx * dx + dy * dy <= tap_r2(12.0)
                                })
                            })
                            .flatten()
                            .cloned();
                        let air = self
                            .show_aqi
                            .then(|| {
                                self.aqi.iter().find(|o| {
                                    let w = crate::render::mercator::lonlat_to_world(o.lon, o.lat);
                                    let (sx, sy) = cam.world_to_screen(w, vp);
                                    let (dx, dy) =
                                        (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                    dx * dx + dy * dy <= tap_r2(12.0)
                                })
                            })
                            .flatten()
                            .cloned();
                        if let Some(o) = air {
                            self.cell_popup = None;
                            self.warning_popup = None;
                            let c = o.color();
                            self.detail = Some(Detail {
                                outlook: None,
                                camera: None,
                                title: format!("AQI {} — {}", o.aqi, o.category_name()),
                                body: format!("{}\n{}", o.site, o.param),
                                color: [c[0], c[1], c[2], 255],
                                image: None,
                                link: None,
                                stream: None,
                            });
                        } else if let Some(f) = fire {
                            self.cell_popup = None;
                            self.warning_popup = None;
                            self.detail = Some(Detail {
                                outlook: None,
                                camera: None,
                                title: format!("{} Fire", f.name),
                                body: format!(
                                    "{}\n{}",
                                    f.acres
                                        .map(|a| format!("{a:.0} acres"))
                                        .unwrap_or_else(|| "size not reported".to_string()),
                                    f.containment
                                        .map(|c| format!("{c:.0}% contained"))
                                        .unwrap_or_else(|| "containment not reported".to_string()),
                                ),
                                color: [235, 110, 40, 255],
                                image: None,
                                link: None,
                                stream: None,
                            });
                        } else if let Some(r) = report {
                            self.cell_popup = None;
                            self.warning_popup = None;
                            self.detail = None;
                            self.open_report_detail(r);
                        } else {
                            let cell_hit = self.filters.show_cells
                                && self.cells_site.as_deref() == self.views[idx].site.as_deref()
                                && !self.active_storm_cells().is_empty();
                            let picked = cell_hit
                                .then(|| {
                                    self.active_storm_cells().iter().filter(|c| ui::priority::cell_marker_visible(c)).find(|c| {
                                        let w =
                                            crate::render::mercator::lonlat_to_world(c.lon, c.lat);
                                        let (sx, sy) = cam.world_to_screen(w, vp);
                                        let (dx, dy) =
                                            (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
                                        dx * dx + dy * dy <= tap_r2(14.0)
                                    })
                                })
                                .flatten()
                                .cloned();
                            match picked {
                                Some(c) if !c.id.is_empty()
                                    && self.storm_inspector_available(prect)
                                    && pane_overlay.key.frame == DisplayedOverlayFrame::Live => {
                                    self.detail = None;
                                    self.cell_popup = None;
                                    self.warning_popup = None;
                                    if let Some(station) = self.views[idx].site.as_deref() {
                                        self.storm_inspector.select_cell(idx, station, &c);
                                    }
                                }
                                Some(c) if !c.id.is_empty() => {
                                    self.detail = None;
                                    self.cell_popup = Some(c);
                                }
                                Some(c) => {
                                    self.cell_popup = None;
                                    self.detail = Some(Detail {
                                        outlook: None,
                                        camera: None,
                                        title: c.title.clone(),
                                        body: c.summary(),
                                        color: cell_color(c.kind),
                                        image: None,
                                        link: None,
                                        stream: None,
                                    });
                                }
                                None => {
                                    // Warnings/watches open the warning window (deduped by alert id
                                    // across MultiPolygon parts); other features use the generic popup.
                                    let (before, after) = self.overlays.split_at(self.alert_overlay_index);
                                    let (before, after) = if radar_only { (&[][..], &[][..]) } else { (before, after) };
                                    let features = crate::field_atlas::Features([before, &pane_overlay.alerts, after]);
                                    let hits = overlay::hit_all(features.iter(), lon, lat);
                                    let cards = ui::warning_window::cards_for_hits(&hits);
                                    if !cards.is_empty() {
                                        self.warning_context.warning_point(&cards[0].info, [lon, lat]);
                                        let mut panel = ui::warning_window::WarningPopup::new(
                                            cards, pane_overlay.key.frame == DisplayedOverlayFrame::Live,
                                        );
                                        panel.cell = layer_cell.map(Box::new);
                                        panel.station = layer_station;
                                        self.open_bulletin_panel(panel);
                                        ctx.request_repaint();
                                    } else if let Some(cell) = layer_cell {
                                        self.select_layer_cell(cell);
                                        ctx.request_repaint();
                                    } else if let Some(station) = layer_station {
                                        self.weather_layers.obs.select_station(station);
                                        self.warning_popup = None;
                                        self.detail = None;
                                        self.cell_popup = None;
                                        self.inspect_weather_layer(weather_layers::Layer::Obs);
                                        ctx.request_repaint();
                                    } else if hits
                                        .iter()
                                        .any(|f| f.kind == overlay::FeatureKind::TropicalCone)
                                    {
                                        self.detail = None;
                                        if let Some(id) = self
                                            .tropical
                                            .as_ref()
                                            .and_then(|t| nearest_tropical_id(&t.storms, lon, lat))
                                        {
                                            self.tropical_window.open = true;
                                            self.tropical_window.storm_id = Some(id.clone());
                                            self.fetch_tropical_text(
                                                &id,
                                                self.tropical_window.product,
                                            );
                                        }
                                    } else {
                                        self.warning_popup = None;
                                        let convective = hits.first().is_some_and(|f| f.kind == overlay::FeatureKind::ConvectiveOutlook);
                                        self.detail = hits.first().map(|f| Detail {
                                            outlook: None,
                                            camera: None,
                                            title: f.title.clone(),
                                            body: f.detail.clone(),
                                            color: f.stroke,
                                            image: None,
                                            link: None,
                                            stream: None,
                                        });
                                        if convective { self.select_outlook_at(ctx, lon, lat); }
                                        if self.detail.is_none() && !radar_only && !self.comparing_forecast() {
                                            if (analysis || self.interface_pin_enabled()) && !long_press && !egui::Popup::is_any_open(ctx) {
                                                self.analysis_pin = Some([lon, lat]);
                                                ctx.request_repaint();
                                            } else {
                                                self.select_environment_point(idx, [lon, lat], cam, prect, pos);
                                            }
                                        }
                                        if self.detail.is_none()
                                            && pane_style.ndfd_point().is_some()
                                            && !self.views[idx].show_radar
                                            && self.views[idx].fields_on.is_empty()
                                        {
                                            self.fetch_ndfd_point(ctx, idx, pane_style, lon, lat);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(PaneInput { response, map_input, box_claimed })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn twist_filters_pinch_jitter_and_resets_on_a_new_gesture() {
        let mut twist = super::Twist::default();
        for delta in [3., -2., -4., 3., 2., 3.] {
            assert_eq!(twist.turn(1., delta), 0.);
        }
        assert_eq!(twist.turn(1., 1.), 1.);
        assert_eq!(twist.turn(1., -2.), -2.);
        assert_eq!(twist.turn(2., -1.), 0.);
        assert_eq!(twist.turn(2., -6.), -2.);
    }
}

#[cfg(test)]
mod pan_key_tests {
    use super::MapKeys;
    use egui::{Event, Key, Modifiers, Vec2};

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
    }

    #[test]
    fn wasd_taps_and_holds_are_screen_relative_and_stop_on_release() {
        let ctx = egui::Context::default();
        let mut pan = MapKeys::default();
        let mut frame = |events, blocked| {
            let _ = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |_| {});
            ctx.input(|i| pan.delta(i, blocked))
        };
        for (k, axis) in [(Key::W, Vec2::Y), (Key::A, Vec2::X), (Key::S, -Vec2::Y), (Key::D, -Vec2::X)] {
            assert_eq!(frame(vec![key(k, true), key(k, false)], false), axis * 18.);
            assert_eq!(frame(vec![], false), Vec2::ZERO);
        }
        let diagonal = frame(vec![key(Key::W, true), key(Key::D, true)], false);
        assert!(diagonal.x < 0. && diagonal.y > 0. && (diagonal.length() - 18.).abs() < 0.01);
        assert!(frame(vec![], false).y > 0.);
        assert_eq!(frame(vec![], true), Vec2::ZERO);
        assert_eq!(frame(vec![], false), Vec2::ZERO);
        assert_eq!(frame(vec![key(Key::S, true)], true), Vec2::ZERO);
        assert_eq!(frame(vec![], false), Vec2::ZERO);
    }

    #[test]
    fn zoom_keys_only_accept_fresh_unmodified_map_presses() {
        let mut i = egui::InputState::default();
        i.focused = true;
        for (k, step) in [(Key::Z, 1), (Key::PageUp, 1), (Key::X, -1), (Key::PageDown, -1)] {
            i.events = vec![key(k, true), key(k, false)];
            assert_eq!(super::zoom_steps(&i, false), step);
            assert_eq!(super::zoom_steps(&i, true), 0);
            i.focused = false;
            assert_eq!(super::zoom_steps(&i, false), 0);
            i.focused = true;
            if let Event::Key { repeat, .. } = &mut i.events[0] { *repeat = true; }
            assert_eq!(super::zoom_steps(&i, false), 0);
            i.events[0] = key(k, true);
            if let Event::Key { modifiers, .. } = &mut i.events[0] { *modifiers = Modifiers::CTRL; }
            assert_eq!(super::zoom_steps(&i, false), 0);
        }
        i.events = vec![key(Key::Z, true), key(Key::X, true)];
        assert_eq!(super::zoom_steps(&i, false), 0);
    }

    #[test]
    fn zoom_holds_use_elapsed_time_and_stop_without_a_fresh_press() {
        for (k, step) in [(Key::Z, 1), (Key::PageUp, 1), (Key::X, -1), (Key::PageDown, -1)] {
            let mut keys = MapKeys::default();
            let mut i = egui::InputState::default();
            i.focused = true;
            i.time = 1.;
            i.keys_down.insert(k);
            i.events = vec![key(k, true)];
            assert_eq!(keys.zoom(&i, false), (step, 0.));
            i.events.clear();
            i.time = 1.2;
            assert_eq!(keys.zoom(&i, false), (0, 0.));
            i.time = 1.35;
            let (taps, delta) = keys.zoom(&i, false);
            assert_eq!(taps, 0);
            assert!((delta - 0.175 * f64::from(step)).abs() < 1e-6);
            i.time = 3.;
            assert!(keys.zoom(&i, false).1.abs() <= 0.351);
            i.keys_down.clear();
            i.events = vec![key(k, false)];
            i.time = 3.1;
            assert_eq!(keys.zoom(&i, false), (0, 0.));
            assert!(keys.zoom_hold.is_none());

            for cause in ["dialog", "blur", "modifier", "opposite"] {
                i.keys_down.insert(k);
                i.events = vec![key(k, true)];
                assert_eq!(keys.zoom(&i, false), (step, 0.));
                i.events.clear();
                i.time += 0.5;
                i.focused = cause != "blur";
                if cause == "modifier" { i.modifiers = Modifiers::CTRL; }
                if cause == "opposite" {
                    i.keys_down.insert(if step > 0 { Key::PageDown } else { Key::Z });
                }
                assert_eq!(keys.zoom(&i, cause == "dialog"), (0, 0.));
                i.keys_down.retain(|key| *key == k);
                i.focused = true;
                i.modifiers = Modifiers::NONE;
                i.time += 0.5;
                assert_eq!(keys.zoom(&i, false), (0, 0.), "{cause}");
            }
        }
    }

    #[test]
    fn wasd_ignores_shortcuts_blur_and_opposing_keys() {
        let mut pan = MapKeys::default();
        let mut i = egui::InputState::default();
        i.events = vec![key(Key::S, true)];
        i.keys_down.insert(Key::S);
        i.modifiers = Modifiers::CTRL;
        assert_eq!(pan.delta(&i, false), Vec2::ZERO);
        i.modifiers = Modifiers::NONE;
        i.events.clear();
        assert_eq!(pan.delta(&i, false), Vec2::ZERO);
        i.events = vec![key(Key::S, true), key(Key::W, true)];
        i.keys_down.insert(Key::W);
        assert_eq!(pan.delta(&i, false), Vec2::ZERO);
        i.focused = false;
        i.events.clear();
        i.keys_down.remove(&Key::W);
        assert_eq!(pan.delta(&i, false), Vec2::ZERO);
        i.focused = true;
        assert_eq!(pan.delta(&i, false), Vec2::ZERO);
    }
}
