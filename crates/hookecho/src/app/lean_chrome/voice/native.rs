//! Native microphone lifetime is entirely inside a bounded background job.
//! The app holds the stop channel, never the platform-specific CPAL stream.
use super::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hookecho_voice::{Decoder, LIMIT, PACK};
use std::{fs, io::Read, path::PathBuf, sync::mpsc, time::Duration};

const BASE:&str="https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";
fn folder() -> Result<PathBuf, String> {
    crate::paths::data_dir()
        .map(|p| p.join("tinyasr-0b8ad96c"))
        .ok_or_else(|| "Voice storage unavailable".into())
}
fn installed() -> bool {
    folder().is_ok_and(|p| PACK.iter().all(|(name, ..)| p.join(name).is_file()))
}
fn load(download: bool) -> Result<Decoder, String> {
    let path = folder()?;
    let mut blobs: Vec<Vec<u8>> = Vec::new();
    for (name, size, _) in PACK {
        let reader: Box<dyn Read> = if download {
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(120))
                .build()
                .map_err(|e| e.to_string())?;
            Box::new(
                client
                    .get(format!("{BASE}/{name}"))
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|_| "English pack download failed")?,
            )
        } else {
            Box::new(
                fs::File::open(path.join(name)).map_err(|_| "Download the English pack again")?,
            )
        };
        let mut bytes = Vec::new();
        reader
            .take(size as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read the English pack")?;
        blobs.push(bytes);
    }
    let model = Decoder::new(&blobs[0], &blobs[1])?;
    if download {
        fs::create_dir_all(&path).map_err(|_| "Cannot create voice directory")?;
        for ((name, ..), bytes) in PACK.iter().zip(blobs) {
            fs::write(path.join(name), bytes).map_err(|_| "Cannot save voice pack")?;
        }
    }
    Ok(model)
}

#[cfg(target_os = "android")]
fn permission() -> jni::errors::Result<bool> {
    let Some(app) = crate::platform::android::app() else {
        return Ok(false);
    };
    // Same NativeActivity handles as the location permission path.
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr().cast()) };
    let perm = env.new_string("android.permission.RECORD_AUDIO")?;
    if env
        .call_method(
            &activity,
            "checkSelfPermission",
            "(Ljava/lang/String;)I",
            &[(&perm).into()],
        )?
        .i()?
        == 0
    {
        return Ok(true);
    }
    let arr = env.new_object_array(1, "java/lang/String", &perm)?;
    env.call_method(
        &activity,
        "requestPermissions",
        "([Ljava/lang/String;I)V",
        &[(&arr).into(), 130i32.into()],
    )?;
    Ok(false)
}

// Integrate at exactly 16 kHz even for fractional ratios like 44100/16000.
struct Samples {
    pcm: Vec<f32>,
    sum: f32,
    phase: u32,
}
impl Samples {
    fn add(&mut self, s: f32, rate: u32) {
        let mut left = 16000;
        while left > 0 && self.pcm.len() < LIMIT {
            let n = left.min(rate - self.phase);
            self.sum += s * n as f32;
            self.phase += n;
            left -= n;
            if self.phase == rate {
                self.pcm.push((self.sum / rate as f32).clamp(-1., 1.));
                self.sum = 0.;
                self.phase = 0;
            }
        }
    }
}
fn record<T: cpal::SizedSample + Copy>(
    device: &cpal::Device,
    cfg: &cpal::StreamConfig,
    stop: mpsc::Receiver<()>,
    tx: &mpsc::Sender<Update>,
) -> Result<Vec<f32>, String>
where
    f32: cpal::FromSample<T>,
{
    let samples = Arc::new(Mutex::new(Samples {
        pcm: Vec::with_capacity(LIMIT),
        sum: 0.,
        phase: 0,
    }));
    let buffer = samples.clone();
    let channels = cfg.channels as usize;
    let rate = cfg.sample_rate.0;
    if channels == 0 || rate == 0 {
        return Err("Invalid microphone format".into());
    }
    let (err, errors) = mpsc::channel();
    let stream = device
        .build_input_stream(
            cfg,
            move |data: &[T], _| {
                if let Ok(mut b) = buffer.lock() {
                    for frame in data.chunks_exact(channels) {
                        let s = frame
                            .iter()
                            .map(|&v| cpal::Sample::to_sample::<f32>(v))
                            .sum::<f32>()
                            / channels as f32;
                        b.add(s, rate)
                    }
                }
            },
            move |_| {
                let _ = err.send(());
            },
            None,
        )
        .map_err(|_| "Check microphone permission and input device")?;
    if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        return Err("Recording cancelled".into());
    }
    stream.play().map_err(|_| "Microphone unavailable")?;
    tx.send(Update::Listening).map_err(|_| "Cancelled")?;
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if errors.try_recv().is_ok() {
            return Err("Microphone disconnected".into());
        }
        match stop.recv_timeout(Duration::from_millis(20)) {
            Ok(()) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("Cancelled".into()),
            _ => {}
        }
    }
    drop(stream);
    let pcm = std::mem::take(&mut samples.lock().map_err(|_| "Recording failed")?.pcm);
    if pcm.len() < 2400 {
        return Err("Hold Talk while speaking, then release".into());
    }
    Ok(pcm)
}
fn capture(stop: mpsc::Receiver<()>, tx: &mpsc::Sender<Update>) -> Result<Vec<f32>, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("No microphone found")?;
    let cfg = device
        .default_input_config()
        .map_err(|_| "Check microphone access")?;
    use cpal::SampleFormat::*;
    match cfg.sample_format() {
        F32 => record::<f32>(&device, &cfg.into(), stop, tx),
        I16 => record::<i16>(&device, &cfg.into(), stop, tx),
        U16 => record::<u16>(&device, &cfg.into(), stop, tx),
        I32 => record::<i32>(&device, &cfg.into(), stop, tx),
        _ => Err("Unsupported microphone format".into()),
    }
}

enum Update {
    Ready(Box<Decoder>),
    Listening,
    Checking,
    Heard(Box<Decoder>, Result<String, String>),
    Error(String),
}
#[derive(Default)]
pub(super) struct Mic {
    open: bool,
    keyboard: bool,
    state: &'static str,
    label: String,
    heard: String,
    decoder: Option<Box<Decoder>>,
    updates: Option<mpsc::Receiver<Update>>,
    stop: Option<mpsc::Sender<()>>,
}
impl Mic {
    fn open(&mut self) {
        self.open = true;
        if installed() {
            self.prepare(false);
        }
    }
    fn release(&mut self) {
        self.keyboard = false;
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
    fn prepare(&mut self, download: bool) {
        let (tx, rx) = mpsc::channel();
        self.updates = Some(rx);
        self.state = "loading";
        self.label = if download {
            "Downloading English…"
        } else {
            "Loading English…"
        }
        .into();
        std::thread::spawn(move || {
            let _ = tx.send(match load(download) {
                Ok(d) => Update::Ready(Box::new(d)),
                Err(e) => Update::Error(e),
            });
        });
    }
    fn start(&mut self) {
        #[cfg(target_os = "android")]
        if !permission().unwrap_or(false) {
            self.label = "Allow microphone access, then press again.".into();
            return;
        }
        let Some(d) = self.decoder.take() else { return };
        let (end, stop) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        self.stop = Some(end);
        self.updates = Some(rx);
        self.state = "record";
        self.label = "Opening microphone…".into();
        self.heard.clear();
        std::thread::spawn(move || {
            let result = capture(stop, &tx).and_then(|pcm| {
                tx.send(Update::Checking).map_err(|_| "Cancelled")?;
                d.hear(&pcm)
            });
            let _ = tx.send(Update::Heard(d, result));
        });
    }
}

fn microphone_press(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Key {
        key: egui::Key::M, pressed: true, repeat: false, modifiers, ..
    } if modifiers.is_none())
}

impl HookEchoApp {
    fn start_voice(&mut self, ctx: &Context, mic: &mut Mic) {
        (mic.state, mic.label) = self.voice_event(ctx, false, 1, "begin");
        if mic.state == "started" {
            mic.start();
        }
        if mic.state != "record" {
            mic.keyboard = false;
            self.voice.turn = None;
        }
    }

    #[cfg(target_os = "android")]
    pub(in crate::app::lean_chrome) fn voice_panel_open(&self) -> bool {
        self.voice.mic.open
    }

    pub(in crate::app) fn voice_native(&mut self, ctx: &Context, blocked: bool) {
        let mut mic = std::mem::take(&mut self.voice.mic);
        let cancel = blocked
            || !ctx.input(|i| i.focused)
            || self.show_3d
            || (mic.open
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
        if cancel {
            self.voice.turn = None;
            return;
        }
        // A sheet owns the modal layer until the pass after it closes.
        if std::mem::take(&mut self.voice.open_requested) && !mic.open {
            mic.open();
        }
        // The optional full workbench reserves M for mute. A held key can
        // wake a cached pack, but never start a recording after key release.
        let shortcut = LIGHTWEIGHT_VIEWER
            && !self.capture_key
            && self.layout_draft.is_none()
            && self.monitor.is_none()
            && !ctx.text_edit_focused();
        if shortcut && ctx.input(|i| i.events.iter().any(microphone_press)) {
            if !mic.open {
                mic.open();
            }
            if !matches!(mic.state, "record" | "checking" | "review") {
                mic.keyboard = mic.decoder.is_some() || mic.state == "loading";
            }
        }
        if mic.keyboard && (!shortcut || !ctx.input(|i| i.key_down(egui::Key::M))) {
            mic.release();
        }
        if let Some(rx) = &mic.updates {
            ctx.request_repaint_after(Duration::from_millis(40));
            while let Ok(update) = rx.try_recv() {
                match update {
                    Update::Ready(d) => {
                        mic.decoder = Some(d);
                        mic.label.clear();
                        mic.state = "ready";
                    }
                    Update::Listening => mic.label = "Listening · release to finish".into(),
                    Update::Checking => {
                        mic.state = "checking";
                        mic.label = "Recognizing on device…".into();
                    }
                    Update::Heard(d, result) => {
                        mic.decoder = Some(d);
                        mic.stop = None;
                        mic.keyboard = false;
                        mic.state = "ready";
                        match result {
                            Ok(text) => {
                                mic.heard = text;
                                match hookecho_voice::command(&mic.heard) {
                                    Some(key) if key == "cancel" => {
                                        self.voice.turn = None;
                                        return;
                                    }
                                    Some(key) => {
                                        (mic.state, mic.label) =
                                            self.voice_event(ctx, false, 1, &format!("heard:{key}"))
                                    }
                                    None => {
                                        mic.label = "No match. Hold and try a longer phrase.".into()
                                    }
                                }
                            }
                            Err(msg) => mic.label = msg,
                        }
                    }
                    Update::Error(msg) => {
                        mic.keyboard = false;
                        mic.state = "error";
                        mic.label = msg;
                    }
                }
            }
            if !matches!(mic.state, "loading" | "record" | "checking") {
                mic.updates = None;
            }
        }
        if mic.keyboard && mic.decoder.is_some() {
            self.start_voice(ctx, &mut mic);
        }
        // The desktop header and phone sheet each provide a dedicated entry point.
        if (self.phone_active || self.voice.in_header) && !mic.open {
            self.voice.mic = mic;
            return;
        }
        let (anchor, offset) = if self.phone_active {
            (egui::Align2::CENTER_CENTER, [0., 0.])
        } else {
            (egui::Align2::RIGHT_BOTTOM, [-12., -114.])
        };
        let close = egui::Area::new(egui::Id::new("voice commands"))
            .order(egui::Order::Foreground)
            .anchor(anchor, offset)
            .movable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| self.draw_voice_panel(ctx, ui, &mut mic))
                    .inner
            })
            .inner;
        if close {
            self.voice.turn = None
        } else {
            self.voice.mic = mic
        }
    }

    fn draw_voice_panel(&mut self, ctx: &Context, ui: &mut egui::Ui, mic: &mut Mic) -> bool {
        if !mic.open {
            if ui
                .button("Voice")
                .on_hover_text(if LIGHTWEIGHT_VIEWER {
                    "Voice commands · Hold M to talk"
                } else {
                    "On-device voice commands"
                })
                .clicked()
            {
                mic.open();
            }
            return false;
        }
        ui.set_width(260.);
        ui.strong("Voice commands");
        ui.small("English · Audio stays on this device");
        // Keep the button's egui ID stable while the status changes mid-press.
        ui.label(if mic.heard.is_empty() {
            String::new()
        } else {
            format!("Heard “{}”", mic.heard)
        });
        ui.label(&mic.label);
        match mic.state {
            "review" | "undo" => {
                let undo = mic.state == "undo";
                let (title, key, limit) = if undo {
                    ("Undo", "undo", 6.)
                } else {
                    ("Apply", "apply", 30.)
                };
                ctx.request_repaint_after(Duration::from_millis(200));
                if self
                    .voice
                    .turn
                    .as_ref()
                    .is_none_or(|t| ctx.input(|i| i.time) - t.at > limit)
                {
                    return true;
                }
                if ui.button(title).clicked() {
                    (mic.state, mic.label) = self.voice_event(ctx, false, 1, key);
                }
            }
            "loading" | "checking" => {
                ui.spinner();
            }
            _ if mic.decoder.is_some() || mic.state == "record" => {
                let prompt = if LIGHTWEIGHT_VIEWER {
                    "Hold here or press and hold M · 5 s"
                } else {
                    "Hold to talk · 5 s"
                };
                let talk = egui::Button::new(prompt).sense(egui::Sense::click_and_drag());
                let held = ui.add_sized([240., 40.], talk).is_pointer_button_down_on();
                if held && mic.state != "record" && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.start_voice(ctx, mic);
                } else if !held && !mic.keyboard {
                    mic.release();
                }
                ui.small(
                    "Say “zoom in” or “zoom out” on the map. Add “all the way” to reach the limit. Say “velocity”, “radar”, “national”, “dual”, “quad”, “2D” or “3D” to switch. Try “add place”, “save this place as Home” or “add Dallas Texas”.",
                );
            }
            _ => {
                if ui.button("Download English · 33.7 MiB").clicked() {
                    mic.prepare(true);
                }
            }
        }
        if ui.button("Cancel").clicked() {
            return true;
        }
        if mic.updates.is_some() {
            return false;
        }
        let remove = ui
            .collapsing("Voice pack & licenses", |ui| {
                ui.small(include_str!("../../../../../../vendor/tinyasr/UPSTREAM.md"));
                egui::ScrollArea::vertical()
                    .max_height(100.)
                    .show(ui, |ui| {
                        ui.small(include_str!("../../../../../../vendor/tinyasr/LICENSE"));
                        ui.small(include_str!(
                            "../../../../../../vendor/tinyasr/SILERO-LICENSE"
                        ));
                    });
                installed() && ui.button("Remove voice pack").clicked()
            })
            .body_returned
            == Some(true);
        if remove {
            if let Ok(dir) = folder() {
                for (name, ..) in PACK {
                    if fs::remove_file(dir.join(name)).is_err() {
                        mic.label = "Could not remove the entire voice pack".into();
                        return false;
                    }
                }
            }
        }
        remove
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fresh_unmodified_m_starts_a_hold() {
        let press = |key, pressed, repeat, modifiers| {
            microphone_press(&egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers,
            })
        };
        use egui::{Key, Modifiers};
        assert!(press(Key::M, true, false, Modifiers::NONE));
        assert!(!press(Key::M, true, true, Modifiers::NONE));
        assert!(!press(Key::M, true, false, Modifiers::SHIFT));
        assert!(!press(Key::M, true, false, Modifiers::CTRL));
        assert!(!press(Key::M, false, false, Modifiers::NONE));
        assert!(!press(Key::N, true, false, Modifiers::NONE));
    }

    #[test]
    fn bounded_mono() {
        for rate in [8000, 16000, 44100, 48000] {
            let mut b = Samples {
                pcm: vec![],
                sum: 0.,
                phase: 0,
            };
            for _ in 0..rate * 6 {
                b.add(0.5, rate)
            }
            assert_eq!(b.pcm.len(), LIMIT);
            assert!(b.pcm.iter().all(|&s| s == 0.5));
        }
    }
}
