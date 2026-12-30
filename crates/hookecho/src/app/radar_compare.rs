use super::{HookEchoApp, MapView, ToastKind};
use crate::render::mercator::Camera;
use crate::ui::a11y::Named as _;
use crate::view::{BinnedKey, Volume};
use chrono::{DateTime, Utc};
use std::sync::{mpsc, Arc, Weak};
use wxdata::level2::{self, BinnedSweep, CutTime, Moment, Scan};

type ProductKey = (Moment, bool, usize, Option<i64>);

#[path = "product_lens.rs"]
mod product_lens;

#[derive(Default)]
pub(super) struct RadarComparison {
    swap: Option<PendingSwap>,
    product_time: Option<ComparisonTarget>,
    neighbor: Option<NeighborReturn>,
    lens: Option<product_lens::ProductLens>,
}

struct PendingSwap {
    pane: usize,
    station: String,
    from: ProductKey,
    scan: Weak<Scan>,
    target: BinnedKey,
    cut_index: usize,
    anchor: DateTime<Utc>,
    elevation: f32,
    result: mpsc::Receiver<anyhow::Result<BinnedSweep>>,
    abort: Option<futures_util::future::AbortHandle>,
}

struct ComparisonTarget {
    pane: usize,
    station: String,
    key: ProductKey,
    scan: Weak<Scan>,
    anchor: DateTime<Utc>,
    elevation: f32,
}

impl ComparisonTarget {
    fn matches(&self, pane: usize, view: &MapView) -> bool {
        self.pane == pane
            && view.site.as_deref() == Some(self.station.as_str())
            && product_key(view) == self.key
            && view
                .volume
                .as_ref()
                .is_some_and(|volume| self.scan.ptr_eq(&Arc::downgrade(&volume.scan)))
    }
}

#[derive(Clone)]
struct NeighborReturn {
    pane: usize,
    site: String,
    away: &'static str,
    camera: Camera,
    product: ProductKey,
    custom_product: Option<String>,
    follow_low_cut: bool,
    replay_range: Option<(DateTime<Utc>, DateTime<Utc>)>,
    live: bool,
    time: DateTime<Utc>,
    volume_ms: i64,
}

pub(super) enum NeighborAction {
    Visit(usize, &'static str),
    Return(usize),
}

fn product_key(view: &MapView) -> ProductKey {
    (view.moment, view.srv, view.tilt, view.selected_cut_ms())
}

fn closest_cut(
    volume: &Volume,
    moment: Moment,
    elevation: f32,
    at: DateTime<Utc>,
) -> Option<(usize, usize, CutTime)> {
    let at_ms = at.timestamp_millis();
    volume
        .cuts
        .iter()
        .copied()
        .filter(|cut| level2::cut_has_moment(&volume.scan, *cut, moment))
        .enumerate()
        .filter_map(|(index, cut)| {
            let tilt = volume
                .elevations
                .iter()
                .position(|angle| (angle - cut.elevation_deg).abs() < 0.15)?;
            Some((index, tilt, cut))
        })
        .min_by(|&(_, first_tilt, first), &(_, second_tilt, second)| {
            (volume.elevations[first_tilt] - elevation)
                .abs()
                .total_cmp(&(volume.elevations[second_tilt] - elevation).abs())
                .then(
                    first
                        .ended_at_ms
                        .abs_diff(at_ms)
                        .cmp(&second.ended_at_ms.abs_diff(at_ms)),
                )
        })
}

fn hold_comparison_scan(view: &mut MapView, name: &str) -> bool {
    let Some(index) = view.timeline.frames.iter().position(|frame| {
        frame.name() == name
            || (frame.name().ends_with("_LIVE")
                && view
                    .volume
                    .as_ref()
                    .is_some_and(|volume| volume.name == name)
                && view.displays_frame(frame))
    }) else {
        return false;
    };
    view.timeline.playhead = index;
    view.timeline.seek_target = None;
    view.timeline.following = false;
    view.timeline.playing = false;
    true
}

impl HookEchoApp {
    pub(in crate::app) fn quick_radar_compare(
        &mut self, ui: &mut egui::Ui, height: f32,
    ) -> Option<egui::Rect> {
        use egui::{Color32, RichText};
        use egui_phosphor::regular as icon;

        let pane = self.active;
        let view = &self.views[pane];
        if !view.show_radar
            || view.site.is_none()
            || view.custom_product.is_some()
            || view.timeline.forecast_hour().is_some()
            || !matches!(view.moment, Moment::Reflectivity | Moment::Velocity)
        {
            return None;
        }
        let ready = self.station_measurement_is_painted(pane);
        let preparing = self
            .radar_comparison
            .swap
            .as_ref()
            .is_some_and(|swap| swap.pane == pane)
            || (!ready
                && self.radar_comparison.product_time.as_ref()
                    .is_some_and(|target| target.matches(pane, view)));

        let mut pick = None;
        let width = 160.0;
        let accent = crate::workspace_style::NEON_GREEN;
        let rail = egui::Frame::new()
            .fill(Color32::BLACK)
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(79, 109, 126)))
            .corner_radius(7)
            .inner_margin(3)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.spacing_mut().button_padding.x = 9.0;
                    let mut status = preparing.then_some("Preparing…");
                    for (moment, label, glyph) in [
                        (Moment::Reflectivity, "Rain intensity", icon::CLOUD_RAIN),
                        (Moment::Velocity, "Velocity", icon::SWAP),
                    ] {
                        let selected = moment == view.moment && (moment != Moment::Velocity || !view.srv);
                        let available = view.volume.as_ref().is_some_and(|v| v.moments[moment.index()]);
                        if ready && !preparing && !selected && !available {
                            status = Some(missing_comparison_product(moment));
                        }
                        let color = if selected { Color32::from_rgb(237, 252, 255) }
                            else { Color32::from_rgb(195, 212, 223) };
                        let mut button = egui::Button::new((
                            RichText::new(glyph).size(16.0).color(color),
                            RichText::new(label).color(color),
                        ))
                        .right_text(RichText::new(if selected { icon::CHECK } else { "" }).color(accent))
                        .selected(selected)
                        .corner_radius(3)
                        .frame_when_inactive(selected)
                        .min_size(egui::vec2(width, height));
                        if selected {
                            button = button.fill(Color32::from_rgb(35, 67, 84));
                        }
                        let response = ui.add_enabled(ready && !preparing && (selected || available), button);
                        crate::ui::a11y::record_target(&response, label);
                        response.widget_info(|| egui::WidgetInfo::selected(
                            egui::WidgetType::Button, response.enabled(), selected, label,
                        ));
                        if selected {
                            let stripe = egui::Rect::from_min_size(
                                response.rect.left_top() + egui::vec2(1.0, 4.0),
                                egui::vec2(3.0, response.rect.height() - 8.0),
                            );
                            ui.painter().rect_filled(stripe, 1.5, accent);
                        } else {
                            let tooltip = if response.has_focus() {
                                egui::Tooltip::for_widget(&response)
                            } else {
                                egui::Tooltip::for_enabled(&response)
                            };
                            tooltip.show(|ui| {
                                let hint = "Switching pauses the loop on the displayed scan.";
                                crate::ui::a11y::record_target(&ui.label(hint), hint);
                            });
                            if response.clicked() {
                                pick = Some(moment);
                            }
                        }
                    }
                    if let Some(status) = status {
                        let response = ui.add(egui::Label::new(
                            RichText::new(status).small().color(Color32::from_rgb(195, 212, 223)),
                        ).wrap());
                        crate::ui::a11y::record_target(&response, status);
                    }
                });
            });
        if let Some(moment) = pick {
            self.request_product_swap(pane, moment, ui.ctx());
        }
        Some(rail.response.rect)
    }

    pub(in crate::app) fn radar_comparison_status(&mut self, ui: &mut egui::Ui, height: f32) {
        let pane = self.active;
        let view = &self.views[pane];
        if let Some(target) = self
            .radar_comparison
            .product_time
            .as_ref()
            .filter(|target| target.matches(pane, view))
        {
            if self.station_measurement_is_painted(pane) {
                if let Some(actual) = view.presented_time() {
                    let offset_ms = (actual - target.anchor).num_milliseconds();
                    if offset_ms.unsigned_abs() >= 100 {
                        ui.weak(format!("Scan offset {:+.1} s", offset_ms as f64 / 1000.0));
                    }
                }
            }
        }
        let Some(previous) = self
            .radar_comparison
            .neighbor
            .as_ref()
            .filter(|prior| prior.pane == pane && view.site.as_deref() == Some(prior.away))
        else {
            return;
        };
        if view
            .painted_frame_details()
            .and_then(|frame| frame["site"].as_str())
            == Some(previous.away)
        {
            if let Some(actual) = view.presented_time() {
                let seconds = (actual - previous.time).num_milliseconds() as f64 / 1000.0;
                ui.weak(format!("Neighbor scan offset {seconds:+.1} s"));
            }
        }
        let label = format!("Return to {}", previous.site);
        if ui
            .add(egui::Button::new(&label).min_size(egui::vec2(0.0, height)))
            .named(&label)
            .clicked()
        {
            self.apply_storm_neighbor(NeighborAction::Return(pane), ui.ctx());
        }
    }

    fn request_product_swap(&mut self, pane: usize, moment: Moment, ctx: &egui::Context) {
        let view = &self.views[pane];
        let (Some(station), Some(anchor), Some(volume)) = (
            view.site.as_ref(),
            view.presented_time(),
            view.volume.as_ref(),
        ) else {
            return;
        };
        if view.displayed_station() != Some(station) || !self.station_measurement_is_painted(pane) {
            return;
        }
        let Some(elevation) = volume.elevations.get(view.tilt).copied() else {
            return;
        };
        let (anchor, elevation) = self
            .radar_comparison
            .product_time
            .as_ref()
            .filter(|target| target.matches(pane, view))
            .map_or((anchor, elevation), |target| {
                (target.anchor, target.elevation)
            });
        let Some((cut_index, tilt, cut)) = closest_cut(volume, moment, elevation, anchor) else {
            self.toast(ToastKind::Info, missing_comparison_product(moment));
            return;
        };
        let dealias = moment == Moment::Velocity
            && !wxdata::tdwr::is_tdwr(station)
            && view.effective_dealias(self.settings.dealias_velocity);
        let target = (
            moment,
            tilt,
            dealias,
            Some(cut.ended_at_ms),
            view.appearance.precision,
        );
        let station = station.clone();
        let from = product_key(view);
        let object = volume.name.clone();
        let scan = Arc::clone(&volume.scan);
        let (tx, result) = mpsc::channel();
        let view = &mut self.views[pane];
        if !hold_comparison_scan(view, &object) {
            self.toast(
                ToastKind::Info,
                "This scan is unavailable for a time-matched comparison",
            );
            return;
        }
        self.radar_comparison.product_time = None;
        let target_cached = view
            .volume
            .as_ref()
            .is_some_and(|volume| volume.cached_display_sweep(target).is_some());
        if let Some(previous) = self
            .radar_comparison
            .swap
            .take()
            .and_then(|previous| previous.abort)
        {
            previous.abort();
        }
        let mut request = PendingSwap {
            pane,
            station,
            from,
            scan: Arc::downgrade(&scan),
            target,
            cut_index,
            anchor,
            elevation,
            result,
            abort: None,
        };
        if target_cached {
            self.apply_product_swap(request, None);
        } else {
            let ctx = ctx.clone();
            request.abort = Some(self.spawner.spawn_abortable(async move {
                let _ = tx.send(
                    level2::prepare_display(
                        scan, moment, tilt, dealias, target.3, target.4, object,
                    )
                    .await,
                );
                ctx.request_repaint();
            }));
            self.radar_comparison.swap = Some(request);
        }
        ctx.request_repaint();
    }

    pub(super) fn sync_radar_comparison(&mut self, ctx: &egui::Context) {
        if self
            .radar_comparison
            .product_time
            .as_ref()
            .is_some_and(|target| {
                self.views.get(target.pane).is_none_or(|view| {
                    view.timeline.playing
                        || view.timeline.following
                        || !target.matches(target.pane, view)
                })
            })
        {
            self.radar_comparison.product_time = None;
        }
        if self
            .radar_comparison
            .neighbor
            .as_ref()
            .is_some_and(|prior| {
                self.views
                    .get(prior.pane)
                    .is_none_or(|view| view.site.as_deref() != Some(prior.away))
            })
        {
            self.radar_comparison.neighbor = None;
        }
        let Some(swap) = self.radar_comparison.swap.take() else {
            return;
        };
        let current = self.views.get(swap.pane).is_some_and(|view| {
            view.site.as_deref() == Some(&swap.station)
                && product_key(view) == swap.from
                && view.custom_product.is_none()
                && !view.timeline.playing
                && !view.timeline.following
                && view.appearance.precision == swap.target.4
                && (swap.target.0 != Moment::Velocity
                    || (view.effective_dealias(self.settings.dealias_velocity)
                        && !wxdata::tdwr::is_tdwr(&swap.station))
                        == swap.target.2)
                && view
                    .volume
                    .as_ref()
                    .is_some_and(|volume| swap.scan.ptr_eq(&Arc::downgrade(&volume.scan)))
                && view
                    .timeline
                    .current()
                    .is_some_and(|id| view.displays_frame(id))
        });
        if !current {
            if let Some(abort) = swap.abort {
                abort.abort();
            }
            return;
        }
        match swap.result.try_recv() {
            Ok(Ok(sweep)) => {
                self.apply_product_swap(swap, Some(sweep));
                ctx.request_repaint();
            }
            Err(mpsc::TryRecvError::Empty) => self.radar_comparison.swap = Some(swap),
            Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                self.toast(
                    ToastKind::Info,
                    if swap.target.0 == Moment::Velocity {
                        "Velocity data in this scan could not be prepared"
                    } else {
                        "Rain intensity data in this scan could not be prepared"
                    },
                );
            }
        }
    }

    fn apply_product_swap(&mut self, swap: PendingSwap, sweep: Option<BinnedSweep>) {
        let view = &mut self.views[swap.pane];
        let (moment, tilt, _, cut, _) = swap.target;
        if let Some(sweep) = sweep {
            if let Some(volume) = view.volume.as_mut() {
                volume.cache_display(swap.target, sweep);
            }
        }
        view.moment = moment;
        view.srv = false;
        view.tilt = tilt;
        view.follow_low_cut = false;
        view.error = None;
        view.cut_selection = cut.map(|end| (end, moment, tilt));
        if view.timeline.cut_playback {
            view.timeline.cut_index = swap.cut_index;
        }
        self.radar_comparison.product_time = Some(ComparisonTarget {
            pane: swap.pane,
            station: swap.station,
            key: product_key(view),
            scan: swap.scan,
            anchor: swap.anchor,
            elevation: swap.elevation,
        });
        self.record_interaction("select_product");
    }

    pub(super) fn storm_neighbor_ui(
        &self,
        ui: &mut egui::Ui,
        pane: usize,
        point: [f64; 2],
    ) -> Option<NeighborAction> {
        let view = self.views.get(pane)?;
        use wxdata::radar_status::Availability::*;
        let selected = view.site.as_deref()?;
        let ready = view.painted_frame_details().and_then(|frame| frame["site"].as_str()) == Some(selected)
            && view.presented_time().is_some();
        let now = Utc::now();
        let live = view.timeline.following;
        let report = self.radar_site_status.as_ref().filter(|_| live);
        // Cache just the geometry. Feed health can change while the drawer stays open.
        type Geometry = ([f64; 2], Vec<(&'static str, f64, f64)>);
        let lookup = ui.id().with(("neighbor_radar", pane));
        let (_, sites) = ui.data_mut(|data| {
            if let Some(cached) = data.get_temp::<Geometry>(lookup).filter(|g| g.0 == point) {
                return cached;
            }
            let sites = wxdata::sites::all().filter(|s| wxdata::sites::is_nexrad(s.id)).filter_map(|site| {
                let radar = crate::elevation::BeamSite {
                    lon: site.longitude as f64, lat: site.latitude as f64,
                    ground_m: site.elevation_meters as f64, tower_m: wxdata::towers::tower_m(site.id),
                    tilt_deg: 0.5,
                };
                let beam = crate::elevation::coverage_at(radar, point, f64::NEG_INFINITY)?;
                Some((site.id, beam.ground_km, beam.center_km_agl * 1000.0 + radar.ground_m + radar.tower_m))
            }).collect();
            let entry: Geometry = (point, sites);
            data.insert_temp(lookup, entry.clone());
            entry
        });
        let mut ranked: Vec<_> = sites.into_iter().map(|(id, km, height)| {
            let status = report.map_or(Unknown, |r| r.availability(id, now));
            let rank = match status { Recent => 0, Unknown => 1, Delayed => 2, Stale => 3, NotOperating => 4 };
            (id, km, height, status, rank)
        }).collect();
        ranked.sort_by(|a,b| (a.0 != selected, a.4).cmp(&(b.0 != selected, b.4))
            .then_with(|| a.2.total_cmp(&b.2)));
        ui.weak(if live { "Feed status, then lowest beam · 0.5° estimate above sea level" }
            else { "Lowest beam · 0.5° estimate above sea level · archive availability unknown" });
        let mut action = None;
        let mut alternatives = 0;
        for (id, km, meters, status, _) in ranked {
            let distance = crate::geo::fmt_distance(km, self.metric_in(pane), 0);
            let height = if self.metric_in(pane) { format!("{meters:.0} m") }
                else { format!("{:.0} ft", meters * 3.28084) };
            let mut label = format!("{id} · {distance} · {height}");
            if live {
                let state = match status {
                    Recent => "Recent", Delayed => "Delayed", Stale => "Stale",
                    NotOperating => "Offline", Unknown => "Unknown",
                };
                label.push_str(&format!(" · {state}"));
                if let Some(at) = report.filter(|_| matches!(status, Recent | Delayed | Stale))
                    .and_then(|r| r.stations.get(id)).and_then(|s| s.level_two_received) {
                    label.push_str(&format!(" {}m", (now - at).num_minutes().max(0)));
                }
            }
            if id == selected {
                ui.strong(format!("Here · {label}"));
                continue;
            }
            if ui.add_enabled(ready, egui::Button::new(label).min_size(egui::vec2(0.0, 42.0)))
                .named(&format!("Compare {id}")).clicked() {
                action = Some(NeighborAction::Visit(pane, id));
            }
            alternatives += 1;
            if alternatives == 3 { break; }
        }
        if alternatives == 0 { ui.weak("No other radar in range."); }
        if !ready { ui.weak("Waiting for a displayed scan to compare."); }
        ui.weak(if live { "Times show feed receipt age. Terrain blockage unknown." }
            else { "Terrain blockage unknown." });
        action
    }

    pub(super) fn apply_storm_neighbor(&mut self, action: NeighborAction, ctx: &egui::Context) {
        match action {
            NeighborAction::Visit(pane, site) => {
                let Some(view) = self.views.get_mut(pane) else {
                    return;
                };
                let (Some(from), Some(time), Some(volume)) = (
                    view.site.clone(),
                    view.presented_time(),
                    view.volume.as_ref(),
                ) else {
                    return;
                };
                if view
                    .painted_frame_details()
                    .and_then(|frame| frame["site"].as_str())
                    != Some(from.as_str())
                    || from == site
                {
                    return;
                }
                let replay_range = view.timeline.replay.and_then(|(start, end)| {
                    Some((
                        view.timeline.frames.get(start)?.date_time()?,
                        view.timeline.frames.get(end)?.date_time()?,
                    ))
                });
                self.radar_comparison.neighbor = Some(NeighborReturn {
                    pane,
                    site: from,
                    away: site,
                    camera: view.camera,
                    product: product_key(view),
                    custom_product: view.custom_product.clone(),
                    follow_low_cut: view.follow_low_cut,
                    replay_range,
                    live: view.timeline.following && !view.timeline.playing,
                    time,
                    volume_ms: volume.time.timestamp_millis(),
                });
                select_neighbor_station(view, site.to_owned(), Some(time));
                self.warning_popup = None;
            }
            NeighborAction::Return(pane) => {
                let Some(previous) = self.radar_comparison.neighbor.take() else {
                    return;
                };
                let Some(view) = self.views.get_mut(pane) else {
                    return;
                };
                if previous.pane != pane || view.site.as_deref() != Some(previous.away) {
                    return;
                }
                let (moment, srv, tilt, cut) = previous.product;
                let time = (!previous.live).then_some(previous.time);
                select_neighbor_station(view, previous.site.clone(), time);
                view.camera = previous.camera;
                view.moment = moment;
                view.srv = srv;
                view.tilt = tilt;
                view.follow_low_cut = previous.follow_low_cut;
                view.custom_product = previous.custom_product;
                view.timeline.replay_time_range = previous.replay_range;
                view.recovery_cut = cut.map(|end| crate::view::RecoveryCut {
                    site: Some(previous.site),
                    volume_ms: previous.volume_ms,
                    selection: (end, moment, tilt),
                });
                self.warning_popup = None;
            }
        }
        ctx.request_repaint();
    }
}

fn missing_comparison_product(moment: Moment) -> &'static str {
    if moment == Moment::Velocity {
        "This scan contains no usable velocity data"
    } else {
        "This scan contains no usable rain intensity data"
    }
}

fn select_neighbor_station(view: &mut MapView, site: String, at: Option<DateTime<Utc>>) {
    view.site = Some(site);
    view.camera_placed = true;
    view.camera_motion.cancel();
    view.timeline.go_head();
    if let Some(at) = at {
        view.timeline.date = at.date_naive();
        view.timeline.following = false;
        view.timeline.seek_target = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_compare_resolves_a_real_velocity_cut_with_matching_acquisition_time() {
        let fixture = include_bytes!("../../../wxdata/tests/data/kfws-velocity-sweep.bin");
        let scan = Arc::new(level2::decode_volume(fixture.to_vec()).unwrap());
        let at = level2::observation_time_at(&scan, Moment::Velocity, 0, None)
            .and_then(|time| DateTime::from_timestamp_millis(time.newest_radial_ms))
            .unwrap();
        let volume = Volume::new(scan, "KFWS-fixture".into(), at);
        let (index, tilt, cut) = closest_cut(&volume, Moment::Velocity, 0.5, at).unwrap();
        assert_eq!(
            (index, tilt, cut.ended_at_ms),
            (0, 0, at.timestamp_millis())
        );
    }

    #[test]
    fn neighbor_comparison_seeks_the_original_time_without_moving_the_camera() {
        let camera = Camera::at_lonlat(-97.3, 32.6, 8.0);
        let mut view = MapView::new(Some("KFWS".into()), camera);
        view.moment = Moment::Velocity;
        view.srv = true;
        let time = DateTime::from_timestamp(1_351_175_000, 0).unwrap();
        select_neighbor_station(&mut view, "KDYX".into(), Some(time));
        assert_eq!(view.site.as_deref(), Some("KDYX"));
        assert_eq!(view.camera.center, camera.center);
        assert_eq!(view.camera.zoom, camera.zoom);
        assert_eq!(view.timeline.seek_target, Some(time));
        assert!(!view.timeline.following);
        assert_eq!(view.moment, Moment::Velocity);
        assert!(view.srv && view.camera_placed);
    }

    #[test]
    fn streamed_revision_can_be_frozen_through_its_live_timeline_slot() {
        let fixture = include_bytes!("../../../wxdata/tests/data/kfws-velocity-sweep.bin");
        let scan = Arc::new(level2::decode_volume(fixture.to_vec()).unwrap());
        let mut view = MapView::new(Some("KFWS".into()), Camera::at_lonlat(-97.3, 32.6, 8.0));
        let time = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let name = "KFWS-chunk-revision";
        assert!(view.receive_live(wxdata::live::Update {
            name: name.into(),
            time,
            scan,
            changed: vec![0.5],
            status: wxdata::live::ScanStatus {
                provider: "fixture",
                volume_start_ms: Some(time.timestamp_millis()),
                chunk_key: None,
                chunk_last_modified_ms: None,
                vcp: 12,
                cuts_received: 1,
                cuts_expected: 1,
                radials_received: 720,
                current_elevation_deg: Some(0.5),
                latency: std::time::Duration::ZERO,
                oldest_radial_age: None,
                sails_cuts: 0,
                mrle_cuts: 0,
                retries: 0,
                stream_active: true,
            },
        }));
        assert!(view.show_live_head_if_selected());
        assert!(hold_comparison_scan(&mut view, name));
        let selection = view.timeline.current().unwrap();
        assert!(selection.name().ends_with("_LIVE"));
        assert!(view.displays_frame(selection));
        assert!(!view.timeline.following);
    }

    #[test]
    fn two_product_comparison_holds_the_painted_scan_instead_of_the_requested_head() {
        let mut view = MapView::new(Some("KFWS".into()), Camera::at_lonlat(-97.3, 32.6, 8.0));
        view.timeline.frames = ["KFWS20261206_010000_V06", "KFWS20261206_010400_V06"]
            .into_iter()
            .map(|id| level2::Identifier::new(id.to_owned()))
            .collect();
        view.timeline.playhead = 1;
        view.timeline.following = true;
        view.timeline.playing = true;
        assert!(hold_comparison_scan(&mut view, "KFWS20261206_010000_V06"));
        assert_eq!(view.timeline.playhead, 0);
        assert!(!view.timeline.playing && !view.timeline.following);
    }
}
