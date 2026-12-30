//! A local operator rundown and loopback OBS browser source.
mod forecast;
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Serialize, Deserialize)]
struct Scene {
    revision: u64,
    scene: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera: Option<ProgramCamera>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    forecast: Option<(String, String)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ProgramCamera {
    url: String,
    credit: String,
}

#[derive(Default, Serialize)]
struct Program {
    #[serde(skip)]
    remote: Option<String>,
    #[serde(skip)]
    command: Option<String>,
    banner: Option<String>,
    outlook: Option<(String, String)>,
    running: bool,

    current: Option<Scene>,
    pending: Option<Scene>,
    #[serde(skip)]
    ready: bool,
    #[serde(skip)]
    issued_revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    app_origin: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    label: String,
    token: String,
    dwell: u16,
    last: Option<DateTime<Utc>>,
    warning_watch: Vec<(String, u8)>,
    #[serde(default)]
    camera: Option<ProgramCamera>,
    #[serde(default)]
    forecast: Option<(String, String)>,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    entries: Vec<Entry>,
    current: Option<Scene>,
}

#[derive(Default)]
pub(super) struct Broadcast {
    director: Option<crate::director::Director>,
    saved: Saved,
    server: Option<(u16, Arc<Mutex<Program>>)>,
    stage: Option<(usize, Instant)>,
    on_air: Option<(usize, Instant)>,
    label: String,
    camera_url: String,
    camera_credit: String,
    camera_permission: bool,
    include_forecast: bool,
    run: bool,
    message: String,
    loaded: bool,
    delay_min: u16,
    scheduled: Option<DateTime<Utc>>,
    interrupt: bool,
    outlook: forecast::ForecastOverlay,
    checked: Option<Instant>,
    holding: bool,
}

impl Broadcast {
    fn path() -> Option<PathBuf> {
        Some(crate::paths::data_dir()?.join("broadcast-program.json"))
    }

    fn save(&mut self, current: Option<Scene>) {
        self.saved.current = current;
        let result = Self::path()
            .ok_or_else(|| anyhow::anyhow!("Data directory unavailable"))
            .and_then(|path| {
                std::fs::create_dir_all(path.parent().expect("data path"))?;
                let temporary = path.with_extension("tmp");
                std::fs::write(&temporary, serde_json::to_vec(&self.saved)?)?;
                std::fs::rename(temporary, path)?;
                Ok(())
            });
        if let Err(error) = result {
            self.message = format!("Could not save rundown: {error}");
        }
    }

    fn start(&mut self) -> anyhow::Result<u16> {
        if let Some((port, _)) = self.server.as_ref() {
            return Ok(*port);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 8783))?;
        let port = listener.local_addr()?.port();
        let app_origin = std::env::var("HOOKECHO_PROGRAM_RENDERER")
            .ok()
            .and_then(|value| reqwest::Url::parse(&value).ok())
            .filter(|url| {
                matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
                    && url.scheme() == "http"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.path() == "/"
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
            .map(|url| url.to_string());
        let program = Arc::new(Mutex::new(Program {
            current: self.saved.current.clone(),
            app_origin,
            ..Program::default()
        }));
        let worker = Arc::clone(&program);
        std::thread::Builder::new()
            .name("hookecho-obs".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = serve(stream, port, &worker);
                }
            })?;
        self.server = Some((port, program));
        Ok(port)
    }

    fn stage(&mut self, index: usize) -> anyhow::Result<()> {
        self.start()?;
        let Some((_, handle)) = self.server.as_ref() else {
            return Ok(());
        };
        let entry = &self.saved.entries[index];
        let mut program = handle.lock().expect("program lock");
        let current = program
            .current
            .as_ref()
            .map_or(0, |current| current.revision);
        let next = program.issued_revision.max(current).saturating_add(1);
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random).map_err(|error| anyhow::anyhow!("{error}"))?;
        let nonce: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        program.issued_revision = next;
        program.pending = Some(Scene {
            revision: next,
            scene: entry.token.clone(),
            nonce: Some(nonce),
            camera: entry.camera.clone(),
            forecast: entry.forecast.clone(),
        });
        program.ready = false;
        self.stage = Some((index, Instant::now()));
        self.message = String::from("Preparing source in OBS…");
        Ok(())
    }

    fn commit(&mut self) {
        let Some((index, _)) = self.stage else { return };
        let Some((_, handle)) = &self.server else {
            return;
        };
        let current = {
            let mut program = handle.lock().expect("program lock");
            if !program.ready {
                return;
            }
            let Some(mut pending) = program.pending.take() else {
                return;
            };
            pending.nonce = None;
            program.current = Some(pending.clone());
            program.outlook = None;
            program.ready = false;
            pending
        };
        self.stage = None;
        self.on_air = Some((index, Instant::now()));
        self.saved.entries[index].last = Some(Utc::now());
        self.message = format!("On air · {}", self.saved.entries[index].label);
        self.save(Some(current));
    }

    fn ready(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|(_, handle)| handle.lock().expect("program lock").ready)
    }

    fn next_index(&self) -> Option<usize> {
        let len = self.saved.entries.len();
        (len > 0).then(|| self.on_air.map_or(0, |(index, _)| (index + 1) % len))
    }

    fn schedule_tick(&mut self, now: DateTime<Utc>) {
        if let Some(start) = self.scheduled.filter(|t| *t <= now) {
            self.scheduled = None;
            self.run = !self.saved.entries.is_empty() && now - start < chrono::Duration::minutes(1);
            if !self.run {
                self.message = "Start missed or no scenes. Start manually.".into();
            } else {
                self.on_air = None;
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.schedule_tick(Utc::now());
        if self.scheduled.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if let Some((_, handle)) = &self.server {
            let command = {
                let mut p = handle.lock().expect("program lock");
                if p.remote.is_some() || self.interrupt {
                    ctx.request_repaint_after(Duration::from_millis(400));
                }
                p.running = self.run;
                p.command.take()
            };
            if let Some(cmd) = command {
                match cmd.as_str() {
                    "pause" => {
                        self.run = false;
                        self.scheduled = None;
                    }
                    "play" if !self.saved.entries.is_empty() => {
                        self.run = true;
                        self.scheduled = None;
                    }
                    "next" if self.stage.is_none() => {
                        if let Some(i) = self.next_index() {
                            if let Err(e) = self.stage(i) {
                                self.message = e.to_string();
                            }
                        }
                    }
                    "take" if !self.holding => self.commit(),
                    _ => {}
                }
            }
        }
        if self.holding {
            // The on-air map stays live while the ticker overrides the rundown.
            if let Some((_, time)) = self.stage.as_mut() {
                *time = Instant::now();
            }
            if let Some((_, time)) = self.on_air.as_mut() {
                *time = Instant::now();
            }
            return;
        }

        if let Some((_, start)) = self.stage {
            if self.ready() && self.run {
                self.commit();
            } else if start.elapsed() > Duration::from_secs(60) {
                if let Some((_, handle)) = &self.server {
                    let mut program = handle.lock().expect("program lock");
                    program.pending = None;
                    program.ready = false;
                }
                self.stage = None;
                self.run = false;
                self.message =
                    "Source did not become ready. The last working scene remains on air.".into();
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        } else if self.run {
            if self.on_air.is_none_or(|(index, started)| {
                started.elapsed() >= Duration::from_secs(u64::from(self.saved.entries[index].dwell))
            }) {
                if let Some(next) = self.next_index() {
                    if let Err(error) = self.stage(next) {
                        self.run = false;
                        self.message = error.to_string();
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

impl HookEchoApp {
    pub(in crate::app) fn open_broadcast_mode(&mut self, from_map: bool) {
        let mut launch = || -> anyhow::Result<()> {
            let fragment = if from_map {
                let mode = if self.views[self.active].timeline.following {
                    crate::workspace::SceneTimeMode::Live
                } else {
                    crate::workspace::SceneTimeMode::Exact
                };
                let scene = self.shared_scene(mode)?;
                let i = scene.workspace.active;
                let pane = &scene.workspace.panes[i];
                let site = pane.site.as_deref().unwrap_or_default();
                let scan = match mode {
                    crate::workspace::SceneTimeMode::Live => "live",
                    crate::workspace::SceneTimeMode::Exact => {
                        let source = scene.radar_sources.get(i).and_then(Option::as_ref)
                            .filter(|s| s.cut_end_ms.is_none() && s.identifier(site).is_some())
                            .ok_or_else(|| anyhow::anyhow!("Select a complete Level II volume first."))?;
                        &source.object
                    }
                };
                crate::director::handoff(site, scan, pane.moment.short_name(), pane.tilt)?
            } else {
                String::new()
            };
            let port = crate::director::Director::ensure(&mut self.broadcast.director, self._rt.handle())?;
            crate::platform::open_url(&format!("http://127.0.0.1:{port}/{fragment}"))
                .map_err(anyhow::Error::msg)
        };
        if let Err(e) = launch() {
            self.toast(ToastKind::Error, format!("Broadcast Mode: {e}"));
        }
    }

    pub(super) fn show_broadcast_program(&mut self, ui: &mut egui::Ui) {
        let mut broadcast = std::mem::take(&mut self.broadcast);
        if !broadcast.loaded {
            broadcast.saved = Broadcast::path()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            broadcast.loaded = true;
        }
        ui.collapsing("OBS program and rundown", |ui| {
            if ui.button("Copy OBS Browser Source URL").clicked() {
                match broadcast.start() {
                    Ok(port) => ui.ctx().copy_text(format!("http://127.0.0.1:{port}/")),
                    Err(error) => broadcast.message = error.to_string(),
                }
            }
            ui.collapsing("Scene options", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut broadcast.camera_url)
                        .hint_text("Optional HTTPS camera MP4 or HLS URL")
                        .char_limit(600),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut broadcast.camera_credit)
                        .hint_text("Camera credit")
                        .char_limit(80),
                );
                ui.checkbox(
                    &mut broadcast.camera_permission,
                    "I have permission to broadcast this camera",
                );
                ui.checkbox(
                    &mut broadcast.include_forecast,
                    "Include saved forecast briefing",
                );
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut broadcast.label)
                        .hint_text("Scene name")
                        .char_limit(80),
                );
                if ui
                    .add_enabled(
                        broadcast.saved.entries.len() < 32,
                        egui::Button::new("Add current preview"),
                    )
                    .clicked()
                {
                    match self
                        .shared_scene(self.current_scene_time_mode())
                        .and_then(|scene| scene.encode())
                    {
                        Ok(token) => {
                            let label = if broadcast.label.trim().is_empty() {
                                self.views[self.active]
                                    .site
                                    .clone()
                                    .unwrap_or_else(|| "Radar".into())
                            } else {
                                broadcast.label.trim().to_owned()
                            };
                            let warning_watch = self
                                .active_alert_features()
                                .iter()
                                .filter_map(|feature| feature.alert.as_ref())
                                .filter(|alert| alert.nws_inline)
                                .take(64)
                                .map(|alert| (alert.event_key(), alerts::escalation(alert)))
                                .collect();
                            let camera = if broadcast.camera_url.trim().is_empty() {
                                None
                            } else {
                                match program_camera(
                                    &broadcast.camera_url,
                                    &broadcast.camera_credit,
                                    broadcast.camera_permission,
                                ) {
                                    Ok(camera) => Some(camera),
                                    Err(error) => {
                                        broadcast.message = error.to_string();
                                        return;
                                    }
                                }
                            };
                            let forecast = broadcast
                                .include_forecast
                                .then(|| self.forecast_program_card())
                                .flatten();
                            broadcast.saved.entries.push(Entry {
                                label,
                                token,
                                dwell: 20,
                                last: None,
                                warning_watch,
                                camera,
                                forecast,
                            });
                            broadcast.camera_url.clear();
                            broadcast.camera_credit.clear();
                            broadcast.camera_permission = false;
                            broadcast.label.clear();
                            broadcast.save(broadcast.saved.current.clone());
                        }
                        Err(error) => broadcast.message = error.to_string(),
                    }
                }
            });
            let mut stage = None;
            let mut edit = None;
            let mut changed = false;
            let can_edit = broadcast.stage.is_none() && !broadcast.run && broadcast.scheduled.is_none();
            let count = broadcast.saved.entries.len();
            ui.collapsing("Schedule & local remote", |ui| {
                ui.weak("Keep the desktop app and OBS source open. Live radar refreshes on air. Saved briefings stay fixed.");
                ui.checkbox(
                    &mut broadcast.outlook.enabled,
                    "Refresh NWS forecast at live scene center",
                );
                ui.weak("Sends the on-air map center to NWS every 15 minutes. Live cards replace saved briefings when available.");
                if let Some(start) = broadcast.scheduled {
                    ui.label(format!("Starts {}", start.format("%H:%M:%S UTC")));
                    if ui.button("Cancel start").clicked() {
                        broadcast.scheduled = None;
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut broadcast.delay_min)
                                .range(1..=1440)
                                .suffix(" min"),
                        );
                        if ui
                            .add_enabled(
                                can_edit && count > 0,
                                egui::Button::new("Start after delay"),
                            )
                            .clicked()
                        {
                            broadcast.scheduled =
                                Some(Utc::now() + chrono::Duration::minutes(broadcast.delay_min.max(1).into()));
                        }
                    });
                }
                if ui
                    .checkbox(
                        &mut broadcast.interrupt,
                        "Hold show for saved-place warnings",
                    )
                    .changed()
                {
                    broadcast.checked = None;
                }
                ui.weak("Fresh live NWS warnings only. A banner appears without sharing place names. Exact replays are excluded.");
                if broadcast.holding {
                    ui.strong("Warning on air · rotation held");
                }
                if ui.button("Copy local remote link").clicked() {
                    match broadcast.start() {
                        Ok(port) => {
                            let mut bytes = [0u8; 16];
                            if getrandom::fill(&mut bytes).is_ok() {
                                let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                                let mut p = broadcast.server.as_ref().unwrap().1.lock().unwrap();
                                p.command = None;
                                p.remote = Some(token.clone());
                                ui.ctx()
                                    .copy_text(format!("http://127.0.0.1:{port}/remote#{token}"));
                                broadcast.message =
                                    "Private control link copied · on this computer only".into();
                            }
                        }
                        Err(e) => broadcast.message = e.to_string(),
                    }
                }
                if let Some((_, handle)) = &broadcast.server {
                    let mut p = handle.lock().unwrap();
                    if p.remote.is_some() && ui.button("Disconnect remote").clicked() {
                        p.remote = None;
                        p.command = None;
                    }
                }
            });
            let features = self.active_alert_features();
            for (index, entry) in broadcast.saved.entries.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&entry.label);
                    let upgrade = features
                        .iter()
                        .filter_map(|feature| feature.alert.as_ref())
                        .any(|alert| {
                            entry.warning_watch.iter().any(|(key, rank)| {
                                key == &alert.event_key() && alerts::escalation(alert) > *rank
                            })
                        });
                    if upgrade {
                        ui.colored_label(egui::Color32::GOLD, "Official warning raised");
                    }
                    if let Some(last) = entry.last {
                        ui.weak(format!("Last aired {}", last.format("%H:%M:%S UTC")));
                    }
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut entry.dwell)
                                .range(5..=300)
                                .suffix(" s"),
                        )
                        .changed();
                    if ui.button("Stage").clicked() {
                        stage = Some(index);
                    }
                    if ui
                        .add_enabled(can_edit && index > 0, egui::Button::new("↑"))
                        .clicked()
                    {
                        edit = Some((index, Some(index - 1)));
                    }
                    if ui
                        .add_enabled(can_edit && index + 1 < count, egui::Button::new("↓"))
                        .clicked()
                    {
                        edit = Some((index, Some(index + 1)));
                    }
                    if ui
                        .add_enabled(can_edit, egui::Button::new("Remove"))
                        .clicked()
                    {
                        edit = Some((index, None));
                    }
                });
            }
            if let Some((index, to)) = edit {
                if let Some(to) = to {
                    broadcast.saved.entries.swap(index, to);
                } else {
                    broadcast.saved.entries.remove(index);
                }
                broadcast.on_air = None;
                changed = true;
            }
            if changed {
                broadcast.save(broadcast.saved.current.clone());
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!broadcast.holding && broadcast.ready(), egui::Button::new("Take live"))
                    .clicked()
                {
                    broadcast.commit();
                }
                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(if broadcast.run {
                            "Pause rundown"
                        } else {
                            "Play rundown"
                        }),
                    )
                    .clicked()
                {
                    broadcast.scheduled=None;
                    broadcast.run = !broadcast.run;
                }
                if ui
                    .add_enabled(count > 0, egui::Button::new("Skip to next"))
                    .clicked()
                {
                    stage = broadcast
                        .stage
                        .map(|(index, _)| (index + 1) % count)
                        .or_else(|| broadcast.next_index());
                }
            });
            if let Some(index) = stage {
                if let Err(error) = broadcast.stage(index) {
                    broadcast.message = error.to_string();
                }
            }
            if let Some(scene) = &broadcast.saved.current {
                if ui.button("Copy program for hosted publication").clicked() {
                    if let Ok(json) = serde_json::to_string(scene) {
                        ui.ctx().copy_text(json);
                    }
                }
            }
            if !broadcast.message.is_empty() {
                ui.label(&broadcast.message);
            }
        });
        self.broadcast = broadcast;
    }

    pub(super) fn tick_broadcast_program(&mut self, ctx: &egui::Context) {
        if self.broadcast.server.is_some()
            && (self.broadcast.interrupt || self.broadcast.holding)
            && self
                .broadcast
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.broadcast.checked = Some(Instant::now());
            let live = self
                .broadcast
                .saved
                .current
                .as_ref()
                .and_then(|s| crate::workspace::SharedScene::decode(&s.scene).ok())
                .is_some_and(|s| s.time_mode == crate::workspace::SceneTimeMode::Live);
            let banner = if self.broadcast.interrupt && live {
                self.live_warning_banner()
            } else {
                None
            };
            self.broadcast.holding = banner.is_some();
            if let Some((_, h)) = &self.broadcast.server {
                h.lock().unwrap().banner = banner;
            }
        }
        self.broadcast.poll(ctx);
        if let Some((_, handle)) = &self.broadcast.server {
            let mut overlay = std::mem::take(&mut self.broadcast.outlook);
            let card = overlay.tick(self, ctx, self.broadcast.saved.current.as_ref());
            handle.lock().expect("program lock").outlook = card;
            self.broadcast.outlook = overlay;
        }
    }

    fn live_warning_banner(&self) -> Option<String> {
        let health = self.request_health(RequestLane::Feed("Weather alerts"));
        if health.last_update_failed()
            || health.last_success? > health.freshness_window
            || self.settings.markers.is_empty()
        {
            return None;
        }
        let now = Utc::now();
        self.alert_features
            .iter()
            .filter_map(|f| {
                let a = f.alert.as_ref()?;
                let expires = a.expires?;
                if !a.nws_inline || expires <= now || a.sent_at? > now {
                    return None;
                }
                let bounds = f.bbox()?;
                self.settings
                    .markers
                    .iter()
                    .any(|m| warning_tones::warning_in_bounds(f, bounds, m))
                    .then_some(a)
            })
            .max_by_key(|a| alerts::escalation(a))
            .map(|a| {
                format!(
                    "NWS · {} · {} · until {}",
                    a.event,
                    a.area,
                    a.expires.unwrap().format("%H:%M UTC")
                )
            })
    }
}

fn program_camera(url: &str, credit: &str, permission: bool) -> anyhow::Result<ProgramCamera> {
    let url = reqwest::Url::parse(url.trim())?;
    anyhow::ensure!(
        permission
            && !credit.trim().is_empty()
            && url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url
                .host_str()
                .is_some_and(|host| host.contains('.') && host.parse::<std::net::IpAddr>().is_err())
            && (url.path().ends_with(".m3u8") || url.path().ends_with(".mp4")),
        "Enter a credited, permitted HTTPS MP4 or HLS URL without credentials."
    );
    Ok(ProgramCamera {
        url: url.to_string(),
        credit: credit.trim().into(),
    })
}

fn serve(mut stream: TcpStream, port: u16, handle: &Mutex<Program>) -> anyhow::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut reader = BufReader::new((&stream).take(8192));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let request = line
        .trim()
        .split(' ')
        .take(3)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut host_ok = false;
    let mut control = String::new();
    let mut nonce = String::new();
    let mut length = 0;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            match key.to_ascii_lowercase().as_str() {
                "host" => host_ok = value.trim() == format!("127.0.0.1:{port}"),
                "x-hookecho-control" => control = value.trim().to_owned(),
                "x-hookecho-ready" => nonce = value.trim().to_owned(),
                "content-length" => length = value.trim().parse::<usize>().unwrap_or(0),
                _ => (),
            }
        }
    }
    let (status, kind, data) = match (
        host_ok,
        request.first().map(String::as_str),
        request.get(1).map(String::as_str),
    ) {
        (true, Some("GET"), Some("/remote")) => (
            "200 OK",
            "text/html",
            include_bytes!("../../../../web/program-remote.html").to_vec(),
        ),
        (true, Some("POST"), Some("/control")) if (4..=5).contains(&length) => {
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let cmd = std::str::from_utf8(&body)?;
            let mut p = handle.lock().unwrap();
            let ok = p.remote.as_deref() == Some(control.as_str())
                && matches!(cmd, "play" | "pause" | "next" | "take")
                && p.command.is_none();
            if ok {
                p.command = Some(cmd.into());
            }
            (
                if ok {
                    "204 No Content"
                } else {
                    "403 Forbidden"
                },
                "text/plain",
                Vec::new(),
            )
        }
        (true, Some("GET"), Some("/")) => (
            "200 OK",
            "text/html",
            include_bytes!("../../../../web/program.html").to_vec(),
        ),
        (true, Some("GET"), Some("/program.js")) => (
            "200 OK",
            "text/javascript",
            include_bytes!("../../../../web/program.js").to_vec(),
        ),
        (true, Some("GET"), Some("/program-state.json")) => {
            let data = serde_json::to_vec(&*handle.lock().expect("program lock"))?;
            ("200 OK", "application/json", data)
        }
        (true, Some("POST"), Some("/program-ready")) if (1..=20).contains(&length) => {
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let revision = std::str::from_utf8(&body)?.parse::<u64>()?;
            let mut program = handle.lock().expect("program lock");
            let accepted = program.pending.as_ref().is_some_and(|scene| {
                scene.revision == revision && scene.nonce.as_deref() == Some(nonce.as_str())
            });
            if accepted {
                program.ready = true;
            }
            (
                if accepted {
                    "204 No Content"
                } else {
                    "409 Conflict"
                },
                "text/plain",
                Vec::new(),
            )
        }
        _ => ("404 Not Found", "text/plain", Vec::new()),
    };
    write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\r\n", data.len())?;
    stream.write_all(&data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_link_requires_local_host_and_current_key() {
        let handle = Mutex::new(Program {
            remote: Some("test-key".into()),
            ..Program::default()
        });
        let request = |host: &str, key: &str, body: &str| {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            write!(client, "POST /control HTTP/1.1\r\nHost: {host}:{port}\r\nX-HookEcho-Control: {key}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            serve(listener.accept().unwrap().0, port, &handle).unwrap();
            let mut reply = String::new();
            client.read_to_string(&mut reply).unwrap();
            reply.starts_with("HTTP/1.1 204")
        };
        assert!(!request("127.0.0.1", "", "play"));
        assert!(!request("example.org", "test-key", "play"));
        assert!(!request("127.0.0.1", "test-key", "stop"));
        assert!(request("127.0.0.1", "test-key", "next"));
        let mut p = handle.lock().unwrap();
        assert_eq!(p.command.take().as_deref(), Some("next"));
        assert!(!serde_json::to_string(&*p).unwrap().contains("test-key"));
        p.remote = None;
        drop(p);
        assert!(!request("127.0.0.1", "test-key", "play"));
    }

    #[test]
    fn program_take_requires_ready_and_preserves_last_scene_while_staging() {
        let scene = |revision| Scene {
            revision,
            scene: format!("scene_{revision}"),
            nonce: None,
            camera: None,
            forecast: None,
        };
        let state = Arc::new(Mutex::new(Program {
            current: Some(scene(1)),
            pending: Some(scene(2)),
            ..Program::default()
        }));
        let mut broadcast = Broadcast {
            server: Some((8783, state.clone())),
            stage: Some((0, Instant::now())),
            ..Broadcast::default()
        };
        broadcast.commit();
        assert_eq!(state.lock().unwrap().current.as_ref().unwrap().revision, 1);
        assert_eq!(state.lock().unwrap().pending.as_ref().unwrap().revision, 2);
    }

    #[test]
    fn scheduled_show_only_runs_once_and_never_after_long_sleep() {
        let now = Utc::now();
        let mut show = Broadcast::default();
        show.saved.entries.push(Entry {
            label: "Test".into(),
            token: "".into(),
            dwell: 20,
            last: None,
            warning_watch: vec![],
            camera: None,
            forecast: None,
        });
        show.scheduled = Some(now);
        show.schedule_tick(now - chrono::Duration::seconds(1));
        assert!(!show.run);
        show.schedule_tick(now);
        assert!(show.run && show.scheduled.is_none());
        show.run = false;
        show.scheduled = Some(now);
        show.schedule_tick(now + chrono::Duration::minutes(2));
        assert!(!show.run && show.scheduled.is_none());
    }

    #[test]
    fn program_camera_requires_credit_permission_and_public_media_url() {
        assert!(program_camera("https://weather.example/clip.mp4", "Camera owner", true).is_ok());
        assert!(program_camera("https://weather.example/clip.mp4", "Camera owner", false).is_err());
        assert!(program_camera(
            "https://weather.example/clip.mp4?token=value",
            "Camera owner",
            true
        )
        .is_err());
        assert!(program_camera("https://127.0.0.1/camera.m3u8", "Camera owner", true).is_err());
    }
}
