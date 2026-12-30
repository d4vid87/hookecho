//! One frame-level label placer, shared by every layer that draws text or a symbol on the map.
//!
//! Each layer used to keep its own `Vec<Rect>` and greedily skip anything that overlapped
//! something *it* had already drawn. Three of those existed, so a METAR plot could sit on top of
//! a city name and a river gauge on top of both: each declutter was correct and the map still
//! came out overlapped.
//!
//! This is the same greedy algorithm with two things added. The occupancy is shared, so a layer
//! sees what every earlier layer took. And a label that was drawn last frame is offered its slot
//! before any newcomer in its tier, which is what stops names flickering in and out while you pan
//! — without stickiness a label at the edge of a collision wins and loses on alternate frames.
//!
//! ponytail: greedy by priority, no annealing and no nudging labels off their anchors. A label
//! either fits where it belongs or it is not drawn.

use std::collections::HashSet;
use crate::vector_tiles::RoadShield;

/// Draw priority. Higher-priority layers reserve first, so a warning label can never be squeezed
/// out by a river gauge that happened to be drawn earlier.
///
/// The order here *is* the order layers must call [`Placer::place`] in; [`Placer::place`] asserts
/// it in debug builds, so getting the draw order wrong is a test failure rather than a subtle
/// visual regression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Warnings and storm cells — the things the app exists to show.
    Warning,
    /// City and town names from the vector basemap.
    Place,
    /// Surface observations.
    Station,
    /// User placefile text.
    Placefile,
    /// River gauges, points of interest: useful, never at the expense of the above.
    Minor,
}

/// A stable identity for one label across frames. Anything hashable that names the *object*, not
/// its position — the position is what moves.
pub type LabelKey = u64;

/// Hash a string id into a [`LabelKey`].
pub fn key(s: &str) -> LabelKey {
    // ponytail: FNV-1a. This only has to separate labels within one frame's occupancy set.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Tile coverage owns the rank order. Only previous-frame visibility changes during a zoom.
#[derive(Default)]
pub(crate) struct BasemapLabels {
    tiers: [Vec<(LabelKey, crate::vector_tiles::PlaceLabel)>; 4],
}

impl BasemapLabels {
    pub fn new(labels: Vec<crate::vector_tiles::PlaceLabel>, interstate_center: Option<(f64, f64)>) -> Self {
        let mut ranked = Self::default();
        for label in labels {
            let mut id = key(&label.name);
            if label.shield != crate::vector_tiles::RoadShield::None {
                id ^= label.world[0].to_bits().rotate_left(32) ^ label.world[1].to_bits();
            }
            ranked.tiers[usize::from(label.priority())].push((id, label));
        }
        for (i, tier) in ranked.tiers.iter_mut().enumerate() {
            // Start each corridor near the camera instead of the first tile's edge.
            // Only rank anchors on a tile cache rebuild, never per frame.
            if let Some((cx, cy)) = interstate_center.filter(|_| i == 1) {
                let distance = |p: [f64; 2]| (p[0] - cx).powi(2) + (p[1] - cy).powi(2);
                tier.sort_by(|(_, a), (_, b)| a.rank.cmp(&b.rank)
                    .then_with(|| distance(a.world).total_cmp(&distance(b.world))));
            } else {
                tier.sort_by_key(|(_, label)| label.rank);
            }
        }
        ranked
    }

    pub fn len(&self) -> usize {
        self.tiers.iter().map(Vec::len).sum()
    }

    pub fn draw_order(&self) -> impl Iterator<Item = (LabelKey, &crate::vector_tiles::PlaceLabel, bool)> {
        self.tiers.iter().flat_map(|tier| {
            tier.iter().map(|(id, label)| (*id, label, true))
                .chain(tier.iter().map(|(id, label)| (*id, label, false)))
        })
    }
}

/// Minimum distance between two shields, in screen points. Opposite carriageways
/// share a number, but parallel interstates should each get a shield.
pub(crate) fn shield_spacing(
    palette: crate::basemap_style::Palette,
    zoom: f64,
    a: (&str, RoadShield),
    b: (&str, RoadShield),
) -> f32 {
    let obsidian = palette.shared_roads();
    if obsidian && a.1 == RoadShield::Interstate && b.1 == RoadShield::Interstate {
        if a.0 != b.0 { return 46.0; }
        return if zoom < 7.0 { 290.0 } else if zoom < 10.0 { 220.0 } else { 200.0 };
    }
    if a == b {
        if palette.radar_roads() && zoom < 12.0 { return f32::INFINITY; }
        return if zoom < 8.0 { 160.0 } else { 220.0 };
    }
    if obsidian && zoom < 10.0 { 72.0 } else { 0.0 }
}

// Label keys have already been hashed. Reuse the tile cache's fast hasher for
// both visibility passes, keeping full key equality checks.
type LabelKeys = HashSet<LabelKey, lru::DefaultHasher>;

pub(crate) struct FocusedPlaces {
    labels: Vec<(LabelKey, crate::vector_tiles::PlaceLabel)>,
    keys: LabelKeys,
}

impl FocusedPlaces {
    pub(crate) fn new(labels: Vec<(LabelKey, crate::vector_tiles::PlaceLabel)>) -> Self {
        Self { keys: labels.iter().map(|(id, _)| *id).collect(), labels }
    }

    pub(crate) fn contains(&self, key: LabelKey) -> bool { self.keys.contains(&key) }

    pub(crate) fn draw_order(&self) -> impl Iterator<Item = (LabelKey, &crate::vector_tiles::PlaceLabel, bool)> {
        self.labels.iter().map(|(id, label)| (*id, label, true))
            .chain(self.labels.iter().map(|(id, label)| (*id, label, false)))
    }
}

// Most labels span only one or two rows. Clamp offscreen coordinates to the
// outer rows so even very large or partially clipped symbols stay searchable.
const ROWS: usize = 32;

fn occupied_rows(rect: egui::Rect) -> std::ops::RangeInclusive<usize> {
    let row = |y: f32| ((y / 64.0) as usize).min(ROWS - 1);
    let (a, b) = (row(rect.min.y), row(rect.max.y));
    // Rect::intersects counts touching edges, including at a row boundary.
    a.min(b)..=a.max(b)
}

#[derive(Default)]
pub struct Placer {
    taken: [Vec<egui::Rect>; ROWS],
    /// Keys that were drawn on the previous frame.
    shown_last: LabelKeys,
    /// Keys drawn so far this frame; becomes `shown_last` at the next [`Self::begin`].
    shown_now: LabelKeys,
    /// Highest priority seen this frame, to catch a layer reserving out of order.
    last_priority: Option<Priority>,
}

impl Placer {
    /// Start a frame. Call once, before any layer places anything.
    pub fn begin(&mut self) {
        self.begin_pane();
        std::mem::swap(&mut self.shown_last, &mut self.shown_now);
        self.shown_now.clear();
    }

    /// Each pane has its own clipped map and priority pass. Keep visibility history for the
    /// frame, but don't let a rectangle clipped at one pane's edge suppress a neighbor's text.
    pub fn begin_pane(&mut self) {
        for row in &mut self.taken {
            row.clear();
        }
        self.last_priority = None;
    }

    /// Fixed map symbols need collision space but have no text visibility history.
    pub fn reserve_symbols(&mut self, bounds: &[egui::Rect]) {
        for &rect in bounds {
            for row in &mut self.taken[occupied_rows(rect)] {
                row.push(rect);
            }
        }
    }

    /// Was this label drawn on the previous frame? Layers sort their candidates by this first, so
    /// a label that is already on screen gets its slot back before a newcomer takes it.
    pub fn was_shown(&self, key: LabelKey) -> bool {
        self.shown_last.contains(&key)
    }

    /// Reserve `rect` for `key`. Returns false if it collides with something already reserved, in
    /// which case the caller draws nothing.
    pub fn place(&mut self, key: LabelKey, rect: egui::Rect, priority: Priority) -> bool {
        debug_assert!(
            self.last_priority.is_none_or(|p| p <= priority),
            "label layers must reserve in priority order: {priority:?} after {:?}",
            self.last_priority
        );
        self.last_priority = Some(priority);
        let rows = &mut self.taken[occupied_rows(rect)];
        if rows.iter().any(|row| row.iter().any(|r| r.intersects(rect))) {
            return false;
        }
        for row in rows {
            row.push(rect);
        }
        self.shown_now.insert(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(10.0, 10.0))
    }

    #[test]
    fn cached_basemap_order_keeps_priorities_stickiness_and_distinct_shield_anchors() {
        use crate::vector_tiles::{PlaceLabel, RoadShield};
        let label = |name: &str, rank, city, shield, x| PlaceLabel {
            world: [x, 0.5], name: name.into(), rank, city, shield, min_zoom: 0.0,
        };
        let labels = BasemapLabels::new(vec![
            label("Main St", 160, false, RoadShield::None, 0.5),
            label("35", 100, false, RoadShield::Interstate, 0.4),
            label("Dallas", 1, true, RoadShield::None, 0.5),
            label("Fort Worth", 2, true, RoadShield::None, 0.5),
            label("35", 100, false, RoadShield::Interstate, 0.6),
        ], None);
        let mut placer = Placer::default();
        for (id, item, first_pass) in labels.draw_order() {
            if first_pass && (item.name == "Fort Worth" || item.world[0] == 0.6) {
                assert!(placer.place(id, r(item.world[0] as f32 * 1_000.0, 0.0), Priority::Place));
            }
        }
        placer.begin();
        let names: Vec<_> = labels.draw_order()
            .filter(|(id, _, returning)| placer.was_shown(*id) == *returning)
            .map(|(_, item, _)| (item.name.as_str(), item.world[0]))
            .collect();
        assert_eq!(names, [("Fort Worth", 0.5), ("Dallas", 0.5), ("35", 0.6),
            ("35", 0.4), ("Main St", 0.5)]);
    }

    #[test]
    fn obsidian_prefers_central_through_routes_and_repeats_long_corridors() {
        use crate::basemap_style::Palette;
        use RoadShield::{Interstate, Us};
        let route = |name: &str, x, rank| crate::vector_tiles::PlaceLabel {
            world: [x, 0.5], name: name.into(), rank, city: false, shield: Interstate, min_zoom: 6.0,
        };
        let labels = BasemapLabels::new(vec![
            route("20", 0.1, 90), route("635", 0.5, 100),
            route("30", 0.52, 90), route("20", 0.45, 90),
        ], Some((0.5, 0.5)));
        let ranked: Vec<_> = labels.draw_order().filter(|(_, _, first)| *first)
            .map(|(_, l, _)| (l.name.as_str(), l.world[0])).collect();
        assert_eq!(ranked, [("30", 0.52), ("20", 0.45), ("20", 0.1), ("635", 0.5)]);

        let i20 = ("20", Interstate);
        let i30 = ("30", Interstate);
        for z in [6., 7.5, 9., 10.5, 12., 14.] {
            let gap = |route| shield_spacing(Palette::Obsidian, z, i20, route);
            assert!((190.0..=300.0).contains(&gap(i20)));
            assert!((35.0..=55.0).contains(&gap(i30)));
        }
        let us67 = ("67", Us);
        assert!(shield_spacing(Palette::Obsidian, 9., us67, us67).is_infinite());
        assert!(shield_spacing(Palette::HighwaySpine, 9., i20, i20).is_infinite());
    }

    #[test]
    fn shared_roads_check_other_route_names() {
        use crate::basemap_style::Palette;
        let i20 = ("20", RoadShield::Interstate);
        for palette in Palette::ALL.into_iter().chain([Palette::HybridOverlay, Palette::TerrainOverlay]) {
            if palette.shared_roads() {
                assert_eq!(shield_spacing(palette, 9., i20, ("30", RoadShield::Interstate)),
                    shield_spacing(Palette::Obsidian, 9., i20, ("30", RoadShield::Interstate)));
                continue;
            }
            for zoom in [6.0, 8.0, 10.0, 12.0, 14.0] {
                for shield in [RoadShield::Interstate, RoadShield::Us, RoadShield::State, RoadShield::Other] {
                    assert_eq!(shield_spacing(palette, zoom, i20, ("30", shield)), 0.0);
                }
                assert!(shield_spacing(palette, zoom, i20, i20) > 0.0);
            }
        }
    }

    #[test]
    fn pane_priority_restarts_without_forgetting_frame_visibility() {
        let mut p=Placer::default();p.begin();p.begin_pane();
        assert!(p.place(key("first"),r(0.0,0.0),Priority::Minor));
        p.begin_pane();assert!(p.place(key("second"),r(0.0,0.0),Priority::Warning));
        p.begin();assert!(p.was_shown(key("first")));assert!(p.was_shown(key("second")));
    }

    #[test]
    fn overlapping_labels_lose_and_disjoint_ones_do_not() {
        let mut p = Placer::default();
        p.begin();
        assert!(p.place(key("a"), r(0.0, 0.0), Priority::Place));
        assert!(!p.place(key("b"), r(5.0, 5.0), Priority::Place));
        assert!(p.place(key("c"), r(50.0, 50.0), Priority::Place));
    }

    #[test]
    fn row_index_matches_a_full_scan_across_pans_and_panes() {
        let mut placer = Placer::default();
        let mut last = HashSet::new();
        for frame in 0..4 {
            placer.begin();
            let mut shown = HashSet::new();
            for pane in 0..2 {
                placer.begin_pane();
                let mut taken = vec![
                    r(0.0, 54.0), // touches the next row at exactly 64 points
                    egui::Rect::from_min_size(egui::pos2(200.0, -90.0), egui::vec2(25.0, 375.0)),
                    r(88.0, 2600.0),
                ];
                placer.reserve_symbols(&taken);
                let edge_cases = [r(10.0, 64.0), r(190.0, 235.0), r(80.0, 2601.0)];
                let candidates = (0..512).map(|i| {
                    let x = (i * 151 % 830 + frame * 5) as f32;
                    let y = (i * 137 % 1560 + pane * 1100 + frame * 3) as f32 - 80.0;
                    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(70.0, 28.0))
                });
                for (id, rect) in edge_cases.into_iter().chain(candidates).enumerate() {
                    let id = id as u64 + 1000 * pane as u64;
                    assert_eq!(placer.was_shown(id), last.contains(&id));
                    let fits = !taken.iter().any(|r| r.intersects(rect));
                    assert_eq!(placer.place(id, rect, Priority::Place), fits);
                    if fits {
                        taken.push(rect);
                        shown.insert(id);
                    }
                }
            }
            last = shown;
        }
    }

    /// The whole point of sharing one placer: a later layer must see what an earlier one took.
    #[test]
    fn occupancy_is_shared_across_layers() {
        let mut p = Placer::default();
        p.begin();
        assert!(p.place(key("city"), r(0.0, 0.0), Priority::Place));
        assert!(!p.place(key("metar"), r(4.0, 4.0), Priority::Station));
        assert!(!p.place(key("gauge"), r(2.0, 2.0), Priority::Minor));
    }

    /// Stickiness: the caller asks about the previous frame and offers returning labels first,
    /// which is what keeps a contested label from alternating frame to frame.
    #[test]
    fn a_label_drawn_last_frame_is_known_next_frame() {
        let mut p = Placer::default();
        p.begin();
        assert!(!p.was_shown(key("a")));
        p.place(key("a"), r(0.0, 0.0), Priority::Place);
        // Still the same frame: `was_shown` is about the previous one.
        assert!(!p.was_shown(key("a")));
        p.begin();
        assert!(p.was_shown(key("a")));
        // Dropped for a frame, and it is no longer sticky.
        p.begin();
        assert!(!p.was_shown(key("a")));
    }

    #[test]
    fn a_frame_starts_empty() {
        let mut p = Placer::default();
        p.begin();
        assert!(p.place(key("a"), r(0.0, 0.0), Priority::Place));
        p.begin();
        assert!(p.place(key("b"), r(0.0, 0.0), Priority::Place));
    }

    /// The call-site half of stickiness, which is where it is actually implemented: every layer
    /// that competes for space has to sort returning labels first. Without the sort, two labels
    /// that overlap trade the slot every frame — the flicker. With it, whichever one won first
    /// keeps winning until it leaves the screen.
    #[test]
    fn sorting_returning_labels_first_stops_them_alternating() {
        let mut p = Placer::default();
        // Two overlapping candidates, and the input order flips each frame the way a sort by
        // distance or wind speed would as the data updates.
        let mut winners = Vec::new();
        for frame in 0..4 {
            p.begin();
            let mut cands = if frame % 2 == 0 {
                vec![("a", r(0.0, 0.0)), ("b", r(4.0, 4.0))]
            } else {
                vec![("b", r(4.0, 4.0)), ("a", r(0.0, 0.0))]
            };
            cands.sort_by_key(|(id, _)| !p.was_shown(key(id)));
            for (id, rect) in cands {
                if p.place(key(id), rect, Priority::Minor) {
                    winners.push(id);
                }
            }
        }
        assert_eq!(winners, ["a", "a", "a", "a"], "the slot must not alternate");
    }

    #[test]
    #[should_panic(expected = "priority order")]
    fn reserving_out_of_priority_order_is_a_bug() {
        let mut p = Placer::default();
        p.begin();
        p.place(key("gauge"), r(0.0, 0.0), Priority::Minor);
        p.place(key("city"), r(50.0, 50.0), Priority::Place);
    }
}
