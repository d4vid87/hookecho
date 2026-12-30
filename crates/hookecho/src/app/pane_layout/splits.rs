//! Resolve visual slots to stable pane indices. Rendering, sampling, captures
//! and pointer input all consume this one set of rectangles.
use super::*;
use crate::settings::radar_layout::Grid;
use egui::Rect;

#[derive(Clone, Copy)]
pub(in crate::app) struct Divider {
    pub bounds: Rect,
    pub axis: usize,
    pub edge: f32,
}

impl Divider {
    pub fn percentage(self, p: egui::Pos2) -> u8 {
        let a = self.axis;
        ((p[a] - self.bounds.min[a] - 1.) * 100. / (self.bounds.size()[a] - 2.).max(1.))
            .round()
            .clamp(15., 85.) as u8
    }
}

pub(in crate::app) struct Split {
    pub panes: [Rect; 4],
    pub dividers: [Option<Divider>; 3],
}

impl Grid {
    pub(in crate::app) fn split(self, full: Rect, count: usize) -> Split {
        debug_assert!(matches!(count, 2 | 4));
        let mut out = Split {
            panes: [Rect::NOTHING; 4],
            dividers: [None; 3],
        };
        let mut pair = |bounds: Rect, axis: usize, i: usize| {
            let gap = 2.0_f32.min(bounds.size()[axis].max(0.) * 0.1);
            let span = (bounds.size()[axis] - gap).max(0.);
            let min = [240_f32, 158.][axis].min(span / 2.);
            let mut a = bounds;
            let mut b = bounds;
            a.max[axis] =
                bounds.min[axis] + (span * f32::from(self.shares[i]) / 100.).clamp(min, span - min);
            b.min[axis] = a.max[axis] + gap;
            out.dividers[i] = Some(Divider {
                bounds,
                axis,
                edge: a.max[axis] + gap / 2.,
            });
            [a, b]
        };
        let axis = usize::from(self.rows);
        for (group, r) in pair(full, axis, 0).into_iter().enumerate() {
            if count == 2 {
                out.panes[self.order[group] as usize] = r;
            } else {
                for (item, child) in pair(r, 1 - axis, group + 1).into_iter().enumerate() {
                    let slot = if self.rows {
                        group * 2 + item
                    } else {
                        item * 2 + group
                    };
                    out.panes[self.order[slot] as usize] = child;
                }
            }
        }
        out
    }
}

impl HookEchoApp {
    pub(in crate::app) fn desktop_grid(&self) -> Option<Grid> {
        if self.phone_active || !self.analysis_grid() || self.embed {
            return None;
        }
        let l = self.desktop_layout();
        let grid = if self.views.len() == 2 {
            l.dual
        } else {
            l.quad
        };
        grid.or_else(|| self.layout_draft.is_some().then(Grid::default))
    }

    pub(in crate::app) fn desktop_rects(&self, ctx: &egui::Context, full: Rect) -> Vec<Rect> {
        let n = self.views.len();
        if let Some(grid) = self.desktop_grid() {
            return grid.split(full, n).panes[..n].to_vec();
        }
        pane_rects(
            full,
            n,
            ctx.data(|d| d.get_temp(egui::Id::new(COMPARE_ORIENTATION))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::mercator::Camera;
    use egui::{pos2, vec2};

    #[test]
    fn swapped_slots_preserve_camera_picks_and_divider_position() {
        let full = Rect::from_min_size(pos2(12., 180.), vec2(1302., 840.));
        let grid = Grid {
            shares: [65, 35, 60],
            order: [1, 0, 3, 2],
            ..Default::default()
        };
        let split = grid.split(full, 2);
        assert_eq!(split.panes[1].width(), 845.);
        assert_eq!(split.panes[0].width(), 455.);
        assert_eq!(split.panes[1].left(), full.left());
        for (i, r) in split.panes[..2].iter().enumerate() {
            let cam = Camera::at_lonlat(-97. + i as f64, 32., 9.);
            let px = r.center() - r.min;
            assert_eq!(
                cam.pick_world((px.x, px.y), (r.width(), r.height())),
                Some(cam.center)
            );
        }
        for (i, d) in grid
            .split(full, 4)
            .dividers
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut p = d.bounds.center();
            p[d.axis] = d.edge;
            assert_eq!(d.percentage(p), grid.shares[i]);
        }
    }

    #[test]
    fn desktop_splits_fit_without_overlap_even_after_window_shrinks() {
        for rows in [true, false] {
            for n in [2, 4] {
                for size in [vec2(1300., 900.), vec2(400., 212.), vec2(815., 405.)] {
                    let full = Rect::from_min_size(pos2(10., 120.), size);
                    let grid = Grid {
                        rows,
                        shares: [15, 85, 25],
                        order: [1, 0, 3, 2],
                        ..Default::default()
                    };
                    let split = grid.split(full, n);
                    for (i, r) in split.panes[..n].iter().enumerate() {
                        assert!(r.is_positive() && full.contains_rect(*r));
                        assert!(!split.panes[..i].iter().any(|other| other.intersects(*r)));
                    }
                    let gaps = split
                        .dividers
                        .iter()
                        .flatten()
                        .map(|d| d.bounds.size()[1 - d.axis] * 2.)
                        .sum::<f32>();
                    let covered = split.panes[..n].iter().map(|r| r.area()).sum::<f32>();
                    assert!((covered + gaps - full.area()).abs() < 1.);
                }
            }
        }
    }
}
