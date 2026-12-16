use super::*;
use crate::app::forecast_briefing::{spawn, Job};
use crate::render::mercator::{lonlat_to_world, Camera};
use crate::vector_tiles::identify::{nearby, Match};

type Results = (Vec<Match>, bool);
#[derive(Default)]
pub(super) struct Pick {
    point: Option<[f64; 2]>,
    job: Option<Job<Results>>,
    result: Option<Result<Results, String>>,
}

impl HookEchoApp {
    pub(in crate::app) fn start_identifying(&mut self) {
        self.open_map_tools();
        self.map_tools.identify = Some(Pick::default());
    }

    pub(in crate::app) fn identify_point(
        &mut self,
        idx: usize,
        mut point: [f64; 2],
        ctx: &egui::Context,
    ) {
        point[0] = (point[0] + 180.).rem_euclid(360.) - 180.;
        let template = self.pane_vtiles[idx].offline_template();
        let job = spawn(self, ctx, nearby(self.http.clone(), template, point));
        self.map_tools.identify = Some(Pick {
            point: Some(point),
            job: Some(job),
            result: None,
        });
    }

    pub(super) fn identify_readout(&mut self, ui: &mut Ui) {
        let metric = self.metric();
        let Some(pick) = self.map_tools.identify.as_mut() else {
            return;
        };
        let Some([lon, lat]) = pick.point else {
            fs::caption(ui, "Tap the map to find nearby roads, water and landmarks.");
            return;
        };
        let coords = format!("{lat:.5}, {lon:.5}");
        ui.horizontal(|ui| {
            ui.strong(&coords);
            if ui.button((ph::COPY, "Copy")).clicked() {
                ui.ctx().copy_text(coords);
            }
        });
        if let Some(r) = pick.job.as_ref().and_then(Job::take) {
            pick.job = None;
            pick.result = Some(r);
        }
        let mut retry = false;
        match &pick.result {
            None => fs::caption(ui, "Looking up the nearest map features…"),
            Some(Err(_)) => {
                fs::caption(ui, "Map details unavailable.");
                retry = ui.button("Retry").clicked();
            }
            Some(Ok((rows, partial))) => {
                if rows.is_empty() {
                    fs::caption(ui, "No nearby names in the available tiles.");
                }
                for row in rows {
                    ui.separator();
                    ui.strong(&row.name);
                    let dist = if metric && row.km < 1.0 {
                        format!("{:.0} m", row.km * 1000.)
                    } else if !metric && row.km < 0.1 {
                        format!("{:.0} ft", row.km * 3280.84)
                    } else {
                        crate::geo::fmt_distance(row.km, metric, 2)
                    };
                    fs::caption(ui, format!("{}  ·  ~{dist} from pin", row.kind));
                }
                if *partial {
                    retry = ui.button("Partial results · Retry").clicked();
                }
                fs::caption(ui, "Approximate distances to mapped lines or labels.");
            }
        }
        if retry {
            self.identify_point(self.active, [lon, lat], ui.ctx());
        }
    }

    pub(in crate::app) fn paint_identified_point(
        &self,
        idx: usize,
        p: &egui::Painter,
        cam: &Camera,
        rect: Rect,
    ) {
        let Some([lon, lat]) = self.map_tools.identify.as_ref().and_then(|a| a.point) else {
            return;
        };
        if idx != self.active && !self.link_cameras {
            return;
        }
        let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), (rect.width(), rect.height()));
        let at = rect.min + vec2(x, y);
        if rect.contains(at) {
            crate::app::lean_chrome::analysis::reticle(p, at, true);
        }
    }
}
