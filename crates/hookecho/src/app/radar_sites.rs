use super::*;
use wxdata::sites::{Network, SiteEntry};

pub(super) fn paint_scan_progress(
    painter: &egui::Painter,
    center: egui::Pos2,
    ages: &[level2::AzimuthAge; 720],
) {
    use level2::AzimuthAge;
    let radius = 17.0;
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(3.0, egui::Color32::from_gray(110)),
    );
    let point = |bin: usize| {
        let angle = (bin as f32 * 0.5).to_radians();
        center + egui::vec2(radius * angle.sin(), -radius * angle.cos())
    };
    let mut start = 0;
    while start < ages.len() {
        let age = ages[start];
        let mut end = start + 1;
        while end < ages.len() && ages[end] == age {
            end += 1;
        }
        let color = match age {
            AzimuthAge::Current => Some(egui::Color32::from_rgb(80, 220, 255)),
            AzimuthAge::Older => Some(egui::Color32::from_rgb(255, 186, 86)),
            AzimuthAge::Missing => None,
        };
        if let Some(color) = color {
            painter.add(egui::Shape::line(
                (start..=end).map(point).collect(),
                egui::Stroke::new(3.0, color),
            ));
        }
        start = end;
    }
}

pub(super) fn radar_ring_strokes() -> [egui::Stroke; 2] {
    [
        egui::Stroke::new(2.8, egui::Color32::from_rgba_unmultiplied(16, 34, 49, 186)),
        egui::Stroke::new(1.2, egui::Color32::from_rgba_unmultiplied(124, 184, 222, 217)),
    ]
}

pub(super) fn paint_radar_site_focus(
    painter: &egui::Painter, site: egui::Pos2, id: &str, target: egui::Rect,
    status: egui::Color32, locator: bool,
) {
    use egui::{Color32, Stroke};
    if locator {
        // A screen-space locator; the optional geodesic scan boundary takes its place.
        for stroke in radar_ring_strokes() {
            painter.circle_stroke(site, 83.0, stroke);
        }
    }
    painter.circle_stroke(site, 11.0, Stroke::new(1.0, Color32::from_rgb(145, 197, 227)));
    painter.circle_filled(site, 6.0, Color32::from_rgb(18, 37, 54));
    painter.circle(site, 4.0, status, Stroke::new(1.3, Color32::from_rgb(215, 242, 255)));

    let text = Color32::from_rgb(224, 242, 255);
    let galley = painter.layout_no_wrap(id.to_owned(), egui::FontId::monospace(12.0), text);
    let anchor = egui::pos2(target.left() + 3.0, target.center().y);
    let badge = egui::Align2::LEFT_CENTER.anchor_size(anchor, galley.size() + egui::vec2(12.0, 6.0));
    painter.rect(badge, 4.0, Color32::from_rgb(18, 35, 50),
        Stroke::new(1.0, Color32::from_rgb(85, 116, 136)), egui::StrokeKind::Inside);
    painter.galley(badge.min + egui::vec2(6.0, 3.0), galley, text);
}

pub(super) fn radar_site_pill(site: egui::Pos2, map: egui::Rect, selected: bool) -> egui::Rect {
    let dy = if selected && site.y > map.bottom() - 110.0 {
        -75.0 // Keep the selected site visible above the playback bar.
    } else {
        -14.0
    };
    egui::Rect::from_min_size(site + egui::vec2(12.0, dy), egui::vec2(78.0, 28.0))
}

pub(super) fn ivory_site_badge(site: egui::Pos2, map: egui::Rect) -> egui::Rect {
    let right = site.x + 20.0 + 50.0 <= map.right();
    let x = if right { site.x + 45.0 } else { site.x - 45.0 };
    let y = site.y.clamp(map.top() + 10.0, (map.bottom() - 10.0).max(map.top() + 10.0));
    egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(50.0, 20.0))
}

type WorldSite = (&'static SiteEntry, (f64, f64), Network);

/// The registry supplies the network. Looking it up by ID for every marker
/// would scan three more tables for every site, on every animation frame.
pub(super) fn sites_in_world() -> &'static [WorldSite] {
    static SITES: std::sync::OnceLock<Vec<WorldSite>> = std::sync::OnceLock::new();
    SITES.get_or_init(|| {
        wxdata::sites::all_with_network()
            .map(|(site, network)| {
                let world = crate::render::mercator::lonlat_to_world(site.longitude as f64, site.latitude as f64);
                (site, world, network)
            })
            .collect()
    })
}

pub(super) struct Marker {
    pub site: &'static SiteEntry,
    pub network: Network,
    pub pos: egui::Pos2,
    pub strong: bool,
}

#[derive(Default)]
pub(super) struct SiteOverlay {
    pub markers: Vec<Marker>,
    pub hovered: Option<&'static SiteEntry>,
}

/// Project once per pane after applying input. The lens, road labels and
/// marker painter all need exactly the same positions for this camera.
pub(super) fn project_sites(
    settings: &crate::settings::Settings,
    camera: crate::render::mercator::Camera,
    rect: egui::Rect,
    hover: Option<egui::Pos2>,
) -> SiteOverlay {
    let mut overlay = SiteOverlay::default();
    let vp = (rect.width(), rect.height());
    let mut nearest = f32::INFINITY;
    let rank_masts = !LIGHTWEIGHT_VIEWER || camera.zoom >= 6.0;
    let mut cells = std::collections::HashMap::new();
    for &(site, world, network) in sites_in_world() {
        if !settings.radar_site_marker_visible(network) { continue; }
        let (x, y) = camera.world_to_screen(world, vp);
        let pos = rect.min + egui::vec2(x, y);
        // A hit radius can extend inside the map even if the mast is outside.
        if let Some(pointer) = hover {
            let distance = pointer.distance_sq(pos);
            if distance <= 16.0 * 16.0 && distance < nearest {
                nearest = distance;
                overlay.hovered = Some(site);
            }
        }
        if !rect.contains(pos) { continue; }
        let index = overlay.markers.len();
        overlay.markers.push(Marker { site, network, pos, strong: false });

        // Keep the first mast on ties and rank using the original pane-local
        // coordinates, without rounding through the screen-space offset.
        if rank_masts && site.id.starts_with('K') && (-126.0..-66.0).contains(&site.longitude)
            && (24.0..50.0).contains(&site.latitude)
        {
            let spacing = 110.0;
            let cell = ((x / spacing).floor() as i32, (y / spacing).floor() as i32);
            let center = egui::pos2((cell.0 as f32 + 0.5) * spacing, (cell.1 as f32 + 0.5) * spacing);
            let score = center.distance_sq(egui::pos2(x, y));
            let entry = cells.entry(cell).or_insert((index, score));
            if score < entry.1 { *entry = (index, score); }
        }
    }
    for (index, _) in cells.into_values() {
        overlay.markers[index].strong = true;
    }
    overlay
}

impl HookEchoApp {
    /// Vector-mean storm motion (`dir_deg`, `speed_kt`) over the current SCIT storm cells that
    /// carry a movement, or `None` if none do. Averages u/v so directions wrap correctly.
    pub(super) fn scit_mean_motion(&self) -> Option<(f32, f32)> {
        let (mut u, mut v, mut n) = (0.0f32, 0.0f32, 0u32);
        for c in &self.storm_cells {
            if let (Some(dir), Some(spd)) = (c.mvt_deg, c.mvt_kt) {
                let r = dir.to_radians();
                u += spd * r.sin();
                v += spd * r.cos();
                n += 1;
            }
        }
        if n == 0 {
            return None;
        }
        let (u, v) = (u / n as f32, v / n as f32);
        let dir = u.atan2(v).to_degrees().rem_euclid(360.0);
        Some((dir, (u * u + v * v).sqrt()))
    }

    /// Beam centre and half-power envelope over `ll`. Terrain blockage is rendered separately;
    /// this shared geometry keeps the measure label and comparison tools consistent.
    pub(super) fn beam_coverage(&self, idx: usize, ll: [f64; 2]) -> Option<crate::elevation::BeamCoverage> {
        let v = &self.views[idx];
        let site = wxdata::sites::site_by_id(v.site.as_deref()?)?;
        let elev = *v.volume.as_ref()?.elevations.get(v.tilt)? as f64;
        crate::elevation::coverage_at(
            crate::elevation::BeamSite {
                lon: site.longitude as f64,
                lat: site.latitude as f64,
                ground_m: site.elevation_meters as f64,
                tower_m: wxdata::towers::tower_m(site.id),
                tilt_deg: elev,
            },
            ll,
            f64::NEG_INFINITY,
        )
    }

    pub(super) fn best_neighbor_coverage(
        &self,
        idx: usize,
        ll: [f64; 2],
    ) -> Option<(&'static str, crate::elevation::BeamCoverage)> {
        const LOWEST_TILT: &[f32] = &[0.5];
        let selected = self.views.get(idx)?.site.as_deref()?;
        let candidates: Vec<_> = wxdata::sites::all()
            .filter(|site| site.id != selected && wxdata::sites::is_nexrad(site.id))
            .collect();
        let sites: Vec<_> = candidates
            .iter()
            .map(|site| {
                (
                    crate::elevation::BeamSite {
                        lon: site.longitude as f64,
                        lat: site.latitude as f64,
                        ground_m: site.elevation_meters as f64,
                        tower_m: wxdata::towers::tower_m(site.id),
                        tilt_deg: LOWEST_TILT[0] as f64,
                    },
                    LOWEST_TILT,
                    f64::NEG_INFINITY,
                )
            })
            .collect();
        let (best, coverage) = crate::elevation::best_coverage(&sites, ll, 0.5)?;
        Some((candidates.get(best)?.id, coverage))
    }

    /// Hit-test the same visible radar rings and selected-site pill for either click gesture.
    /// Storm reports and cells retain priority over a station beneath them.
    pub(super) fn radar_site_at(
        &self,
        idx: usize,
        pos: egui::Pos2,
        cam: crate::render::mercator::Camera,
        prect: egui::Rect,
        vp: (f32, f32),
    ) -> Option<&'static str> {
        let to_screen_hit = |lon: f64, lat: f64| {
            let w = crate::render::mercator::lonlat_to_world(lon, lat);
            let (sx, sy) = cam.world_to_screen(w, vp);
            let (dx, dy) = (prect.left() + sx - pos.x, prect.top() + sy - pos.y);
            dx * dx + dy * dy
        };
        // Storm features win: bail if a report or cell dot sits under the cursor.
        let near_storm = (self.show_storm_reports
            && self
                .active_storm_reports()
                .iter()
                .any(|r| to_screen_hit(r.lon, r.lat) <= tap_r2(12.0)))
            || (self.cells_site.as_deref() == self.views[idx].site.as_deref()
                && self
                    .active_storm_cells()
                    .iter()
                    .any(|c| to_screen_hit(c.lon, c.lat) <= tap_r2(14.0)));
        if near_storm {
            return None;
        }
        // At national scale, reserve the rest of each warning polygon for opening its details.
        let radius_sq = if self.lean_national_active() { 12.0_f32.powi(2) } else { tap_r2(16.0) };
        sites_in_world().iter()
            .filter(|(_, _, network)| self.settings.radar_site_marker_visible(*network))
            .filter_map(|(s, w, _)| {
                let (sx, sy) = cam.world_to_screen(*w, vp);
                let p = egui::pos2(prect.left() + sx, prect.top() + sy);
                let is_current = self.views[idx].site.as_deref() == Some(s.id);
                let d = p.distance_sq(pos);
                let hit = d <= radius_sq
                    || (is_current && if LIGHTWEIGHT_VIEWER { ivory_site_badge(p, prect) }
                        else { radar_site_pill(p, prect, true) }.contains(pos));
                hit.then_some((s.id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    pub(super) fn try_pick_site(&mut self, ctx: &egui::Context, idx: usize, pos: egui::Pos2, cam: crate::render::mercator::Camera,
        prect: egui::Rect, vp: (f32, f32)) -> bool {
        let hit = self.radar_site_at(idx, pos, cam, prect, vp);
        self.last_site_tap = hit.map(|site| (idx, site));
        match hit {
            Some(site) if self.lean_national_active() => {
                self.open_lean_radar(ctx);
                let view = &mut self.views[self.active];
                view.site = Some(site.to_string());
                view.camera.zoom = 8.0;
                ui::site_dialog::center_on_site(&mut view.camera, site);
                view.camera_motion.cancel();
                view.camera_placed = true;
                view.recenter_on_ready = false;
                view.timeline.go_head();
                self.autoplay_pending = true;
                self.warning_popup = None;
                self.detail = None;
                ctx.request_repaint();
                true
            }
            Some(site) if self.views[idx].site.as_deref() != Some(site) => {
                self.views[idx].site = Some(site.to_string());
                if LIGHTWEIGHT_VIEWER && self.analyst_open && self.link_times {
                    for view in &mut self.views {
                        if view.site.as_deref() != Some(site) {
                            view.site = Some(site.to_string());
                        }
                    }
                }
                self.cell_popup = None;
                self.warning_popup = None;
                self.detail = None;
                true
            }
            Some(_) if LIGHTWEIGHT_VIEWER => true,
            Some(_) if self.settings.radar_workspace => {
                self.active = idx;
                let delay = ctx.options(|o| o.input_options.max_double_click_delay);
                self.station_inspector_due = Some(ctx.input(|i| i.time) + delay);
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
                true
            }
            _ => false,
        }
    }

    /// Load any marker icon files not yet in the texture cache (negative-cached on failure).
    pub(super) fn load_marker_icons(&mut self, ctx: &egui::Context) {
        self.marker_icon_tex.retain(|name, _| self.settings.markers.iter().any(|m| m.icon.as_ref() == Some(name)));
        let Some(dir) = crate::settings::Settings::marker_icons_dir() else {
            return;
        };
        for m in &self.settings.markers {
            let Some(name) = &m.icon else { continue };
            if name.starts_with("builtin:") {
                continue;
            }
            if self.marker_icon_tex.contains_key(name) {
                continue;
            }
            let tex = crate::image_load::read(&dir.join(name))
                .ok()
                .and_then(|bytes| crate::image_load::decode(&bytes).ok())
                .map(|img| {
                    let side = ctx.input(|i| i.max_texture_side).min(96) as u32;
                    let rgba = image::DynamicImage::ImageRgba8(img).thumbnail(side.max(1), side.max(1)).into_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    ctx.load_texture(format!("marker-{name}"), ci, egui::TextureOptions::LINEAR)
                });
            if tex.is_none() {
                log::warn!("marker icon load failed: {name}");
            }
            self.marker_icon_tex.insert(name.clone(), tex);
        }
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use crate::render::mercator::{Camera, lonlat_to_world};

    #[test]
    fn station_projection_matches_registry_across_wheel_zoom_and_network_filters() {
        let rect = egui::Rect::from_min_size(egui::pos2(7., 117.), egui::vec2(1426., 876.));
        let mut settings = crate::settings::Settings::default();
        for (zoom, pitch, bearing, globe, tdwr) in [
            (4.7, 0., 0., false, true),
            (8.125, 0., 0., false, false),
            (9.555, 45., 24., false, true),
            (3.5, 0., 0., true, false),
        ] {
            settings.show_tdwr_sites = tdwr;
            let mut camera = Camera::at_lonlat(-97.28, 35.33, zoom);
            camera.pitch_deg = pitch;
            camera.bearing_deg = bearing;
            camera.globe = globe;
            let expected: Vec<_> = wxdata::sites::all().filter_map(|site| {
                let network = wxdata::sites::network(site.id);
                if !settings.radar_site_marker_visible(network) { return None; }
                let world = lonlat_to_world(site.longitude as f64, site.latitude as f64);
                let (x, y) = camera.world_to_screen(world, (rect.width(), rect.height()));
                let pos = rect.min + egui::vec2(x, y);
                rect.contains(pos).then_some((site.id, network, pos))
            }).collect();
            let overlay = project_sites(&settings, camera, rect, None);
            let actual: Vec<_> = overlay.markers.iter().map(|pin| (pin.site.id, pin.network, pin.pos)).collect();
            assert!(!expected.is_empty());
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn hover_still_reaches_a_station_just_outside_the_pane() {
        let site = wxdata::sites::site_by_id("KTLX").unwrap();
        let mut camera = Camera::at_lonlat(site.longitude as f64, site.latitude as f64, 10.);
        let rect = egui::Rect::from_min_size(egui::pos2(25., 25.), egui::vec2(800., 600.));
        camera.center.0 += 405. * camera.world_per_pixel();
        let overlay = project_sites(&crate::settings::Settings::default(), camera, rect, Some(rect.left_center()));
        assert_eq!(overlay.hovered.map(|s| s.id), Some(site.id));
        assert!(overlay.markers.iter().all(|pin| pin.site.id != site.id));
    }
}
