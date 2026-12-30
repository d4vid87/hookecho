use super::*;
use crate::{loopexport::LoopFormat, workspace::SceneTimeMode};
use egui::Button;

fn embed(token: &str) -> String {
    format!(
        r#"<iframe title="HookEcho weather radar" src="https://app.hookecho.io/?embed#scene={token}" loading="lazy" referrerpolicy="no-referrer" allowfullscreen style="display:block;width:100%;height:80vh;min-height:360px;border:0"></iframe>"#
    )
}

fn page_html(token: &str, replay: bool) -> String {
    let label = if replay {
        "Archive replay"
    } else {
        "Live radar"
    };
    let frame = embed(token);
    format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>HookEcho · {label}</title><style>body{{background:#000;color:white;font:16px system-ui;margin:0}}header{{display:flex;justify-content:space-between;padding:16px}}a{{color:#f8ea70}}</style><header><strong>{label}</strong><a href="https://app.hookecho.io/#scene={token}">Open HookEcho ↗</a></header>{frame}<footer>Check scan times and official weather bulletins. Data availability varies.</footer></html>"#
    )
}

impl HookEchoApp {
    pub(super) fn studio_panel(&mut self, ui: &mut egui::Ui, page: &mut Option<ControlsPage>) {
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        if ui.button("Open Broadcast Mode ↗")
            .on_hover_text("Open the active NEXRAD station in a separate desk with output disarmed.")
            .clicked()
        {
            self.open_broadcast_mode(true);
        }
        ui.strong("Capture this view");
        ui.small(
            "Images include visible map labels and pins. Close other panels before recording.",
        );
        ui.checkbox(
            &mut self.settings.share_card,
            "Include station, time and credit",
        );
        if self.settings.share_card {
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.broadcast_branding)
                    .hint_text("Optional credit or channel name")
                    .char_limit(40),
            );
        }
        let busy = self.loop_export.is_some()
            || self.loop_encoding.is_some()
            || self.screenshot_pending.is_some()
            || self.share_card.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            ui.label("Loop format");
            ui.horizontal_wrapped(|ui| {
                for (i, label) in ["Screen", "16:9 wide", "9:16 vertical"].iter().enumerate() {
                    ui.selectable_value(&mut self.studio_aspect, i as u8, *label);
                }
            });
            if self.studio_aspect != 0 {
                ui.small("Fits the whole map. Match the window orientation for less padding.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save PNG").clicked() {
                    *page = None;
                    #[cfg(target_arch = "wasm32")]
                    self.request_capture(ui.ctx(), ShotDest::Download);
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(path) = crate::dialog::save_path("hookecho.png", "png") {
                        self.request_capture(ui.ctx(), ShotDest::File(path));
                    }
                }
                for (label, format) in [
                    ("GIF loop", LoopFormat::Gif),
                    ("Video loop", LoopFormat::Mp4),
                ] {
                    if ui.button(label).clicked() {
                        *page = None;
                        self.start_loop_export(format);
                    }
                }
            });
        });
        ui.separator();
        ui.strong("Publish a radar view");
        ui.small("Links include the map center. Saved places and credentials stay private. Check coverage and timing before sharing.");
        let id = ui.id().with("publish-mode");
        let mut mode = ui
            .data(|d| d.get_temp(id))
            .unwrap_or_else(|| self.current_scene_time_mode());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut mode, SceneTimeMode::Live, "Follow live");
            ui.selectable_value(&mut mode, SceneTimeMode::Exact, "Exact time");
        });
        ui.data_mut(|d| d.insert_temp(id, mode));
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "Share link",
                "Copy embed",
                "Save web page",
                "Copy scene JSON",
            ]
            .iter()
            .enumerate()
            {
                if ui.add(Button::new(*label)).clicked() {
                    if i == 0 {
                        self.share_scene_link(mode, ui.ctx());
                        continue;
                    }
                    match self.shared_scene(mode).and_then(|s| s.encode()) {
                        Ok(token) => {
                            if i == 2 {
                                let html = page_html(&token, mode == SceneTimeMode::Exact);
                                match crate::dialog::save_bytes("hookecho.html", "html", html.as_bytes()) {
                                    crate::dialog::Saved::Where(_) => {
                                        self.toast(ToastKind::Success, "Saved weather page")
                                    }
                                    crate::dialog::Saved::Failed(e) => self.toast(ToastKind::Error, e),
                                    crate::dialog::Saved::Cancelled => {}
                                }
                            } else {
                                let output = if i == 1 {
                                    embed(&token)
                                } else {
                                    serde_json::json!({"scene":token,"url":format!("https://app.hookecho.io/#scene={token}")}).to_string()
                                };
                                ui.ctx().copy_text(output);
                                self.toast(ToastKind::Success, "Copied to clipboard");
                            }
                        }
                        Err(e) => self.toast(ToastKind::Error, e.to_string()),
                    }
                }
            }
        });
        ui.small("Host the HTML on your own site. The radar loads from app.hookecho.io.");
        ui.separator();
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        {
            self.show_broadcast_program(ui);
            ui.collapsing("Publish a snapshot via ntfy", |ui| {
                ui.small("Anyone with this topic can see the image, including visible pins. Use a private, hard-to-guess topic on ntfy.sh.");
                let id = ui.id().with("studio-topic");
                let mut topic = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
                ui.add(egui::TextEdit::singleline(&mut topic).password(true).hint_text("ntfy topic").char_limit(64));
                let valid = !topic.is_empty() && topic.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c));
                if ui.add_enabled(valid && !busy, Button::new("Send this map to ntfy.sh")).clicked() {
                    *page = None;
                    self.request_capture(ui.ctx(), ShotDest::StudioPush(topic.clone()));
                    self.toast(ToastKind::Info, "Snapshot queued for ntfy.sh");
                }
                ui.data_mut(|d| d.insert_temp(id, topic));
            });
        }
        #[cfg(any(target_os = "android", target_arch = "wasm32"))]
        ui.weak("OBS and show scheduling are available in the desktop app.");
    }
}
#[test]
fn web_page_preserves_scene_and_labels_replay() {
    let page = page_html("abc-_", true);
    assert!(page.contains("Archive replay"));
    assert!(page.contains("?embed#scene=abc-_"));
    assert!(!page.contains("Live radar"));
}
