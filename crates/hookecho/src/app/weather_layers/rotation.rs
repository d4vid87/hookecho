//! Scan-local rotation comparison. No notifications, inferred tornado reports,
//! extra volume downloads, or forward projections from a detected signature.
use super::*;
use crate::app::forecast_briefing::{spawn, Job};
use crate::render::mercator::{lonlat_to_world, Camera};
use crate::view::MapView;
use chrono::{DateTime, Utc};
use wxdata::{
    level2::{self, Moment},
    rotation::CoupletHit,
};

#[derive(Default)]
pub(super) struct State {
    site: String,
    pending: Option<(i64, Job<Scan>)>,
    scans: Vec<Scan>,
    selected: Option<i64>,
    failed: Option<i64>,
}
struct Scan {
    at: i64,
    tilt: f32,
    hits: Vec<Signature>,
}

#[derive(Clone, Copy)]
struct Signature {
    hit: CoupletHit,
    cc: Option<f32>,
    id: i64,
    slot: usize,
    previous: Option<CoupletHit>,
}
fn point(hit: CoupletHit) -> [f64; 2] {
    [hit.lon, hit.lat]
}

// Rebuild in acquisition order, even if frames were visited in reverse.
// One-to-one nearest matches keep two tracks from inheriting the same identity.
fn associate(scans: &mut [Scan]) {
    let mut last: Option<&Scan> = None;
    for scan in scans {
        let positions: Vec<_> = scan.hits.iter().map(|s| point(s.hit)).collect();
        let mut taken = [false; 4];
        for (i, item) in scan.hits.iter_mut().enumerate() {
            item.previous = None;
            item.slot = usize::MAX;
            item.id = scan.at * 8 + i as i64;
            if let Some(prev) = last {
                let dt = (scan.at - prev.at) as f64 / 60000.;
                if dt > 12. || dt <= 0. || (prev.tilt - scan.tilt).abs() > 0.15 {
                    continue;
                }
                let mut near: Vec<_> = prev
                    .hits
                    .iter()
                    .map(|p| (p, crate::geo::great_circle(point(p.hit), point(item.hit)).0))
                    .filter(|(_, km)| *km <= 3. + dt * 2.2)
                    .collect();
                near.sort_by(|a, b| a.1.total_cmp(&b.1));
                if let Some(&(p, d)) = near.first() {
                    // Require a unique match in both directions. A stronger, more
                    // distant signature must not steal the nearer one's trend.
                    if near.get(1).is_some_and(|(_, next)| next - d < 1.)
                        || positions.iter().enumerate().any(|(j, &pos)| {
                            i != j && crate::geo::great_circle(point(p.hit), pos).0 < d + 1.
                        })
                    {
                        continue;
                    }
                    item.id = p.id;
                    item.slot = p.slot;
                    taken[p.slot] = true;
                    item.previous = Some(p.hit);
                }
            }
        }
        for item in scan.hits.iter_mut().filter(|h| h.slot == usize::MAX) {
            let slot = taken
                .iter()
                .position(|s| !*s)
                .expect("at most four detections");
            taken[slot] = true;
            item.slot = slot;
        }
        last = Some(scan);
    }
}

fn scan_time(view: &MapView) -> Option<i64> {
    if !view.show_radar
        || view.retained_station.is_some()
        || view.site != view.loaded_site
        || view.presented_time()? != view.displayed_time()?
    {
        return None;
    }
    let volume = view.volume.as_ref()?;
    if wxdata::level3::is_base_frame(&volume.name) {
        return None;
    }
    let cut = view.selected_cut_ms();
    let observed = volume.observation_time(Moment::Velocity, 0, cut)?;
    let end = observed.newest_radial_ms;
    if end - observed.oldest_radial_ms > 120_000 {
        return None;
    }
    ((view.presented_time()?.timestamp_millis() - end).abs() <= 600_000).then_some(end)
}

fn letter(i: usize) -> char {
    (b'A' + i as u8) as char
}

impl HookEchoApp {
    pub(in crate::app) fn rotation_layer_on(&self) -> bool {
        self.layer_prefs().rotation && self.layer_local_radar() && !self.layers_paused()
    }

    pub(super) fn sync_rotation_layer(&mut self, ctx: &egui::Context) {
        let view = &self.views[self.active];
        if !self.rotation_layer_on() || !view.site.as_deref().is_some_and(wxdata::sites::is_nexrad)
        {
            self.weather_layers.rotation = Default::default();
            return;
        }
        let site = view.site.as_deref().unwrap();
        let state = &mut self.weather_layers.rotation;
        if state.site != site {
            *state = State {
                site: site.to_string(),
                ..Default::default()
            };
        }
        if let Some(result) = state.pending.as_ref().and_then(|(_, j)| j.take()) {
            let (end, _) = state.pending.take().unwrap();
            match result {
                Ok(scan) => {
                    // Revisions of a partial sweep shouldn't create spurious scan trends.
                    state.scans.retain(|s| (s.at - scan.at).abs() > 60_000);
                    state.scans.push(scan);
                    state.scans.sort_by_key(|s| s.at);
                    if state.scans.len() > 24 {
                        let trim = if state.scans[0].at == end { 24 } else { 0 };
                        state.scans.remove(trim);
                    }
                    associate(&mut state.scans);
                }
                Err(_) => state.failed = Some(end),
            }
        }
        let Some(at) = scan_time(view) else { return };
        if state.pending.is_some()
            || state.failed == Some(at)
            || state.scans.iter().any(|s| s.at == at)
        {
            return;
        }
        let vol = view.volume.as_ref().unwrap();
        let scan = vol.scan.clone();
        let name = vol.name.clone();
        let cut = view.selected_cut_ms();
        let cached = vol.shared_cached_sweep((Moment::Velocity, 0, true, cut, false));
        let job = spawn(self, ctx, async move {
            anyhow::ensure!(
                level2::complete_velocity_cut(&scan, 0, cut),
                "Waiting for a complete velocity sweep"
            );
            anyhow::ensure!(
                level2::nyquist_velocity_at(&scan, 0, cut).is_some(),
                "Velocity metadata unavailable"
            );
            let vel = if let Some(cached) = cached {
                cached
            } else {
                std::sync::Arc::new(
                    level2::prepare_display(
                        scan.clone(),
                        Moment::Velocity,
                        0,
                        true,
                        cut,
                        false,
                        name,
                    )
                    .await?,
                )
            };
            wxdata::task::blocking(move || {
                let detections = wxdata::rotation::detect(&vel, 25., 15., 150., 3);
                let cc = level2::native_gate_sampler(&scan, Moment::CorrelationCoefficient, 0, cut);
                let mut hits: Vec<Signature> = Vec::new();
                for hit in detections {
                    if hits
                        .iter()
                        .any(|h| crate::geo::great_circle(point(h.hit), point(hit)).0 < 5.)
                    {
                        continue;
                    }
                    let value = cc
                        .as_ref()
                        .and_then(|f| f(hit.lon, hit.lat))
                        .filter(|g| (at - g.collected_at.timestamp_millis()).abs() <= 120000)
                        .and_then(|g| g.value);
                    hits.push(Signature {
                        hit,
                        cc: value,
                        id: 0,
                        slot: 0,
                        previous: None,
                    });
                    if hits.len() == 4 {
                        break;
                    }
                }
                Scan {
                    at,
                    tilt: vel.elevation_deg,
                    hits,
                }
            })
            .await
        });
        self.weather_layers.rotation.pending = Some((at, job));
    }

    fn rotation_scan(&self, pane: usize) -> Option<&Scan> {
        let state = &self.weather_layers.rotation;
        let view = &self.views[pane];
        if view.site.as_deref() != Some(state.site.as_str()) || !self.rotation_layer_on() {
            return None;
        }
        let at = scan_time(view)?;
        state.scans.iter().find(|s| s.at == at)
    }

    pub(super) fn rotation_controls(&mut self, ui: &mut Ui) {
        let enabled = self.layer_prefs().rotation;
        let button = egui::Button::new((ph::TORNADO, "Rotation signatures"))
            .selected(enabled)
            .right_text(if enabled { "On" } else { "Off" });
        if ui
            .add_sized([ui.available_width(), 40.], button)
            .named_toggle("Rotation signatures", enabled)
            .clicked()
        {
            self.layer_prefs_mut().rotation = !enabled;
            ui.ctx().request_repaint();
        }
        if !self.layer_prefs().rotation {
            return;
        }
        let state = &self.weather_layers.rotation;
        let view = &self.views[self.active];
        let Some(scan) = self.rotation_scan(self.active) else {
            if self.weather_layers.rotation.pending.is_some() {
                fs::caption(ui, "Checking the lowest velocity sweep…");
            } else if scan_time(view).is_some_and(|t| state.failed == Some(t)) {
                fs::caption(ui, "No complete, usable velocity sweep yet.");
                if ui.button("Retry analysis").clicked() {
                    self.weather_layers.rotation.failed = None;
                }
            } else {
                fs::caption(ui, "Waiting for a complete NEXRAD Level II velocity sweep. Choose Level II in Source or open Analysis.");
            }
            return;
        };
        let Some(time) = DateTime::<Utc>::from_timestamp_millis(scan.at) else {
            return;
        };
        let clock = crate::timefmt::fmt_clock(time, self.active_tz(), true);
        fs::caption(
            ui,
            format!("{}  ·  {:.1}°  ·  {clock}", state.site, scan.tilt),
        );
        let mut selected = None;
        for s in &scan.hits {
            let v = s.hit.vrot_ms * 1.943844;
            let delta = s.previous.map_or("First scan".into(), |prev| {
                format!("{:+.0} kt", v - prev.vrot_ms * 1.943844)
            });
            let label = format!("{}    Vrot {v:.0} kt    ·    {delta}", letter(s.slot));
            let row = egui::Button::new(label)
                .right_text(ph::CROSSHAIR)
                .selected(state.selected == Some(s.id));
            if ui
                .add_sized([ui.available_width(), 38.], row)
                .named(&format!("Center rotation {}", letter(s.slot)))
                .clicked()
            {
                selected = Some((s.id, point(s.hit)));
            }
            let cc = s.cc.map_or("—".to_owned(), |cc| format!("{cc:.2}"));
            let height = wxdata::xsection::beam_height_km(s.hit.range_km as f64, scan.tilt as f64);
            fs::caption(
                ui,
                format!(
                    "ΔV {:.0} kt  ·  CC {cc}  ·  Beam +{height:.1} km",
                    s.hit.g2g_ms * 1.943844
                ),
            );
        }
        if scan.hits.is_empty() {
            fs::caption(ui, "No matching signatures in this sweep.");
        }
        fs::caption(ui,"Radar estimates only. Rotation aloft does not confirm a tornado. Letters link nearby detections between sweeps.");
        ui.collapsing("Reading the signatures",|ui|{
            fs::caption(ui,"Vrot estimates rotational speed. Change compares the previous matched sweep. ΔV is the strongest adjacent velocity difference. CC measures target similarity at the center. Beam height is relative to the radar. Lines connect nearby detections across scans.");
        });
        if let Some((id, ll)) = selected {
            self.weather_layers.rotation.selected = Some(id);
            let cam = &mut self.views[self.active];
            cam.camera_motion.cancel();
            cam.camera.center = lonlat_to_world(ll[0], ll[1]);
            cam.camera.zoom = cam.camera.zoom.max(9.);
            cam.recenter_on_ready = false;
        }
        ui.separator();
    }

    pub(in crate::app) fn paint_rotation_tracks(
        &self,
        pane: usize,
        p: &egui::Painter,
        cam: &Camera,
        r: Rect,
    ) {
        let Some(scan) = self.rotation_scan(pane) else {
            return;
        };
        let state = &self.weather_layers.rotation;
        for s in &scan.hits {
            let tint = if state.selected == Some(s.id) {
                fs::GOLD
            } else {
                Color32::from_rgb(218, 178, 255)
            };
            let track: Vec<_> = state
                .scans
                .iter()
                .filter(|a| a.at <= scan.at && scan.at - a.at <= 1800000)
                .filter_map(|a| a.hits.iter().find(|h| h.id == s.id).map(|h| point(h.hit)))
                .collect();
            if track.len() > 1 {
                crate::geo::paint_path(p, cam, r, &track, Stroke::new(2., tint));
            }
            let w = lonlat_to_world(s.hit.lon, s.hit.lat);
            let (x, y) = cam.world_to_screen(w, (r.width(), r.height()));
            let at = r.min + vec2(x, y);
            if !r.contains(at) {
                continue;
            }
            p.circle_stroke(at, 13., Stroke::new(4., fs::BASE));
            p.circle_stroke(at, 13., Stroke::new(2., tint));
            let badge = at + vec2(13., -13.);
            p.circle_filled(badge, 9., tint);
            p.text(
                badge,
                Align2::CENTER_CENTER,
                letter(s.slot),
                FontId::proportional(13.),
                fs::BASE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(t: i64, xs: &[f64]) -> Scan {
        Scan {
            at: t * 60000,
            tilt: 0.5,
            hits: xs
                .iter()
                .map(|x| Signature {
                    hit: CoupletHit {
                        lon: *x,
                        lat: 35.,
                        vrot_ms: 22.,
                        g2g_ms: 40.,
                        range_km: 55.,
                        gates: 4,
                    },
                    id: 0,
                    slot: 0,
                    previous: None,
                    cc: None,
                })
                .collect(),
        }
    }
    #[test]
    fn changing_strength_order_does_not_swap_tracks_or_bridge_a_gap() {
        let mut frames = [
            frame(0, &[-96., -97.]),
            frame(5, &[-97.01, -96.02]),
            frame(18, &[-97.02]),
        ];
        associate(&mut frames);
        assert_eq!(frames[0].hits[1].id, frames[1].hits[0].id);
        assert_eq!(frames[0].hits[1].slot, frames[1].hits[0].slot);
        assert_eq!(frames[0].hits[0].id, frames[1].hits[1].id);
        assert!(frames[2].hits[0].previous.is_none());
    }
    #[test]
    fn stronger_distant_hit_cannot_claim_a_closer_match() {
        let mut frames = [frame(0, &[-96.]), frame(5, &[-96.13, -96.01])];
        associate(&mut frames);
        assert!(frames[1].hits[0].previous.is_none());
        assert_eq!(frames[1].hits[1].id, frames[0].hits[0].id);
        let mut split = [frame(0, &[-96.]), frame(5, &[-96.05, -95.95])];
        associate(&mut split);
        assert!(split[1].hits.iter().all(|s| s.previous.is_none()));
    }

    #[test]
    fn an_ambiguous_match_starts_an_independent_track() {
        let mut frames = [frame(0, &[-96., -96.1]), frame(4, &[-96.05])];
        associate(&mut frames);
        assert!(frames[1].hits[0].previous.is_none());
    }
}
