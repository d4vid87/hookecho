//! A local operator rundown and loopback OBS browser source.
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

    fn poll(&mut self, ctx: &egui::Context) {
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
            let can_edit = broadcast.stage.is_none() && !broadcast.run;
            let count = broadcast.saved.entries.len();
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
                    .add_enabled(broadcast.ready(), egui::Button::new("Take live"))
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
        self.broadcast.poll(ctx);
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
