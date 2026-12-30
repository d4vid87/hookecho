//! Opt-in field views. The camera directory holds no images. Only a selection starts a
//! still request, and only an explicit play action starts streaming.
use super::{fs, ph, HookEchoApp};
use crate::app::cameras::valid_link;
use crate::{
    app::{HealthState, RequestLane},
    geo,
    render::mercator::{lonlat_to_world, world_to_lonlat, Camera},
    ui::a11y::Named as _,
};
use chrono::Utc;
use egui::{vec2, Align2, Color32, Context, FontId, Painter, Pos2, Rect, Stroke, Ui};

const CHASERS: RequestLane = RequestLane::Feed("Spotter Network");
const ROADS: RequestLane = RequestLane::Feed("Highway cameras");
const SKY: RequestLane = RequestLane::Feed("Webcams");
const PAGE: usize = 4;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Chasers,
    Roads,
    Sky,
    Saved,
}

impl Filter {
    const TABS: [Self; 5] = [
        Self::All,
        Self::Chasers,
        Self::Roads,
        Self::Sky,
        Self::Saved,
    ];
    fn includes(self, category: Self) -> bool {
        self == Self::All || self == category
    }
}

#[derive(Default)]
pub(super) struct State {
    filter: Filter,
    page: usize,
    include_gps: bool,
    active: bool,
    loading_roads: bool,
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Spotter(&'a wxdata::spotters::Spotter),
    Road(&'a wxdata::dotcams::DotCam),
    Sky(&'a wxdata::webcams::CamSite),
    Link(&'a str),
}

#[derive(Clone, Copy)]
struct Feed<'a> {
    source: Source<'a>,
    name: &'a str,
    point: [f64; 2],
}

impl Feed<'_> {
    fn style(self) -> (&'static str, Color32) {
        match self.source {
            Source::Spotter(s) if s.youtube_url.is_none() => (ph::BROADCAST, fs::MUTED),
            Source::Spotter(_) => (ph::VIDEO_CAMERA, fs::GOLD),
            Source::Road(_) => (ph::CAR, crate::workspace_style::NEON_GREEN),
            Source::Sky(_) => (ph::CAMERA, fs::ACCENT),
            Source::Link(_) => (ph::VIDEO_CAMERA, fs::INK),
        }
    }

    fn subtitle(self, app: &HookEchoApp) -> String {
        match self.source {
            Source::Spotter(s) => {
                let age = (Utc::now() - s.time).num_minutes().max(0);
                let video = s.youtube_url.as_ref().map_or("GPS only", |url| {
                    match app.chaser_video_state(url) {
                        wxdata::youtube::State::Unknown => "YouTube link",
                        state => state.label(),
                    }
                });
                format!("{video} · GPS {age}m ago")
            }
            Source::Road(c) => {
                let kind = match &c.stream_url {
                    Some(url) if app.camera_stream_is_live(url) => "Playing",
                    Some(_) => "Video",
                    None => "Still",
                };
                format!("{} · {kind}", c.agency)
            }
            Source::Sky(s) => if s.link.is_some() {
                "Windy.com · Still"
            } else {
                "FAA · Still"
            }
            .into(),
            Source::Link(_) => "Shared video link".into(),
        }
    }

    fn selection(self) -> Selection {
        match self.source {
            Source::Spotter(s) => Selection::Spotter(s.clone()),
            Source::Road(c) => Selection::Road(c.clone()),
            Source::Sky(s) => Selection::Sky(s.clone()),
            Source::Link(url) => Selection::Link(self.name.to_owned(), url.to_owned()),
        }
    }
}

// Clone only the tapped item before mutating the app.
enum Selection {
    Spotter(wxdata::spotters::Spotter),
    Road(wxdata::dotcams::DotCam),
    Sky(wxdata::webcams::CamSite),
    Link(String, String),
}

fn visible_chaser(
    s: &wxdata::spotters::Spotter,
    now: chrono::DateTime<Utc>,
    include_gps: bool,
) -> bool {
    (include_gps || s.youtube_url.is_some()) && s.within_active_timeframe(now, 60)
}

impl HookEchoApp {
    pub(in crate::app) fn layer_cameras_on(&self) -> bool {
        self.layer_prefs().cameras
            && !self.layers_paused()
            && !(self.lean_national_active() && self.national_timeline.previewing())
            && self
                .views
                .get(self.active)
                .is_some_and(|v| v.timeline.following)
    }

    pub(in crate::app) fn wants_highway_cameras(&self) -> bool {
        self.weather_layers.cameras.loading_roads
    }

    pub(in crate::app) fn open_camera_category(&mut self, ctx: &Context, chasers: bool) {
        self.open_layer_controls(ctx, super::Layer::Cameras);
        let state = &mut self.weather_layers.cameras;
        state.filter = if chasers { Filter::Chasers } else { Filter::All };
        state.page = 0;
        self.sync_layers_cameras();
    }

    pub(super) fn sync_layers_cameras(&mut self) {
        let on = self.layer_cameras_on();
        let filter = self.weather_layers.cameras.filter;
        let chasers = self.show_chaser_dashboard || (on && filter.includes(Filter::Chasers));
        let sky = on && filter.includes(Filter::Sky);
        let roads = self.show_stream_dashboard || (on && filter.includes(Filter::Roads));
        let was_roads = std::mem::replace(&mut self.weather_layers.cameras.loading_roads, roads);
        let was_on = std::mem::replace(&mut self.weather_layers.cameras.active, on);
        if was_on && !on {
            if self
                .detail
                .as_ref()
                .is_some_and(|d| d.camera.is_some() || d.body.starts_with("SPOTTER NETWORK"))
            {
                self.detail = None;
            }
            #[cfg(target_arch = "wasm32")]
            crate::platform::closeCameraVideo();
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.video_player = None;
            }
        }
        if was_roads != roads
            || (was_on && (!on || self.show_webcams != sky || self.show_spotters != chasers))
        {
            let mut requests = self
                .overlay_requests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !chasers && requests.cancel(&CHASERS) {
                self.spotters_last_fetch = None;
            }
            if !sky && requests.cancel(&SKY) {
                self.webcam_last_fetch = None;
            }
            if !roads && requests.cancel(&ROADS) {
                self.dotcam_last_fetch = None;
            }
        }
        self.show_spotters = chasers;
        self.show_webcams = sky;
    }

    pub(super) fn layers_cameras_subtitle(&self) -> String {
        if !self.layer_cameras_on() {
            return "Paused · Live radar only".into();
        }
        let filter = self.weather_layers.cameras.filter;
        match filter {
            Filter::All => "Chasers, weather & highways",
            Filter::Chasers => "Chasers · Spotter Network",
            Filter::Roads => "Roads · Caltrans & TxDOT",
            Filter::Sky => "Weather cameras",
            Filter::Saved => "Saved camera links",
        }
        .to_owned()
    }

    fn camera_feeds(&self) -> impl Iterator<Item = Feed<'_>> {
        let filter = self.weather_layers.cameras.filter;
        let gps = self.weather_layers.cameras.include_gps;
        let now = Utc::now();
        let wide = self.view_bounds();
        let fixed = wide.2 - wide.0 <= 20.;
        let chasers = self
            .spotters
            .iter()
            .filter(move |s| filter.includes(Filter::Chasers) && visible_chaser(s, now, gps))
            .map(|s| Feed {
                source: Source::Spotter(s),
                name: &s.name,
                point: [s.lon, s.lat],
            });
        let peers = self
            .peers
            .values()
            .filter(move |p| filter.includes(Filter::Chasers) && valid_link(p.video_url.trim()))
            .map(|p| Feed {
                source: Source::Link(p.video_url.trim()),
                name: &p.name,
                point: [p.lon, p.lat],
            });
        let saved = self
            .settings
            .markers
            .iter()
            .filter(move |m| filter.includes(Filter::Saved) && valid_link(m.video_url.trim()))
            .map(|m| Feed {
                source: Source::Link(m.video_url.trim()),
                name: &m.name,
                point: [m.lon, m.lat],
            });
        let weather = self
            .webcams
            .iter()
            .filter(move |s| {
                fixed && filter.includes(Filter::Sky) && s.cameras.iter().any(|c| !c.out_of_order)
            })
            .map(|s| Feed {
                source: Source::Sky(s),
                name: &s.name,
                point: [s.lon, s.lat],
            });
        let roads = self
            .stations
            .cams
            .iter()
            .filter(move |c| {
                fixed
                    && filter.includes(Filter::Roads)
                    && (c.stream_url.is_some() || c.image_url.is_some())
            })
            .map(|c| Feed {
                source: Source::Road(c),
                name: &c.name,
                point: [c.lon, c.lat],
            });
        chasers
            .chain(peers)
            .chain(saved)
            .chain(weather)
            .chain(roads)
    }

    fn camera_pins(&self, cam: Camera, rect: Rect) -> Vec<(Pos2, Feed<'_>)> {
        let vp = (rect.width(), rect.height());
        let mut pins = Vec::new();
        // Shared by painting and picking, so a tap never opens a hidden camera.
        for feed in self.camera_feeds() {
            let [lon, lat] = feed.point;
            let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), vp);
            let mut pos = rect.min + vec2(x, y);
            if matches!(feed.source, Source::Link(_)) {
                pos.x += 30.;
            } // Keep the Places pin accessible.
            if rect.shrink(11.).contains(pos) && spaced(pos, &pins) {
                pins.push((pos, feed));
                if pins.len() == 90 {
                    break;
                }
            }
        }
        pins
    }

    pub(in crate::app) fn paint_camera_pins(&self, p: &Painter, cam: Camera, rect: Rect) {
        let mut windy = false;
        for (pos, feed) in self.camera_pins(cam, rect) {
            let (icon, color) = feed.style();
            windy |= matches!(feed.source, Source::Sky(s) if s.link.is_some());
            if let Source::Spotter(sp) = feed.source {
                if let Some(h) = sp.heading {
                    let (x, y) = cam.heading_on_screen(
                        lonlat_to_world(sp.lon, sp.lat),
                        h as f64,
                        (rect.width(), rect.height()),
                    );
                    p.arrow(pos, vec2(x, y) * 22., Stroke::new(2., color));
                }
            }
            p.circle(pos, 11., fs::BASE, Stroke::new(1.4, color));
            p.text(
                pos,
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(14.),
                color,
            );
        }
        if windy {
            let pos = rect.left_bottom() + vec2(8., -78.);
            let credit = "Webcams provided by Windy.com";
            let text = p.layout_no_wrap(credit.into(), FontId::proportional(12.), fs::INK);
            p.rect_filled(
                Rect::from_min_size(pos, text.size()).expand(3.),
                3.,
                fs::BASE,
            );
            p.galley(pos, text, fs::INK);
        }
    }

    pub(in crate::app) fn tap_camera_pin(
        &mut self,
        ctx: &Context,
        pos: Pos2,
        cam: Camera,
        rect: Rect,
    ) -> bool {
        let selected = self
            .camera_pins(cam, rect)
            .into_iter()
            .filter(|(pin, _)| pin.distance_sq(pos) <= 18. * 18.)
            .min_by(|(a, _), (b, _)| a.distance_sq(pos).total_cmp(&b.distance_sq(pos)))
            .map(|(_, feed)| feed.selection());
        if let Some(s) = selected {
            self.open_feed(s, ctx);
            true
        } else {
            false
        }
    }

    fn open_feed(&mut self, choice: Selection, ctx: &Context) {
        self.weather_layers.open = false;
        self.cell_popup = None;
        self.warning_popup = None;
        self.detail = None;
        match choice {
            Selection::Spotter(s) => self.open_spotter(&s, ctx),
            Selection::Sky(s) => self.open_webcam(&s, ctx),
            Selection::Road(c) => self.open_dotcam(&c, ctx),
            Selection::Link(name, url) => self.watch_stream(name, url),
        }
        ctx.request_repaint();
    }

    pub(super) fn lean_camera_controls(&mut self, ui: &mut Ui) {
        if !self.layer_cameras_on() {
            fs::caption(
                ui,
                "Return to live radar for recent camera and chaser reports.",
            );
            return;
        }
        let state = &mut self.weather_layers.cameras;
        if let Some(i) = fs::tabs(
            ui,
            &["All", "Chasers", "Roads", "Sky", "Saved"],
            state.filter as usize,
        ) {
            state.filter = Filter::TABS[i];
            state.page = 0;
            ui.ctx().request_repaint();
        }
        let filter = state.filter;
        if filter.includes(Filter::Chasers)
            && ui
                .checkbox(
                    &mut state.include_gps,
                    "Include spotters without a video link",
                )
                .changed()
        {
            state.page = 0;
        }
        let mut page = state.page;
        let (west, south, east, north) = self.view_bounds();
        let fixed = east - west <= 20.;
        let (lon, lat) = self.views[self.active].camera.center;
        let (lon, lat) = world_to_lonlat(lon, lat);
        let mut feeds: Vec<_> = self
            .camera_feeds()
            .filter(|f| {
                let [x, y] = f.point;
                filter == Filter::Saved
                    || ((west..=east).contains(&x) && (south..=north).contains(&y))
            })
            .map(|f| (geo::great_circle([lon, lat], f.point), f))
            .collect();
        feeds.sort_unstable_by(|((a, _), _), ((b, _), _)| a.total_cmp(b));
        let total = feeds.len();
        let pages = total.div_ceil(PAGE).max(1);
        page = page.min(pages - 1);
        ui.horizontal(|ui| {
            let label = if filter == Filter::Saved {
                "saved"
            } else {
                "in view"
            };
            ui.strong(format!("{total} {label}"));
            if pages > 1 {
                if ui
                    .button(ph::CARET_LEFT)
                    .named("Previous cameras")
                    .clicked()
                {
                    page = (page + pages - 1) % pages;
                }
                ui.label(format!("{} / {pages}", page + 1));
                if ui.button(ph::CARET_RIGHT).named("Next cameras").clicked() {
                    page = (page + 1) % pages;
                }
            }
        });
        if total == 0 && filter == Filter::Chasers && !self.weather_layers.cameras.include_gps {
            fs::caption(
                ui,
                "No recent video links here. Zoom out or include GPS reports.",
            );
        }
        let mut pick = None;
        for ((distance, bearing), feed) in feeds.iter().skip(page * PAGE).take(PAGE) {
            let (icon, color) = feed.style();
            let label = format!(
                "{}  {} · {}",
                geo::fmt_distance(*distance, self.metric(), 1),
                geo::compass(*bearing as f32),
                feed.subtitle(self)
            );
            let (row, r) =
                ui.allocate_exact_size(vec2(ui.available_width(), 54.), egui::Sense::click());
            let r = r.named(feed.name).on_hover_text(label.clone());
            if r.clicked() {
                pick = Some((feed.point, feed.selection()));
            }
            if !ui.is_rect_visible(row) {
                continue;
            }
            let p = ui.painter();
            p.rect_filled(
                row,
                9.,
                if r.hovered() || r.has_focus() {
                    fs::EDGE
                } else {
                    fs::PANEL
                },
            );
            p.text(
                row.left_center() + vec2(19., 0.),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(19.),
                color,
            );
            let clipped = p.with_clip_rect(row.shrink2(vec2(8., 0.)).intersect(p.clip_rect()));
            clipped.text(
                row.left_center() + vec2(38., -10.),
                Align2::LEFT_CENTER,
                feed.name,
                FontId::proportional(14.),
                fs::INK,
            );
            clipped.text(
                row.left_center() + vec2(38., 10.),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.),
                fs::MUTED,
            );
        }
        if feeds
            .iter()
            .any(|(_, f)| matches!(f.source, Source::Sky(s) if s.link.is_some()))
        {
            fs::caption(ui, "Webcams provided by Windy.com");
        }
        drop(feeds);
        self.weather_layers.cameras.page = page;
        if filter == Filter::Saved {
            fs::caption(ui, "Add a video URL in Places → Edit → Advanced.");
        } else {
            let mut retry = false;
            for (category, name, lane) in [
                (Filter::Chasers, "Spotter Network", CHASERS),
                (Filter::Sky, "Weather cameras", SKY),
                (Filter::Roads, "Highway cameras", ROADS),
            ] {
                if !filter.includes(category) || (!fixed && category != Filter::Chasers) {
                    continue;
                }
                match self.request_health(lane).state() {
                    HealthState::Fetching | HealthState::Waiting => {
                        fs::caption(ui, format!("Loading {name}…"))
                    }
                    HealthState::Failed | HealthState::Stale => {
                        retry = true;
                        ui.colored_label(fs::GOLD, format!("{name} · Update unavailable"));
                    }
                    HealthState::Fresh => (),
                }
            }
            if retry && fs::action(ui, ph::ARROW_CLOCKWISE, "Refresh cameras", true) {
                self.spotters_last_fetch = None;
                self.dotcam_last_fetch = None;
                self.webcam_last_fetch = None;
                ui.ctx().request_repaint();
            }
            if !fixed && (filter.includes(Filter::Roads) || filter.includes(Filter::Sky)) {
                fs::caption(ui, "Zoom in for weather and highway cameras.");
            }
            if filter.includes(Filter::Roads) {
                fs::caption(ui, "Caltrans video & stills · TxDOT stills");
            }
            if filter.includes(Filter::Chasers) {
                fs::caption(
                    ui,
                    "Spotter Network · GPS within 1 hour. Video links may be offline.",
                );
            }
        }
        if let Some(([x, y], s)) = pick {
            let view = &mut self.views[self.active];
            view.camera_motion.cancel();
            view.camera.center = lonlat_to_world(x, y);
            view.camera_placed = true;
            self.open_feed(s, ui.ctx());
        }
    }
}

fn spaced(pos: Pos2, pins: &[(Pos2, Feed<'_>)]) -> bool {
    pins.iter().all(|(p, _)| pos.distance_sq(*p) >= 32. * 32.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_are_explicit_web_urls_only() {
        assert!(valid_link("https://example.com/feed.m3u8"));
        for url in [
            "",
            "data:text/plain,ok",
            "javascript:alert(1)",
            "file:///hi",
            "https://pw:secret@host.example",
        ] {
            assert!(!valid_link(url));
        }
    }
    #[test]
    fn exclude_future_stale_and_unlinked_reports() {
        let now = Utc::now();
        let mut s = wxdata::spotters::Spotter {
            name: "A".into(),
            lon: 1.,
            lat: 1.,
            heading: None,
            time: now,
            status: String::new(),
            youtube_url: None,
        };
        assert!(!visible_chaser(&s, now, false));
        assert!(visible_chaser(&s, now, true));
        s.youtube_url = Some("https://www.youtube.com/@example/live".into());
        assert!(visible_chaser(&s, now, false));
        s.time = now - chrono::Duration::minutes(61);
        assert!(!visible_chaser(&s, now, false));
        s.time = now + chrono::Duration::minutes(1);
        assert!(!visible_chaser(&s, now, true));
    }
    #[test]
    fn nearby_pins_leave_a_tap_target() {
        let feed = Feed {
            name: "One",
            source: Source::Link("https://example.com"),
            point: [0., 0.],
        };
        let pins = [(Pos2::ZERO, feed)];
        assert!(!spaced(egui::pos2(20., 0.), &pins));
        assert!(spaced(egui::pos2(33., 0.), &pins));
    }
}
