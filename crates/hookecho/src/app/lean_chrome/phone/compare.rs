//! Phone comparisons keep the radar under the user's finger, including archive
//! position, filters and camera. A swap changes the rectangles, never the pane
//! identities used by asynchronous frame requests and GPU textures.
use super::*;
use crate::app::pane_layout::{pane_rects, STORM_ANALYSIS_MOMENTS};
use crate::workspace::PaneSnap;

const REVERSED: &str = "phone_compare_reversed";

fn compare_rects(screen: Rect, map: Rect, count: usize, reversed: bool) -> Vec<Rect> {
    // The dock can make the remaining map wider than tall on short phones.
    // Rotate the split with the device, not when a panel opens.
    let mut rects = pane_rects(map, count, Some(screen.height() >= screen.width()));
    if count == 2 && reversed {
        rects.swap(0, 1);
    }
    rects
}

fn next_product(views: &[MapView]) -> Moment {
    STORM_ANALYSIS_MOMENTS
        .into_iter()
        .find(|&m| {
            !views
                .iter()
                .any(|v| v.show_radar && v.custom_product.is_none() && v.moment == m)
        })
        .unwrap_or(Moment::Reflectivity)
}

impl HookEchoApp {
    pub(in crate::app) fn phone_compare(&mut self, ctx: &Context, count: usize) {
        if !matches!(count, 1 | 2 | 4) {
            return;
        }
        if self.comparing_forecast() || self.lean_national_active() || self.worldwide_view() {
            self.open_lean_radar(ctx);
        }
        let old = self.views.len();
        if old == 1 && count > 1 {
            self.radar_session = Some(self.capture_mode_session());
        }
        if old != count {
            let source = &self.views[self.active];
            let pane = PaneSnap::capture(source);
            let mut session = PaneSession::capture(source);
            let (speed, playing) = (source.timeline.speed, source.timeline.playing);
            let retain = (self.active >= count).then(|| source.fields_on.clone());
            self.set_pane_count(count);
            if let Some(fields) = retain {
                // Collapsing from a lower pane should keep the selected product.
                // Drop stale asynchronous results belonging to its previous occupant.
                let view = &mut self.views[self.active];
                view.reset_radar_provider();
                view.clear_presentation();
                pane.apply(view);
                session.restore(view);
                view.camera_motion.cancel();
                view.recenter_on_ready = false;
                view.fields_on = fields;
                view.timeline.speed = speed;
                view.timeline.playing = playing;
                self.pane_upload_tokens.remove(&self.active);
            }
            // Cuts belong to the source moment. Siblings instead align against
            // its volume and expose the actual sweep times in their headers.
            session.cut = None;
            session.cut_playback = false;
            session.follow_low_cut = false;
            for i in old..count {
                let moment = next_product(&self.views[..i]);
                let view = &mut self.views[i];
                pane.apply(view);
                session.restore(view);
                view.timeline.speed = speed;
                view.recenter_on_ready = false;
                view.show_radar = true;
                view.fields_on.clear();
                view.custom_product = None;
                view.moment = moment;
                view.srv = false;
            }
            ctx.data_mut(|d| d.remove::<bool>(Id::new(REVERSED)));
        }
        let linked = count > 1;
        self.analyst_open = linked;
        self.analyst_inspector_open = false;
        self.analysis_focus = false;
        self.analysis_pick = false;
        self.link_cameras = linked;
        self.link_times = linked;
        self.lock_source_frame = linked;
        self.active_workspace = linked.then(|| "Analysis".into());
        self.sync_weather_layers(ctx);
        self.rebuild_overlays();
        ctx.request_repaint();
    }

    pub(in crate::app) fn phone_pane_rects(&self, ctx: &Context, map: Rect) -> Vec<Rect> {
        let reversed = ctx.data(|d| d.get_temp::<bool>(Id::new(REVERSED)).unwrap_or(false));
        compare_rects(ctx.content_rect(), map, self.views.len(), reversed)
    }

    pub(in crate::app) fn phone_swap(&self, ctx: &Context) {
        ctx.data_mut(|d| {
            let reversed = d.get_temp_mut_or_default::<bool>(Id::new(REVERSED));
            *reversed = !*reversed;
        });
        ctx.request_repaint();
    }

    pub(in crate::app) fn phone_pane_tools(&mut self, ctx: &Context, map: Rect) {
        if !self.analysis_grid()
            || self.analysis_focus
            || self.views.len() != 2
            || map.height() < 104.
        {
            return;
        }
        let screen = ctx.content_rect();
        let stacked = screen.height() >= screen.width();
        let center = if stacked {
            // Keep the swap target in the reserved space beside the second
            // header, clear of the upper pane's color scale.
            pos2(map.right() - 34., map.center().y + 32.)
        } else {
            map.center()
        };
        let size = vec2(48., 48.);
        let accent = paint().accent;
        let area = egui::Area::new(Id::new("phone_compare_swap"))
            .movable(false)
            .order(egui::Order::Middle)
            .fixed_pos(center - size * 0.5)
            .default_size(size)
            .constrain_to(map)
            .show(ctx, |ui| {
                let (_, rect) = ui.allocate_space(size);
                let swap = hit(ui, rect, "Swap panes");
                let radius = if swap.is_pointer_button_down_on() {
                    21.
                } else {
                    23.
                };
                ui.painter()
                    .circle(rect.center(), radius, NIGHT, Stroke::new(1.5, accent));
                label(
                    ui,
                    rect,
                    Align2::CENTER_CENTER,
                    if stacked {
                        ph::ARROWS_DOWN_UP
                    } else {
                        ph::ARROWS_LEFT_RIGHT
                    },
                    23.,
                    accent,
                );
                swap.clicked()
            });
        self.mobile_occlusion.push(area.response.rect);
        if area.inner {
            self.phone_swap(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_compare_builds_distinct_products_without_replacing_the_selected_one() {
        let camera = crate::render::mercator::Camera::at_lonlat(-97., 35., 8.);
        let mut panes = vec![MapView::new(Some("KTLX".into()), camera)];
        for expected in &STORM_ANALYSIS_MOMENTS[1..] {
            let mut pane = MapView::new(Some("KTLX".into()), camera);
            pane.moment = next_product(&panes);
            assert_eq!(pane.moment, *expected);
            panes.push(pane);
        }
        assert_eq!(next_product(&panes[1..]), Moment::Reflectivity);
    }

    #[test]
    fn phone_compare_follows_screen_orientation_and_swap_preserves_pane_sizes() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(390., 740.));
        let map = Rect::from_min_size(pos2(0., 90.), vec2(390., 320.));
        let dual = compare_rects(screen, map, 2, false);
        assert!(dual[0].bottom() < dual[1].top());
        assert_eq!(compare_rects(screen, map, 2, true), vec![dual[1], dual[0]]);
        let wide = compare_rects(map, map, 2, false);
        assert!(wide[0].right() < wide[1].left());
        assert_eq!(
            compare_rects(screen, map, 4, true),
            compare_rects(screen, map, 4, false)
        );
    }
}
