//! Settings Home cards lead to the existing focused settings pages.

use crate::app::PaletteEntry;
use crate::colormap::Palettes;
use crate::hotkeys::{self, BindableAction, Binding};
use crate::settings::{Settings, Theme, TimeDisplay, VelocityUnit};
use wxdata::level2::Moment;

#[derive(Default, PartialEq, Clone, Copy)]
enum Tab {
    #[default]
    Home,
    More,
    Appearance,
    Radar,
    Products,
    Alerts,
    Units,
    Workspaces,
    Hotkeys,
    Sync,
    Advanced,
    Help,
}

impl Tab {
    const ALL: [(Self, &'static str, &'static str); 10] = [
        (Self::Appearance, "Appearance", "Personalize"),
        (Self::Radar, "Radar & map", "Personalize"),
        (Self::Products, "Radar products", "Manage"),
        (Self::Alerts, "Alerts", "Personalize"),
        (Self::Units, "Units & time", "Personalize"),
        (Self::Workspaces, "Workspaces", "Manage"),
        (Self::Hotkeys, "Keyboard shortcuts", "Manage"),
        (Self::Sync, "Sync", "Manage"),
        (Self::Advanced, "Advanced", "More"),
        (Self::Help, "Help & setup", "More"),
    ];
    fn label(self) -> &'static str {
        match self {
            Self::Home => "Settings home",
            Self::More => "More settings",
            _ => Self::ALL.iter().find(|(tab, _, _)| *tab == self).unwrap().1,
        }
    }
}

fn library_nav(ui: &mut egui::Ui, tab: &mut Tab) {
    use egui::{Color32, RichText};
    ui.set_width(194.0);
    ui.label(RichText::new("SETTINGS LIBRARY").size(10.0).color(Color32::from_rgb(140, 172, 204)));
    ui.add_space(8.0);
    for (value, label, group) in Tab::ALL {
        if label == "Keyboard shortcuts" {
            ui.add_space(8.0);
            ui.label(RichText::new("MORE SETTINGS").size(10.0).color(Color32::from_rgb(140, 172, 204)));
        }
        if ui.add_sized([194.0, 38.0], egui::Button::new(label)
            .fill(if *tab == value { Color32::from_rgb(40, 85, 155) } else { Color32::from_rgb(32, 52, 71) }))
            .on_hover_text(group).clicked() { *tab = value; }
        ui.add_space(3.0);
    }
}

/// A small set of task destinations; all existing controls remain on their focused pages.
fn settings_home(ui: &mut egui::Ui, theme: Theme) -> Option<Tab> {
    use crate::ui::a11y::Named as _;
    use egui_phosphor::regular as ph;
    let mut selected = None;
    ui.heading("A radar that feels familiar.");
    ui.weak("Choose what you’d like to change.");
    ui.add_space(10.0);
    let cards = [
        (Tab::Appearance, "Theme, size & motion", ph::PALETTE, [44, 78, 133]),
        (Tab::Radar, "Source, products & map", ph::BROADCAST, [35, 80, 82]),
        (Tab::Alerts, "Map alerts & notices", ph::WARNING, [91, 65, 48]),
        (Tab::Units, "Distance, wind & clock", ph::CLOCK, [68, 55, 96]),
        (Tab::Workspaces, "Save a familiar setup", ph::SQUARES_FOUR, [44, 78, 133]),
        (Tab::More, "Shortcuts, sync & help", ph::DOTS_THREE, [48, 63, 76]),
    ];
    let columns = if ui.available_width() >= 650.0 { 3 } else if ui.available_width() >= 420.0 { 2 } else { 1 };
    let width = (ui.available_width() - 10.0 * (columns - 1) as f32) / columns as f32;
    for row in cards.chunks(columns) {
        ui.horizontal(|ui| {
            for &(tab, subtitle, icon, fill) in row {
                let mut text = egui::text::LayoutJob::default();
                for (line, size, color) in [
                    (format!("{icon}  {}\n", tab.label()), 16.0, egui::Color32::WHITE),
                    (subtitle.to_owned(), 11.0, egui::Color32::from_rgb(218, 229, 239)),
                ] {
                    text.append(&line, 0.0, egui::TextFormat {
                        font_id: egui::FontId::proportional(size), color, ..Default::default()
                    });
                }
                if ui.add_sized([width, 80.0], egui::Button::new(text)
                    .fill(egui::Color32::from_rgb(fill[0], fill[1], fill[2]))
                    .corner_radius(10.0)).named(tab.label()).clicked() {
                    selected = Some(tab);
                }
            }
        });
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.weak(format!("Current theme · {}", theme.label()));
        if ui.small_button("Change").clicked() { selected = Some(Tab::Appearance); }
    });
    selected
}

#[derive(Default, PartialEq, Clone, Copy)]
enum AlertTab {
    #[default]
    Map,
    Notify,
    Delivery,
}

impl AlertTab {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Map, "On the radar"),
        (Self::Notify, "Notify me"),
        (Self::Delivery, "Delivery"),
    ];
}

fn alert_navigation(ui: &mut egui::Ui, tab: &mut AlertTab) {
    let width = (ui.available_width() - 20.0) / 3.0;
    ui.horizontal(|ui| {
        for (value, label) in AlertTab::ALL {
            let selected = *tab == value;
            let mut button = egui::Button::new(label).selected(selected).corner_radius(8.0);
            if selected {
                button = button.fill(egui::Color32::from_rgb(79, 66, 110));
            }
            if ui.add_sized([width, 38.0], button).clicked() { *tab = value; }
        }
    });
}

/// What the app knows about the sync session, handed in so this window stays state-free.
pub struct SyncView<'a> {
    pub signed_in: bool,
    pub status: &'a str,
    /// The Google URL to visit, while a sign-in is in flight.
    pub login_url: Option<&'a str>,
    /// Unix seconds of the last successful sync (0 = never).
    pub last_sync: i64,
    pub busy: bool,
    pub conflict: bool,
}

/// What the user asked for in the Sync tab.
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum SyncAction {
    SignIn,
    SignOut,
    SyncNow,
    KeepDevice,
    UseDrive,
}

#[derive(Default)]
pub struct SettingsWindow {
    pub open: bool,
    tab: Tab,
    alert_tab: AlertTab,
    requested_page: Option<(Tab, AlertTab)>,
    pub map_changed: bool,
    prev_open: bool,
    /// Cached `.pal` file stems in the color-tables folder; rescanned on window/tab open.
    pal_stems: Vec<String>,
    scanned: bool,
    /// Hotkeys tab: the action whose key we're waiting on, the filter box, and the last conflict
    /// we resolved by stealing (shown inline so the theft isn't silent).
    rebinding: Option<BindableAction>,
    hotkey_query: String,
    stolen: Option<String>,
    /// Cache sizes, measured once on a background thread when the tab opens — a walk of a full
    /// tile cache is tens of thousands of `stat` calls and has no business on the UI thread.
    #[cfg(not(target_arch = "wasm32"))]
    storage: Option<std::sync::mpsc::Receiver<(Vec<crate::storage::Entry>, Option<String>)>>,
    #[cfg(not(target_arch = "wasm32"))]
    storage_rows: Option<Vec<crate::storage::Entry>>,
    #[cfg(not(target_arch = "wasm32"))]
    storage_error: Option<String>,
    /// Set by the Help page's two buttons; the app drains them after `show`.
    pub run_setup: bool,
    pub run_tour: bool,
    /// True while a keypress is being captured — the app stands its global hotkey table down so
    /// binding `A` doesn't also toggle the alert panel.
    pub capturing: bool,
}

impl SettingsWindow {
    /// Open the notification controls from a workspace shortcut, even when Settings was closed.
    pub fn open_notifications(&mut self) {
        self.open = true;
        self.requested_page = Some((Tab::Alerts, AlertTab::Notify));
    }

    pub(crate) fn open_appearance(&mut self) {
        self.open = true;
        self.requested_page = Some((Tab::Appearance, AlertTab::default()));
    }

    /// `palettes` is read-only here (for parse-error badges); edits go through `settings` and
    /// the app reloads tables via the settings dirty-diff.
    #[allow(clippy::too_many_arguments)] // Settings and live map filters have separate owners.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        settings: &mut Settings,
        filters: &mut crate::app::OverlayFilters,
        palettes: &Palettes,
        sync: SyncView,
        entries: &[PaletteEntry],
        drawer: &mut crate::ui::drawer::Drawer,
    ) -> Option<SyncAction> {
        let mut action = None;
        self.map_changed = false;
        if self.open && !self.prev_open {
            self.tab = Tab::Home;
            self.alert_tab = AlertTab::Map;
            self.rebinding = None;
            self.scanned = false; // rescan the folder each time the window opens
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.storage_rows = None; // and re-measure the caches, which move between visits
            }
        }
        if let Some((tab, alert_tab)) = self.requested_page.take() {
            self.tab = tab;
            self.alert_tab = alert_tab;
        }
        self.prev_open = self.open;

        let mut open = self.open;
        let Some(window) = drawer.page_sized_fixed(
            ctx,
            "Settings",
            &mut open,
            960.0,
            egui::Window::new("Settings"),
        ) else {
            self.open = open;
            return None;
        };
        let frame = egui::Frame::new()
            .fill(egui::Color32::from_rgb(23, 38, 56))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(89, 123, 152)))
            .inner_margin(18.0)
            .corner_radius(12.0);
        window.vscroll(false).frame(frame).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
            ui.spacing_mut().interact_size.y = 32.0;
            ui.spacing_mut().text_edit_width = 180.0;
            ui.visuals_mut().faint_bg_color = egui::Color32::from_rgb(32, 51, 67);
            ui.visuals_mut().weak_text_color = Some(egui::Color32::from_rgb(160, 185, 204));
            ui.visuals_mut().widgets.noninteractive.bg_stroke.color = egui::Color32::from_rgb(61, 91, 113);
            let split_library = ui.available_width() >= 650.0;
            let previous = self.tab;
            if self.tab == Tab::Alerts && !split_library {
                if ui.button("← Settings home").clicked() { self.tab = Tab::Home; }
                alert_navigation(ui, &mut self.alert_tab);
                ui.add_space(4.0);
            }
            // The drawer has a fixed viewport rect, but egui's first window pass reports a
            // shrink-wrapped `available_height`. Budget from the viewport so both columns fill it.
            let content_height = if cfg!(target_os = "android") || ctx.content_rect().width() < 600.0 {
                (ctx.content_rect().height() - 110.0).max(80.0)
            } else {
                (ctx.content_rect().height() - 354.0).max(80.0)
            };
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), content_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.horizontal(|ui| {
                        if split_library {
                            ui.vertical(|ui| {
                                ui.set_width(194.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("settings_library_nav")
                                    .max_height(content_height)
                                    .min_scrolled_height(content_height)
                                    .show(ui, |ui| library_nav(ui, &mut self.tab));
                            });
                            ui.separator();
                        }
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                        .id_salt(("settings_content", self.tab.label(), self.alert_tab as u8))
                        .auto_shrink([false, false])
                        .max_height(content_height)
                        .min_scrolled_height(content_height)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if self.tab != Tab::Home && self.tab != Tab::Alerts && !split_library {
                                if ui.button("← Settings home").clicked() {
                                    self.tab = Tab::Home;
                                }
                                ui.add_space(6.0);
                                ui.heading(self.tab.label());
                                ui.add_space(8.0);
                            }
                            if split_library {
                                ui.label(egui::RichText::new(self.tab.label().to_uppercase()).size(11.0).color(egui::Color32::from_rgb(137, 202, 255)));
                                ui.add_space(8.0);
                            }
                            if self.tab == Tab::Alerts && split_library { alert_navigation(ui, &mut self.alert_tab); }
                            match self.tab {
                                Tab::Home => {
                                    if let Some(tab) = settings_home(ui, settings.theme) {
                                        self.tab = tab;
                                    }
                                }
                                Tab::More => {
                                    for tab in [Tab::Hotkeys, Tab::Sync, Tab::Advanced, Tab::Help] {
                                        if ui.add_sized([ui.available_width(), 44.0],
                                            egui::Button::new(format!("{}  →", tab.label()))
                                                .fill(egui::Color32::from_rgb(32, 52, 71))).clicked() {
                                            self.tab = tab;
                                        }
                                    }
                                }
                                Tab::Appearance => appearance_tab(ui, settings),
                                Tab::Radar => {
                                    settings_group(ui, "Radar defaults", |ui| {
                                        radar_defaults(ui, settings)
                                    });
                                    settings_group(ui, "Map", |ui| basemaps_tab(ui, settings));
                                    if ui.button("Radar products & controls →").clicked() {
                                        self.tab = Tab::Products;
                                    }
                                    ui.collapsing("Radar palettes", |ui| {
                                        self.palettes_tab(ui, settings, palettes)
                                    });
                                }
                                Tab::Products => radar_products_tab(ui, settings),
                                Tab::Alerts => self.map_changed |= alerts_tab(ui, settings, filters, self.alert_tab),
                                Tab::Units => settings_group(ui, "Measurement & clock", |ui| {
                                    units_tab(ui, settings)
                                }),
                                Tab::Workspaces => workspaces_tab(ui, settings),
                                Tab::Hotkeys => self.hotkeys_tab(ui, settings, entries),
                                Tab::Sync => action = sync_tab(ui, settings, &sync),
                                Tab::Advanced => {
                                    settings_group(ui, "Background", |ui| {
                                        background_settings(ui, settings)
                                    });
                                    ui.collapsing("Weather data connections", |ui| {
                                        integrations_tab(ui, settings)
                                    });
                                    ui.collapsing("AI summaries", |ui| ai_settings(ui, settings));
                                    #[cfg(not(target_arch = "wasm32"))]
                                    ui.collapsing("Storage & cache", |ui| {
                                        self.storage_tab(ui, settings)
                                    });
                                    #[cfg(target_arch = "wasm32")]
                                    ui.collapsing("Storage & cache", browser_storage_tab);
                                }
                                Tab::Help => help_tab(ui, &mut self.run_setup, &mut self.run_tour),
                            }
                        });
                        });
                    });
                },
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.weak("Changes save automatically");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_sized([92.0, 34.0], egui::Button::new("Done")).clicked() {
                        open = false;
                    }
                });
            });
            if self.tab != previous {
                self.rebinding = None;
            }
        });
        self.capturing = self.rebinding.is_some() && open;
        if !open {
            self.rebinding = None;
        }
        self.open = open;
        action
    }

    /// What the app has written to disk, and the buttons that take it back.
    #[cfg(not(target_arch = "wasm32"))]
    fn storage_tab(&mut self, ui: &mut egui::Ui, settings: &mut Settings) {
        // Kick off one measurement per tab visit; the walk lands over a channel a frame or two
        // later, and the rows stay put until Refresh or a Clear asks for a fresh one.
        if self.storage.is_none() && self.storage_rows.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send((crate::storage::report(), None));
            });
            self.storage = Some(rx);
        }
        if let Some(rx) = &self.storage {
            match rx.try_recv() {
                Ok((rows, error)) => {
                    self.storage_rows = Some(rows);
                    self.storage_error = error;
                    self.storage = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.storage = None;
                    self.storage_rows = Some(Vec::new());
                    self.storage_error = Some("Storage operation could not finish".into());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        let Some(rows) = &self.storage_rows else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Updating storage…");
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            return;
        };

        let total: u64 = rows.iter().map(|r| r.bytes).sum();
        let mut recheck = false;
        let mut clear = None;
        ui.horizontal(|ui| {
            ui.strong(format!("{} in caches", crate::storage::human(total)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                recheck |= ui.button("Refresh").clicked();
            });
        });
        ui.weak("Clear removes browsing caches. Your downloaded offline map area is kept.");
        if let Some(error) = &self.storage_error { ui.colored_label(egui::Color32::LIGHT_RED, error); }
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.label(row.label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Only the capped directories get a Clear: the loose-files row is a
                        // mixture of things with different owners (the alert snapshot is read at
                        // startup), and deleting it wholesale is not a button's decision.
                        if row.cap.is_some() {
                            if ui.button("Clear").clicked() {
                                clear = Some(row.path.clone());
                            }
                            if ui.button("Open").clicked() {
                                let _ = crate::platform::open_url(&row.path.to_string_lossy());
                            }
                        }
                        match row.cap {
                            Some(cap) => ui.weak(format!(
                                "{} of {}",
                                crate::storage::human(row.bytes),
                                crate::storage::human(cap)
                            )),
                            None => ui.weak(crate::storage::human(row.bytes)),
                        };
                    });
                });
            }
        });
        if let Some(path) = clear {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let error = crate::storage::clear(&path).err().map(|error| format!("Could not clear cache: {error}"));
                let _ = tx.send((crate::storage::report(), error));
                ctx.request_repaint();
            });
            self.storage = Some(rx);
            self.storage_rows = None;
            self.storage_error = None;
        } else if recheck {
            self.storage_rows = None;
        }

        // The caps themselves. The sweep runs at startup (deleting mid-session would race the
        // fetch tasks writing into the same directories), so a change lands on the next launch.
        ui.separator();
        ui.label(egui::RichText::new("Limits").small().strong());
        for (label, mb, hint) in [
            (
                "Radar volumes",
                &mut settings.volume_cache_mb,
                "0 uses the platform default: 2 GB on the desktop, 300 MB on Android.",
            ),
            (
                "Map tiles (per cache)",
                &mut settings.tile_disk_cache_mb,
                "Raster and vector caches share a 250 MB ceiling; each may use up to 125 MB.",
            ),
        ] {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.add(
                    egui::DragValue::new(mb)
                        .range(0..=64_000)
                        .speed(50.0)
                        .suffix(" MB"),
                )
                .on_hover_text(hint);
                if *mb == 0 {
                    ui.weak("default");
                }
            });
        }
        ui.weak("New limits apply at the next start.");
    }

    /// Rebindable keyboard shortcuts. Rows come from the binding table itself, so anything the
    /// command registry can do is bindable; `Palette` rows borrow the registry's own label.
    fn hotkeys_tab(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        entries: &[PaletteEntry],
    ) {
        let name = |a: BindableAction| -> String {
            match a {
                BindableAction::Palette(p) => entries
                    .iter()
                    .find(|e| e.action == p)
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| format!("{p:?}")),
                other => hotkeys::label(other).unwrap_or("").to_string(),
            }
        };

        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.text_edit_singleline(&mut self.hotkey_query);
            if ui.button("Reset to defaults").clicked() {
                settings.keybinds.clear();
                self.rebinding = None;
                self.stolen = None;
            }
        });
        ui.label(
            egui::RichText::new(
                "Click a shortcut, then press the key you want. Escape cancels — it always closes \
                 whatever is in front of you, so it can't be bound.",
            )
            .weak()
            .small(),
        );
        ui.separator();

        // First edit copies the whole shipped table into settings, so a later change to the
        // defaults doesn't silently rewrite keys the user already learned.
        if settings.keybinds.is_empty() {
            settings.keybinds = hotkeys::defaults();
        }

        // Capture: the first real keypress while a row is armed becomes its binding.
        if let Some(target) = self.rebinding {
            if let Some((mods, key)) = ui.ctx().input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if *key != egui::Key::Escape => Some((*modifiers, *key)),
                    _ => None,
                })
            }) {
                let shortcut = egui::KeyboardShortcut::new(mods, key);
                self.stolen =
                    hotkeys::conflict(&settings.keybinds, shortcut, target).map(|b| name(b.action));
                settings.keybinds.retain(|b| b.shortcut != shortcut);
                if let Some(row) = settings.keybinds.iter_mut().find(|b| b.action == target) {
                    row.shortcut = shortcut;
                } else {
                    settings.keybinds.push(Binding {
                        shortcut,
                        action: target,
                    });
                }
                self.rebinding = None;
            } else if ui
                .ctx()
                .input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.any_click())
            {
                self.rebinding = None;
            }
        }

        if let Some(lost) = &self.stolen {
            ui.colored_label(
                egui::Color32::from_rgb(230, 170, 60),
                format!("“{lost}” lost that key and is now unbound."),
            );
        }

        let rows: Vec<(usize, String)> = settings
            .keybinds
            .iter()
            .enumerate()
            .map(|(i, b)| (i, name(b.action)))
            .filter(|(_, label)| {
                crate::ui::layers_panel::fuzzy(&self.hotkey_query, label).is_some()
            })
            .collect();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, label) in rows {
                let armed = self.rebinding == Some(settings.keybinds[i].action);
                let text = if armed {
                    "press a key…".to_string()
                } else {
                    ui.ctx().format_shortcut(&settings.keybinds[i].shortcut)
                };
                ui.horizontal(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.selectable_label(armed, text).clicked() {
                            self.rebinding = if armed {
                                None
                            } else {
                                self.stolen = None;
                                Some(settings.keybinds[i].action)
                            };
                        }
                    });
                });
            }
        });
    }

    fn rescan(&mut self) {
        self.pal_stems.clear();
        if let Some(dir) = Settings::colortables_dir() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    // File names, not stems: `.pal` and `.pal3` both load, and two tables can
                    // share a stem.
                    if p.extension().is_some_and(|x| {
                        x.eq_ignore_ascii_case("pal") || x.eq_ignore_ascii_case("pal3")
                    }) {
                        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                            self.pal_stems.push(name.to_string());
                        }
                    }
                }
            }
        }
        self.pal_stems.sort();
        self.scanned = true;
    }

    fn palettes_tab(&mut self, ui: &mut egui::Ui, settings: &mut Settings, palettes: &Palettes) {
        // Collected up front: the combo below writes to `settings` while this is being read.
        let imported: Vec<String> = settings.web_files.keys().cloned().collect();
        if !self.scanned {
            self.rescan();
        }
        let dir = Settings::colortables_dir();
        ui.horizontal(|ui| {
            ui.label("Color tables (GRLevelX .pal)");
            if ui.button("⟳ Rescan folder").clicked() {
                self.scanned = false;
            }
        });
        if let Some(d) = &dir {
            ui.weak(format!("folder: {}", d.display()));
        }
        ui.add_space(4.0);

        egui::Grid::new("palette_grid")
            .num_columns(3)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                for moment in Moment::ALL {
                    let key = moment.short_name();
                    ui.label(key);

                    let current = settings.palette_for(moment).cloned();
                    let default = crate::colormap::default_name(moment, settings.theme);
                    // A `builtin:` value names a compiled-in alternate, not a file, so it has no
                    // stem — show the alternate's own name.
                    let builtin = current
                        .as_deref()
                        .and_then(|v| v.strip_prefix(crate::colormap::BUILTIN_PREFIX))
                        .map(str::to_string);
                    let current_stem = current
                        .as_deref()
                        .filter(|_| builtin.is_none())
                        .and_then(|p| std::path::Path::new(p).file_name().and_then(|s| s.to_str()))
                        .map(str::to_string);
                    let selected_text = builtin
                        .clone()
                        .or_else(|| current_stem.clone())
                        .unwrap_or_else(|| default.to_string());

                    egui::ComboBox::from_id_salt(("pal_combo", key))
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            for name in crate::colormap::palette_names(moment, settings.theme) {
                                let is_sel = current_stem.is_none() && builtin.as_deref().unwrap_or(default) == name;
                                if ui.selectable_label(is_sel, name).clicked() {
                                    let value = (name != default)
                                        .then(|| format!("{}{name}", crate::colormap::BUILTIN_PREFIX));
                                    settings.set_palette_for(moment, value);
                                }
                            }
                            for stem in &self.pal_stems {
                                let is_sel = current_stem.as_deref() == Some(stem.as_str());
                                if ui.selectable_label(is_sel, stem).clicked() {
                                    if let Some(d) = &dir {
                                        let path = d.join(stem);
                                        settings.set_palette_for(moment, Some(path.to_string_lossy().into_owned()));
                                    }
                                }
                            }
                            // Tables that live in the settings rather than on disk (the browser
                            // has nowhere to put a file). Named, not pathed — the name is the
                            // whole handle.
                            for name in &imported {
                                let is_sel = current.as_deref() == Some(name.as_str());
                                if ui.selectable_label(is_sel, name).clicked() {
                                    settings.set_palette_for(moment, Some(name.clone()));
                                }
                            }
                        });

                    if ui.button("Browse…").clicked() {
                        // Tagged with the moment key: the picker answers later (always, on
                        // Android), and by then nothing else remembers which row asked.
                        crate::dialog::request_open(crate::dialog::ImportKind::Palette, key);
                    }
                    ui.end_row();

                    if let Some(err) = &palettes.errors[moment.index()] {
                        ui.label("");
                        ui.colored_label(egui::Color32::from_rgb(230, 170, 80), format!("⚠ {err}"));
                        ui.label("");
                        ui.end_row();
                    }
                }
            });
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_storage_tab(ui: &mut egui::Ui) {
    let (rows, ready, error) = wxdata::object_cache::known_stats();
    if !ready {
        ui.spinner();
        ui.ctx().request_repaint();
        return;
    }
    ui.weak("Automatic weather-data cache. Saved chase packs are separate and stay pinned.");
    if rows.is_empty() {
        ui.label("No automatic weather data cached yet.");
    }
    for row in rows {
        ui.horizontal(|ui| {
            ui.label(row.family.to_uppercase());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear").clicked() {
                    wxdata::object_cache::spawn_clear(row.family.clone());
                }
                ui.weak(format!(
                    "{} objects · {} of {}",
                    row.objects,
                    human_bytes(row.bytes),
                    human_bytes(row.cap)
                ));
            });
        });
    }
    if let Some(error) = error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}

#[cfg(target_arch = "wasm32")]
fn human_bytes(bytes: usize) -> String {
    let mb = bytes as f64 / 1024.0 / 1024.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.1} MB")
    }
}

pub(crate) fn units_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.label("Velocity / spectrum width");
    ui.horizontal_wrapped(|ui| {
        for u in VelocityUnit::ALL {
            ui.selectable_value(&mut settings.velocity_unit, u, u.label());
        }
    });
    ui.label("Temperature");
    ui.horizontal_wrapped(|ui| {
        for u in crate::settings::TempUnit::ALL {
            ui.selectable_value(&mut settings.temp_unit, u, u.label());
        }
    });
    ui.label("Radar beam height (Analysis)");
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut settings.beam_height_msl, false, "Above radar (ARL)");
        ui.selectable_value(&mut settings.beam_height_msl, true, "Sea level (MSL)");
    });
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut settings.beam_height_meters, false, "Feet");
        ui.selectable_value(&mut settings.beam_height_meters, true, "Meters");
    });
    ui.weak("Above radar is relative to the antenna, not the terrain under the beam.");
    ui.label("Time display");
    ui.horizontal_wrapped(|ui| {
        for d in TimeDisplay::ALL {
            ui.selectable_value(&mut settings.time_display, d, d.label());
        }
    });
    ui.weak("Site local uses the radar site's clock. Reflectivity stays dBZ.");
    ui.separator();
    let mut custom_tolerance = settings.alignment_tolerance_minutes.is_some();
    if ui
        .checkbox(&mut custom_tolerance, "Custom cross-source time tolerance")
        .changed()
    {
        settings.alignment_tolerance_minutes = custom_tolerance.then_some(30);
    }
    if let Some(minutes) = &mut settings.alignment_tolerance_minutes {
        ui.add(egui::Slider::new(minutes, 1..=180).text("minutes"));
    }
    ui.weak("When off, each product uses its scientifically appropriate tolerance.");
}

fn radar_products_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    use wxdata::product_dsl::{EnvironmentInput, Product, ProductDefinition};

    ui.weak(
        "Build safe radar formulas from native moments. Definitions travel with settings exports, sync, and workspaces.",
    );
    if ui.button("＋ New product").clicked() {
        settings.radar_products.push(ProductDefinition {
            version: 1,
            name: "New radar product".into(),
            description: "Describe what this product measures".into(),
            units: "score".into(),
            inputs: vec![Moment::Reflectivity],
            expression: "REF".into(),
            palette: "REF".into(),
            min: 0.0,
            max: 80.0,
            missing: -999.0,
            environment: Vec::new(),
        });
    }
    let duplicate_names: std::collections::HashSet<String> = settings
        .radar_products
        .iter()
        .filter(|candidate| {
            settings
                .radar_products
                .iter()
                .filter(|other| other.name == candidate.name)
                .count()
                > 1
        })
        .map(|definition| definition.name.clone())
        .collect();
    let mut remove = None;
    let product_count = settings.radar_products.len();
    for (index, definition) in settings.radar_products.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            let title = if definition.name.trim().is_empty() {
                "Unnamed product"
            } else {
                &definition.name
            };
            egui::CollapsingHeader::new(title)
                .default_open(index + 1 == product_count)
                .show(ui, |ui| {
                    egui::Grid::new("product_identity")
                        .num_columns(2)
                        .show(ui, |ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut definition.name);
                            ui.end_row();
                            ui.label("Description");
                            ui.text_edit_singleline(&mut definition.description);
                            ui.end_row();
                            ui.label("Units");
                            ui.text_edit_singleline(&mut definition.units);
                            ui.end_row();
                            ui.label("Palette");
                            ui.text_edit_singleline(&mut definition.palette)
                                .on_hover_text("REF, VEL, SW, ZDR, PHI, KDP, or CC");
                            ui.end_row();
                            ui.label("Display range");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut definition.min));
                                ui.label("to");
                                ui.add(egui::DragValue::new(&mut definition.max));
                            });
                            ui.end_row();
                        });
                    ui.label("Inputs");
                    ui.horizontal_wrapped(|ui| {
                        for moment in Moment::ALL {
                            let mut enabled = definition.inputs.contains(&moment);
                            if ui.checkbox(&mut enabled, moment.short_name()).changed() {
                                if enabled {
                                    definition.inputs.push(moment);
                                } else {
                                    definition.inputs.retain(|saved| *saved != moment);
                                }
                            }
                        }
                    });
                    ui.label("Environmental inputs");
                    ui.horizontal_wrapped(|ui| {
                        for (input, label) in [
                            (EnvironmentInput::FreezingLevel, "Freezing level"),
                            (EnvironmentInput::Minus10CHeight, "−10 °C height"),
                            (EnvironmentInput::Minus20CHeight, "−20 °C height"),
                        ] {
                            let mut enabled = definition.environment.contains(&input);
                            if ui.checkbox(&mut enabled, label).changed() {
                                if enabled {
                                    definition.environment.push(input);
                                } else {
                                    definition.environment.retain(|saved| *saved != input);
                                }
                            }
                        }
                    });
                    ui.label("Expression");
                    ui.add(
                        egui::TextEdit::multiline(&mut definition.expression)
                            .font(egui::TextStyle::Monospace)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if duplicate_names.contains(&definition.name) {
                        ui.colored_label(ui.visuals().error_fg_color, "Product names must be unique");
                    } else if let Err(error) = Product::compile(definition.clone()) {
                        ui.colored_label(ui.visuals().error_fg_color, error.to_string());
                    } else {
                        ui.colored_label(egui::Color32::from_rgb(60, 200, 130), "Formula valid");
                    }
                    if ui.button("Delete product").clicked() {
                        remove = Some(index);
                    }
                });
        });
    }
    if let Some(index) = remove {
        settings.radar_products.remove(index);
    }
}

/// The "Custom (XYZ URL)" basemap's template, zoom cap and attribution.
///
/// Hidden on web: the tile proxy is an exact-host allowlist, so an arbitrary host cannot be
/// fetched there at all (see `BasemapStyle::available`).
fn custom_tile_source(ui: &mut egui::Ui, settings: &mut Settings) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    ui.separator();
    ui.label("Custom tile source");
    ui.weak(
        "An XYZ template adds a \"Custom\" entry to the basemap list. Desktop and Android only.",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("URL template");
        ui.add(
            egui::TextEdit::singleline(&mut settings.custom_tile_url)
                .hint_text("https://tiles.example.com/{z}/{x}/{y}.png")
                .desired_width(ui.available_width()),
        );
    });
    if !settings.custom_tile_url.is_empty()
        && !crate::tiles::valid_xyz_template(&settings.custom_tile_url)
    {
        // Says why rather than silently dropping the entry from the list.
        ui.colored_label(
            egui::Color32::from_rgb(220, 120, 100),
            "Needs to be an https URL containing {z}, {x} and {y}.",
        );
    }
    ui.horizontal(|ui| {
        ui.label("Max zoom");
        ui.add(egui::DragValue::new(&mut settings.custom_tile_max_z).range(1..=22))
            .on_hover_text(
                "Deeper views stretch the deepest tile that loaded rather than blanking",
            );
    });
    ui.horizontal(|ui| {
        ui.label("Attribution");
        ui.add(
            egui::TextEdit::singleline(&mut settings.custom_tile_attribution)
                .hint_text("© Your data source")
                .desired_width(ui.available_width()),
        );
    });
}

fn basemaps_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Map quality");
        for (value, label) in [
            (crate::settings::MapQuality::Auto, "Auto"),
            (crate::settings::MapQuality::Performance, "Performance"),
            (crate::settings::MapQuality::Full, "Full quality"),
        ] {
            ui.selectable_value(&mut settings.map_quality, value, label);
        }
    });
    ui.small("Auto hides labels only while the map is moving, then restores them. Performance keeps simplified map geometry. Map cache: 250 MB maximum.");
    if ui.button("Clear map cache").clicked() {
        crate::platform::clear_map_cache();
    }
    ui.collapsing("Basemap providers & custom tiles", |ui| {
        ui.label("Provider API keys unlock additional raster basemap styles.");
        ui.add_space(6.0);
        key_field(ui, "Mapbox access token", &mut settings.mapbox_key);
        ui.add_space(8.0);
        key_field(ui, "MapTiler API key", &mut settings.maptiler_key);
        ui.add_space(6.0);
        ui.weak(
            "Keys are stored locally in settings.json and sent only to the provider's tile API.",
        );
        ui.add_space(12.0);
        custom_tile_source(ui, settings);
    });
}

fn integrations_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.label("Live station cards");
    ui.weak("Optional. Airport METARs need no key; these add personal weather stations.");
    ui.add_space(6.0);
    key_field(ui, "WeatherFlow Tempest token", &mut settings.tempest_token);
    ui.add_space(8.0);
    key_field(ui, "Weather Underground API key", &mut settings.wu_key);
    ui.add_space(8.0);
    key_field(ui, "Synoptic Data token", &mut settings.synoptic_token);
    ui.weak(
        "Synoptic aggregates the mesonets \u{2014} state, university and highway-department \
         networks. The stations actually inside the storm, rather than at the airport.",
    );
    ui.add_space(12.0);
    ui.separator();
    ui.label("Crowd reports");
    ui.weak(
        "Optional. A free mPING key (mping.ou.edu) adds crowd-sourced precipitation-type \
         reports \u{2014} the only source that says whether it is landing as rain or snow.",
    );
    ui.add_space(6.0);
    key_field(ui, "mPING API key", &mut settings.mping_key);
    ui.add_space(12.0);
    ui.separator();
    ui.label("Webcams");
    ui.weak(
        "Optional. The FAA's ~2,600 cameras need no key but stop at the US border; a free Windy \
         key adds their global network. Windy returns the 50 most popular cameras in view.",
    );
    ui.add_space(6.0);
    key_field(ui, "Windy API key", &mut settings.windy_key);
    ui.add_space(8.0);
    key_field(ui, "YouTube Data API key", &mut settings.youtube_key);
    ui.weak("Optional: check a selected chaser's self-published YouTube link. Without a key, links still open and live status stays unknown. Checks use your API quota; restrict this key to YouTube Data API and your app's allowed origins.");
    ui.add_space(12.0);
    ui.separator();
    ui.label("Air quality");
    ui.weak("Optional. A free key from docs.airnowapi.org turns on the AirNow AQI layer.");
    ui.add_space(6.0);
    key_field(ui, "AirNow API key", &mut settings.airnow_key);
    ui.add_space(8.0);
    ui.label("Field mill URL (JSON, kV/m)");
    ui.text_edit_singleline(&mut settings.field_mill_url)
        .on_hover_text(
            "A ground field mill publishing {\"time\": …, \"kv_per_m\": …}. Left empty, the cards \
             chart NOAA's ionospheric PPEF model in mV/m instead — a different quantity entirely.",
        );
}

/// A masked API-key entry: a label above a field that fills the row, then a Clear (✕) button, and
/// on Android a Paste button that fills the field straight from the system clipboard (typing long
/// keys on a soft keyboard is impractical, and reading the clipboard directly sidesteps IME
/// quirks). Laid out responsively so it fits any width, phone included.
pub(crate) fn key_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(label);
    ui.horizontal(|ui| {
        // Reserve space for the trailing buttons; the field takes the rest.
        let paste_w = if cfg!(target_os = "android") {
            62.0
        } else {
            0.0
        };
        let field_w = (ui.available_width() - paste_w - 34.0).max(80.0);
        ui.add(
            egui::TextEdit::singleline(value)
                .password(true)
                .desired_width(field_w),
        );
        #[cfg(target_os = "android")]
        if ui
            .button("Paste")
            .on_hover_text("Paste from clipboard")
            .clicked()
        {
            if let Some(t) = crate::platform::clipboard_text() {
                *value = t.trim().to_string();
            }
        }
        // Phosphor X, not "✕": the Android fallback face has no U+2715 and drew a tofu box.
        if !value.is_empty()
            && ui
                .small_button(egui_phosphor::regular::X)
                .on_hover_text("Clear")
                .clicked()
        {
            value.clear();
        }
    });
}

/// Sign in with Google and keep every machine's settings the same. The data goes to the hidden
/// per-app folder in the user's own Drive — there is no HookEcho account and no server.
fn sync_tab(ui: &mut egui::Ui, settings: &mut Settings, sync: &SyncView) -> Option<SyncAction> {
    let mut action = None;
    ui.label("Sign in with Google to keep your settings, saved locations, placefiles and API keys the same on every machine.");
    ui.add_space(6.0);
    if sync.signed_in {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("✓ Signed in").strong());
            if ui.button("Sign out").clicked() {
                action = Some(SyncAction::SignOut);
            }
        });
        ui.checkbox(
            &mut settings.sync_enabled,
            "Sync automatically (every 5 minutes)",
        );
        if sync.conflict {
            ui.label("Both copies have edits. Automatic sync is paused until you choose.");
            ui.add_enabled_ui(!sync.busy, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Keep this device").on_hover_text("Upload this device's latest settings, including edits made since this conflict appeared.").clicked() {
                        action = Some(SyncAction::KeepDevice);
                    }
                    if ui.button("Use Drive copy").on_hover_text("Replace shared settings with the downloaded Drive copy, including its built-in icon and sound choices.").clicked() {
                        action = Some(SyncAction::UseDrive);
                    }
                });
            });
        } else if ui.add_enabled(!sync.busy, egui::Button::new("Sync now")).clicked() {
            action = Some(SyncAction::SyncNow);
        }
        if sync.last_sync > 0 {
            let ago = (crate::share::now() - sync.last_sync).max(0);
            ui.weak(match ago {
                0..=59 => "last synced just now".to_string(),
                60..=3599 => format!("last synced {} min ago", ago / 60),
                _ => format!("last synced {} h ago", ago / 3600),
            });
        }
    } else if sync.busy {
        ui.label("Finishing sign-in…");
        if ui.button("Cancel sign-in").clicked() { action = Some(SyncAction::SignOut); }
    } else if let Some(url) = sync.login_url {
        // The browser has the user right now. Show the link anyway: on a phone (or a desktop with
        // no opener) launching it can fail, and then this is the only way through.
        ui.label("Waiting for you to finish in the browser…");
        if ui.button("Cancel sign-in").clicked() { action = Some(SyncAction::SignOut); }
        ui.horizontal(|ui| {
            if ui.button("Open sign-in page").clicked() {
                if let Err(e) = crate::platform::open_url(url) {
                    log::warn!("open_url failed: {e}");
                }
            }
            if ui.button("Copy link").clicked() {
                ui.ctx().copy_text(url.to_string());
            }
        });
    } else {
        ui.label("Your own Google OAuth client (one-time setup — see docs/sync.md):");
        key_field(ui, "Client ID", &mut settings.sync_client_id);
        ui.add_space(4.0);
        key_field(ui, "Client secret", &mut settings.sync_client_secret);
        ui.add_space(6.0);
        if ui.button("Sign in with Google").clicked() {
            action = Some(SyncAction::SignIn);
        }
    }
    if !sync.status.is_empty() {
        ui.add_space(6.0);
        ui.weak(sync.status);
    }
    ui.add_space(6.0);
    ui.weak(
        "Screen scale, device name, background alerts, custom sound files and marker image files stay local. \
         Custom palettes travel with the settings. The grant covers only this app's own Drive folder.",
    );
    action
}

fn settings_group(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(10.0)
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(title);
            ui.add_space(6.0);
            body(ui);
        });
    ui.add_space(8.0);
}

fn appearance_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    settings_group(ui, "Desktop workspace", |ui| {
        ui.checkbox(&mut settings.radar_workspace, "HookEcho layout").on_hover_text("Compact map controls, tools drawer and playback dock.");
    });
    settings_group(ui, "Make Hook Echo yours", |ui| {
        egui::Grid::new("appearance_grid")
            .num_columns(2)
            .spacing([12.0, 18.0])
            .show(ui, |ui| {
                ui.label("Theme");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("theme")
                        .selected_text(settings.theme.label())
                        .show_ui(ui, |ui| {
                            for t in Theme::ALL {
                                ui.selectable_value(&mut settings.theme, t, t.label());
                            }
                        });
                    // Live swatch: accent over the theme background, so the choice previews at a glance.
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(46.0, 18.0), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, 3.0, crate::theme::preview_bg(settings.theme));
                    p.circle_filled(rect.center(), 6.0, crate::theme::accent(settings.theme));
                });
                ui.end_row();

                ui.label("Accent color");
                ui.horizontal(|ui| {
                    let mut on = settings.accent.is_some();
                    let theme_accent = crate::theme::accent(settings.theme);
                    if ui.checkbox(&mut on, "Custom").changed() {
                        settings.accent =
                            on.then(|| [theme_accent.r(), theme_accent.g(), theme_accent.b()]);
                    }
                    if let Some(rgb) = settings.accent.as_mut() {
                        ui.color_edit_button_srgb(rgb);
                    }
                });
                ui.end_row();
            });
    });
    settings_group(ui, "Comfort & accessibility", |ui| {
        egui::Grid::new("comfort_grid")
            .num_columns(2)
            .spacing([12.0, 18.0])
            .show(ui, |ui| {
                ui.label("Density");
                ui.horizontal(|ui| {
                    for d in crate::ui::m3::Density::ALL {
                        ui.selectable_value(&mut settings.density, d, d.label());
                    }
                })
                .response
                .on_hover_text("Compact restores the denser spacing of earlier releases.");
                ui.end_row();

                ui.label("Motion");
                ui.checkbox(&mut settings.reduce_motion, "Reduce motion")
                    .on_hover_text(
                        "Panels and cards appear where they belong instead of sliding in. The app \
                     also turns this on for itself if frames get slow.",
                    );
                ui.end_row();

                ui.label("UI scale");
                // Phones start denser: 0.5 × a 4.0 density factor ≈ a desktop-density canvas.
                let lo = if cfg!(target_os = "android") {
                    0.5
                } else {
                    0.7
                };
                ui.add(egui::Slider::new(&mut settings.ui_scale, lo..=1.6).step_by(0.05));
                ui.end_row();
            });
        ui.weak("UI scale also responds to Ctrl+= / Ctrl+- / Ctrl+0.");
    });
}

fn radar_defaults(ui: &mut egui::Ui, settings: &mut Settings) {
    egui::Grid::new("radar_defaults")
        .num_columns(2)
        .spacing([12.0, 12.0])
        .show(ui, |ui| {
            ui.label("Default site");
            let mut site = settings.default_site.clone();
            if ui.text_edit_singleline(&mut site).changed() {
                settings.default_site = site.to_ascii_uppercase();
            }
            ui.end_row();

            ui.label("Station markers");
            ui.checkbox(&mut settings.show_tdwr_sites, "Show TDWR sites")
                .on_hover_text("Hides only TDWR map markers. A selected TDWR continues to display radar data and remains available in the site picker.");
            ui.end_row();

            ui.label("Poll interval (s)");
            ui.add(egui::DragValue::new(&mut settings.poll_interval_secs).range(10..=600));
            ui.end_row();
            ui.label("Effective radar check");
            ui.label(format!("{} s", settings.effective_poll_interval_secs(crate::platform::is_metered())))
                .on_hover_text("Battery saver and metered data each double volume polling. Live chunks update independently when available. Faster checks cannot make the radar scan faster.");
            ui.end_row();

            ui.label("Radar feed");
            egui::ComboBox::from_id_salt("radar_feed")
                .selected_text(match settings.radar_feed {
                    crate::settings::RadarFeed::Automatic => "Automatic",
                    crate::settings::RadarFeed::ArchiveOnly => "S3 archive polling",
                    crate::settings::RadarFeed::Iem => "Iowa State · recent volumes",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut settings.radar_feed, crate::settings::RadarFeed::Automatic, "Automatic · live chunks, S3 / Iowa State recovery");
                    ui.selectable_value(&mut settings.radar_feed, crate::settings::RadarFeed::ArchiveOnly, "S3 · archive polling only");
                    ui.selectable_value(&mut settings.radar_feed, crate::settings::RadarFeed::Iem, "Iowa State · recent Level II volumes");
                });
            ui.end_row();
        });
    if settings.radar_feed == crate::settings::RadarFeed::Automatic {
        ui.weak("After repeated failures or a scan over 10 minutes old, checks the alternate WSR-88D provider. Keeps your station and last valid scan; retries are limited to once every 5 minutes.");
    }
    if settings.radar_feed == crate::settings::RadarFeed::Iem {
        ui.weak("Iowa State supplies recent WSR-88D volumes. Older archive dates use S3. TDWR and European feeds are unchanged.");
    }
    let valid = wxdata::sites::site_by_id(&settings.default_site).is_some();
    if !valid && !settings.default_site.is_empty() {
        ui.colored_label(egui::Color32::YELLOW, "⚠ unknown site id");
    }
}

fn help_tab(ui: &mut egui::Ui, run_setup: &mut bool, run_tour: &mut bool) {
    ui.strong("Getting started");
    ui.horizontal(|ui| {
        if ui
            .button("Set up again\u{2026}")
            .on_hover_text("Pick your home radar again")
            .clicked()
        {
            *run_setup = true;
        }
        if ui
            .button("Take the tour\u{2026}")
            .on_hover_text("A 60-second walk through the app's controls")
            .clicked()
        {
            *run_tour = true;
        }
    });

    ui.add_space(8.0);
    ui.separator();
}

fn background_settings(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.checkbox(
        &mut settings.close_to_tray,
        "Keep running in background when window closes",
    )
    .on_hover_text(
        "Closing the window minimizes instead of quitting, so alert polling + push keep going",
    );

    ui.add_space(8.0);
    ui.separator();
}

fn workspaces_tab(ui: &mut egui::Ui, settings: &mut Settings) {
    if settings.workspaces.is_empty() {
        ui.weak("None yet \u{2014} arrange your panes, then run \"Save workspace\" from Ctrl+K.");
    } else {
        ui.weak("Restore one from Ctrl+K. Renaming here is what the command is called.");
    }
    let mut remove = None;
    for (i, ws) in settings.workspaces.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut ws.name)
                    .desired_width((ui.available_width() - 150.0).max(100.0)),
            );
            ui.weak(format!(
                "{} pane{}",
                ws.panes.len(),
                if ws.panes.len() == 1 { "" } else { "s" }
            ));
            if ui.button("Delete").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        settings.workspaces.remove(i);
    }

    ui.add_space(8.0);
    ui.separator();
}

fn ai_settings(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.horizontal(|ui| {
        ui.label("Anthropic key:");
        ui.add(
            egui::TextEdit::singleline(&mut settings.anthropic_key)
                .password(true)
                .hint_text("sk-ant-…")
                .desired_width(ui.available_width()),
        );
    });
    ui.weak("Optional. Storm Digest (Ctrl+K) works offline; a key lets Claude write friendlier prose. Held locally only.");
}

/// Alert-sound controls: master toggle, volume, and a per-event sound picker with previews.
/// Shared by the Settings ▸ Audio tab and the alert rules page.
pub fn sound_picker(ui: &mut egui::Ui, settings: &mut Settings) {
    use crate::settings::AlertSound;

    ui.checkbox(&mut settings.mute_alerts, "Mute all alert audio")
        .on_hover_text("Silences chimes and spoken warnings without changing the choices below");
    ui.checkbox(&mut settings.alert_sound, "Play a sound on alerts")
        .on_hover_text("Master switch for the warning / TDS / lightning alert sounds");
    ui.checkbox(&mut settings.scan_chime, "Chime on every new scan")
        .on_hover_text(
            "A tap on the shoulder when a new volume lands on the live pane you're watching",
        );
    ui.horizontal(|ui| {
        ui.label("Volume");
        ui.add(egui::Slider::new(&mut settings.alert_volume, 0.0..=1.0).step_by(0.05));
    });
    ui.add_space(4.0);

    ui.label("Warning tones play only within the watch radii you set in Places.");
    // One row per alert kind: sound combo (+ Custom… file picker) and a ▶ preview.
    type SoundRow = (&'static str, fn(&mut Settings) -> &mut AlertSound);
    let rows: [SoundRow; 7] = [
        ("New scan", |s| &mut s.scan_sound),
        ("Warning", |s| &mut s.warn_sound),
        ("Tornado / severe", |s| &mut s.storm_warn_sound),
        ("Emergency", |s| &mut s.emergency_sound),
        ("TDS", |s| &mut s.tds_sound),
        ("Rotation", |s| &mut s.rotation_sound),
        ("Lightning", |s| &mut s.lightning_sound),
    ];
    let volume = settings.alert_volume;
    egui::Grid::new("sound_grid")
        .num_columns(3)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            for (label, field) in rows {
                ui.label(label);
                let sound = field(settings);
                egui::ComboBox::from_id_salt(label)
                    .selected_text(sound.label())
                    .show_ui(ui, |ui| {
                        for b in AlertSound::BUILTINS {
                            if b == AlertSound::Eas && !matches!(label, "Warning" | "Tornado / severe" | "Emergency") {
                                continue;
                            }
                            let sel = sound.label() == b.label();
                            if ui.selectable_label(sel, b.label()).clicked() {
                                *sound = b;
                            }
                        }
                        let is_custom = matches!(sound, AlertSound::Custom(_));
                        // A custom sound is a file the mixer reopens on every alert, and a
                        // browser has no path that outlives the picker. Built-ins only there.
                        if !cfg!(target_arch = "wasm32")
                            && ui.selectable_label(is_custom, "Custom…").clicked()
                        {
                            crate::dialog::request_open(
                                crate::dialog::ImportKind::AlertSound,
                                label,
                            );
                        }
                    });
                let preview = sound.clone();
                if ui
                    .button(egui_phosphor::regular::PLAY)
                    .on_hover_text("Preview")
                    .clicked()
                {
                    crate::audio::play(&preview, volume);
                }
                ui.end_row();
            }
        });
}

/// Presentation only: map visibility, interruption rules and delivery remain independent.
fn alerts_tab(ui: &mut egui::Ui, settings: &mut Settings, filters: &mut crate::app::OverlayFilters, tab: AlertTab) -> bool {
    match tab {
        AlertTab::Map => alert_map_settings(ui, settings, filters),
        AlertTab::Notify => { alert_notification_settings(ui, settings); false }
        AlertTab::Delivery => { alert_delivery_settings(ui, settings); false }
    }
}

fn alert_map_settings(ui: &mut egui::Ui, settings: &mut Settings, filters: &mut crate::app::OverlayFilters) -> bool {
    let mut changed = false;
    settings_group(ui, "On your radar", |ui| {
        ui.weak("Map visibility is separate from dock distance and notification rules.");
        changed |= super::style::toggle(ui, &mut filters.show_alerts, "Official alert areas").changed();
        ui.small("Warnings, watches, advisories and statements");
        changed |= super::style::toggle(ui, &mut filters.show_watches, "SPC watch boxes").changed();
        super::style::toggle(ui, &mut settings.show_warning_summary, "Floating warning summary")
            .on_hover_text("Show the warning summary above the bottom-right radar controls");
        ui.small("Optional summary card. Map alerts and notifications keep their own settings.");
        ui.collapsing("Filter alert areas by hazard", |ui| {
            for category in wxdata::alerts::Category::ALL {
                changed |= super::style::toggle(ui, &mut filters.alert_cats[category.index()], category.label()).changed();
            }
        });
    });
    ui.collapsing("Optional alert types", |ui| {
        ui.weak("Off by default. Turn on a type to load it on your radar.");
        for event in wxdata::alerts::OPTIONAL_EVENTS {
            let mut enabled = settings.optional_alert_events.iter().any(|value| value == event);
            if super::style::toggle(ui, &mut enabled, event).changed() {
                settings.optional_alert_events.retain(|value| value != event);
                if enabled { settings.optional_alert_events.push(event.to_owned()); }
                changed = true;
            }
        }
    });
    ui.collapsing("Priority dock · category & distance", |ui| {
        super::priority::dock_controls(ui, &mut settings.priority_rules);
    });
    ui.collapsing("Storm tracks · estimated projections", |ui| {
        super::style::toggle(ui, &mut filters.show_tracks, "Show storm tracks");
        super::priority::track_controls(ui, &mut settings.priority_rules);
        if ui.button("Reset dock & track defaults").clicked() {
            settings.priority_rules = Default::default();
        }
    });
    changed
}

fn alert_notification_settings(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.weak("Choose what interrupts you. Map alerts remain independent.");
    egui::ComboBox::from_label("Notify me for")
        .selected_text(["Every warning", "Considerable and up", "Escalated only"][usize::from(settings.alert_min_escalation.min(2))])
        .show_ui(ui, |ui| {
            for (tier, label) in [(0, "Every warning"), (1, "Considerable and up"), (2, "Escalated only")] {
                ui.selectable_value(&mut settings.alert_min_escalation, tier, label);
            }
        });
    ui.weak("Quieter warnings still banner and still show in the alert list.");
    super::style::toggle(ui, &mut settings.alert_sound, "Alert sounds");
    if settings.mute_alerts {
        ui.horizontal_wrapped(|ui| {
            ui.weak("All alert audio is currently muted.");
            if ui.button("Unmute audio").clicked() { settings.mute_alerts = false; }
        });
    }
    #[cfg(target_os = "android")]
    {
        let response = super::style::toggle(ui, &mut settings.android_vibration_only, "Vibration-only warnings");
        if response.changed() && settings.android_vibration_only {
            crate::speech::stop();
            crate::platform::request_tactile_alert_permission();
        }
        ui.weak("Uses vibration and Android warning text in place of automatic warning sounds and speech. Requires Android notification permission. Enable Background alerts for delivery with HookEcho closed.");
        for (escalation, label, pattern) in [
            (false, "New warning", "Two short pulses by default"),
            (true, "Escalation", "Three longer pulses by default"),
        ] {
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("Preview {label}")).on_hover_text(pattern).clicked() {
                    crate::platform::preview_tactile_warning(escalation);
                }
                if ui.button(format!("{label} channel settings")).clicked() {
                    crate::platform::open_tactile_warning_settings(escalation);
                }
            });
        }
    }
    ui.add_enabled_ui(!cfg!(target_os = "android"), |ui| {
        let r = super::style::toggle(ui, &mut settings.desktop_notify, "Desktop notifications")
            .on_hover_text(
                "Use the system notification centre, so an alert arrives with the window \
                 behind something else",
            );
        // Turning it on is the moment to ask, and the only one — a browser that is asked at load,
        // or when a warning fires, gets a permission dialog nobody was expecting. No-op natively.
        if r.changed() && settings.desktop_notify {
            crate::notify::ask_permission();
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut settings.quiet_hours, "Quiet hours");
        if settings.quiet_hours {
            ui.add(egui::DragValue::new(&mut settings.quiet_start_hour).range(0..=23));
            ui.label("to");
            ui.add(egui::DragValue::new(&mut settings.quiet_end_hour).range(0..=23));
            ui.weak("local");
        }
    });
    ui.weak(
        "Quiet hours pause ordinary sounds and pushes. Tornado Emergency, PDS and destructive warnings still come through.",
    );
    ui.collapsing("Group repeated notifications", |ui| {
    ui.horizontal_wrapped(|ui| {
        ui.label("Roll up after");
        ui.add(
            egui::DragValue::new(&mut settings.alert_rollup_threshold)
                .range(0..=50)
                .suffix(" alerts"),
        );
        ui.label("within");
        ui.add(
            egui::DragValue::new(&mut settings.alert_rollup_window_min)
                .range(1..=120)
                .suffix(" min"),
        );
    });
    ui.weak(
        "Group ordinary pushes into a summary after this limit. Set 0 to disable grouping; escalated warnings are always sent individually.",
    );

    });
    ui.collapsing("Sounds & volume", |ui| sound_picker(ui, settings));
    ui.collapsing("Spoken warnings", |ui| {
    if ui.button("Stop speech").clicked() {
        crate::speech::stop_voice();
    }
    ui.small("Reads warnings within 30 miles of Home. Muting alerts also mutes speech.");
    #[cfg(target_arch = "wasm32")]
    {
        ui.small("Browser voices require activation each session. Speech is not available when this page is closed.");
        if ui.button("Enable spoken alerts").clicked() {
            settings.speak_warnings = true;
            crate::speech::enable();
            speak_test(settings);
        }
    }
    ui.checkbox(&mut settings.speak_warnings, "Read new warnings aloud")
        .on_hover_text(
            "The tone first, then the words: which counties, the towns in the path, where it sits \
             from your saved place, and what to do \u{2014} for when your eyes are on the road",
        );
    let speech_status = crate::speech::status();
    if !speech_status.is_empty() {
        ui.colored_label(egui::Color32::from_rgb(240, 190, 90), &speech_status);
    }
    #[cfg(target_arch = "wasm32")]
    if speech_status.starts_with("Amy unavailable") && ui.button("Retry Amy").clicked() {
        crate::speech::retry();
    }
    #[cfg(not(target_arch = "wasm32"))]
    ui.weak("Bundled Piper Amy is the default. A custom Piper path below overrides it.");
    #[cfg(target_arch = "wasm32")]
    ui.weak("Piper Amy prepares locally after the map starts; speech stays off if it cannot load.");
    // Hearing it once beats reading three settings and waiting for weather to find out that the
    // engine was never installed.
    if ui
        .button("\u{1f50a} Speak a test warning")
        .on_hover_text("Plays the emergency tone and reads a made-up tornado warning")
        .clicked()
    {
        speak_test(settings);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !cfg!(target_os = "android") {
        piper_row(ui, settings);
    }

    });
}

fn alert_delivery_settings(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.weak("Connect only the destinations you use.");
    ui.checkbox(&mut settings.alert_follow_gps, "Alert where I am, too")
        .on_hover_text(
            "While a GPS fix is coming in, your own position joins the saved locations the \
             lightning and rotation alerts watch. Nothing is saved or shared.",
        );
    ui.collapsing("Push notifications (ntfy.sh)", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Topic:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.ntfy_topic).hint_text("your-secret-topic"),
            );
        });
        ui.weak(
            "When a warning covers a saved location marker, a push is sent to ntfy.sh/<topic>.",
        );
        ui.weak(
            "Subscribe to the same topic in the ntfy app on your phone. Leave blank to disable.",
        );
        ui.add_enabled_ui(!cfg!(target_os = "android"), |ui| {
            ui.checkbox(&mut settings.ntfy_snapshot, "Attach a picture of the radar")
                .on_hover_text(
                    "Pushes the view you're looking at alongside the warning. Desktop only — the \
                 phone's background alert service has nothing to render from.",
                );
        });
    });
    ui.collapsing("Chat webhooks", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Discord:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.discord_webhook)
                    .hint_text("https://discord.com/api/webhooks/…"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Slack:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.slack_webhook)
                    .hint_text("https://hooks.slack.com/services/…"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Matrix server:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.matrix_homeserver)
                    .hint_text("https://matrix.org"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Matrix room:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.matrix_room).hint_text("!room:matrix.org"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Matrix token:");
            ui.add(
                egui::TextEdit::singleline(&mut settings.matrix_token)
                    .password(true)
                    .hint_text("access token"),
            );
        });
        ui.weak("Every alert that goes to ntfy also posts here. Blank fields are off.");
        ui.weak("These URLs and the token are secrets — they stay in your settings file.");
    });
    // Android uses its foreground service; browsers have no TCP socket.
    if !cfg!(any(target_os = "android", target_arch = "wasm32")) {
        ui.collapsing("MQTT / Home Assistant", |ui| {
            ui.add_space(8.0);
            ui.separator();
            ui.strong("MQTT");
            ui.horizontal_wrapped(|ui| {
                ui.label("Broker:");
                ui.add(
                    egui::TextEdit::singleline(&mut settings.mqtt_host)
                        .desired_width(160.0)
                        .hint_text("mqtt.lan"),
                );
                ui.add(egui::DragValue::new(&mut settings.mqtt_port).range(1..=65535));
                if ui.checkbox(&mut settings.mqtt_tls, "TLS").changed() {
                    match (settings.mqtt_tls, settings.mqtt_port) {
                        (true, 1883) => settings.mqtt_port = 8883,
                        (false, 8883) => settings.mqtt_port = 1883,
                        _ => {}
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("User:");
                ui.add(
                    egui::TextEdit::singleline(&mut settings.mqtt_user)
                        .desired_width(110.0)
                        .hint_text("optional"),
                );
                ui.label("Password:");
                ui.add(
                    egui::TextEdit::singleline(&mut settings.mqtt_pass)
                        .desired_width(110.0)
                        .password(true),
                );
            });
            ui.horizontal_wrapped(|ui| {
                #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
                if !settings.mqtt_tls && !settings.mqtt_user.trim().is_empty()
                    && !crate::mqtt::transport::plaintext_credentials_allowed(settings.mqtt_host.trim())
                {
                    ui.colored_label(ui.visuals().warn_fg_color,
                        "MQTT disabled. Enable TLS or use a numeric loopback address for credentials.");
                }
                ui.label("Topic prefix:");
                ui.add(
                    egui::TextEdit::singleline(&mut settings.mqtt_prefix).hint_text("home/weather"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut settings.mqtt_discovery, "Home Assistant discovery")
                .on_hover_text(
                    "Publish retained config topics so Home Assistant creates the device itself, \
                     with a mute switch that publishes back to <prefix>/cmd/mute. Leave off if \
                     this broker has no Home Assistant on it.",
                );
            });
            ui.checkbox(&mut settings.mqtt_local_warnings, "Publish local warning state")
                .on_hover_text(
                    "Publish the Home marker name and verified active tornado and severe \
                     thunderstorm warnings to the broker as retained state. Takes effect on restart.",
                );
            ui.horizontal_wrapped(|ui| {
                ui.label("Strikes topic:");
                ui.add(
                    egui::TextEdit::singleline(&mut settings.strikes_topic)
                        .hint_text("blitzortung/1.1/#"),
                )
                .on_hover_text(
                    "Subscribe to lightning strikes someone else is already publishing to this \
                 broker \u{2014} a Home Assistant Blitzortung integration, or the relay in \
                 scripts/strikes-relay. Empty is off. HookEcho never connects to a strike \
                 network itself.",
                );
            });
            ui.weak(
                "Publishes <prefix>/status and <prefix>/nearest every five minutes, and \
             <prefix>/alerts as warnings arrive. Takes effect on restart.",
            );
        });
    }
    ui.collapsing("Battery", |ui| {
        if ui
            .checkbox(
                &mut settings.battery_saver,
                "Battery saver — check less often",
            )
            .on_hover_text(
                "Slows every cadence the app controls: the screen redraws four times a second \
             instead of ten, volumes are polled half as often, and on Android the background \
             alert poll drops from every 5 minutes to every 15. Warnings still arrive, later.",
            )
            .changed()
        {
            crate::platform::set_battery_saver(settings.battery_saver);
        }

        if cfg!(target_os = "android") {
            ui.add_space(8.0);
            ui.separator();
            ui.strong("Background alerts");
            if ui
            .checkbox(
                &mut settings.background_alerts,
                "Watch my saved locations while the app is closed",
            )
            .on_hover_text(
                "Runs a small service that checks api.weather.gov for your marker locations and \
                 posts a notification. Tapping it flies the map to that location. Costs a \
                 permanent notification and some battery.",
            )
            .changed()
        {
            crate::platform::set_background_alerts(settings.background_alerts);
        }
            alert_health(ui);
        }
    });
    ui.collapsing("Weather radio relays", |ui| {
        ui.weak(
        "NOAA broadcasts NWR on VHF and streams nothing itself, so these are listener-run relays \
         — find the MP3 URL for your county and paste it here. Play them from the drawer.",
    );
        let mut remove = None;
        for (i, s) in settings.nwr_streams.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut s.name)
                        .hint_text("KEC55 Norman")
                        .desired_width(130.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut s.url)
                        .hint_text("https://…/stream.mp3")
                        .desired_width(220.0),
                );
                if ui.button("✖").on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            settings.nwr_streams.remove(i);
        }
        if ui.button("Add relay").clicked() {
            settings.nwr_streams.push(crate::settings::NwrStream {
                name: String::new(),
                url: String::new(),
            });
        }
    });
    ui.collapsing("Proximity alarms", |ui| {
    ui.checkbox(
        &mut settings.rain_alerts,
        "Rain heading for a saved location",
    )
    .on_hover_text(
        "Watches upwind of your saved places and your chase position, and says roughly how \
             many minutes out the rain is",
    );
    ui.checkbox(&mut settings.lightning_alarm, "Lightning within ~15 km of a saved location")
        .on_hover_text("Chime + push when CG lightning strikes near a marker. Requires the Lightning layer (National) to be on.");
    });
}

/// Speak a warning that never happened, through the whole chain the real ones use.
///
/// Deliberately the escalated path: the emergency tone and a catastrophic tornado warning, which
/// is the one worth knowing works. The home marker's name is borrowed so the relation clause
/// sounds like it will on the night.
pub(crate) fn speak_test(settings: &Settings) {
    crate::speech::enable();
    let home = settings
        .markers
        .iter()
        .find(|m| m.home)
        .or_else(|| settings.markers.first())
        .map(|m| m.name.as_str())
        .unwrap_or("Home");
    crate::speech::set_volume(settings.alert_volume);
    // Imperial, because the demo is an Oklahoma tornado warning. Real ones follow the pane's
    // radar network, which Settings has no pane to ask.
    let script = wxdata::spoken::warning_script(
        &wxdata::spoken::demo_alert(),
        &wxdata::spoken::relation(home, 19.3, Some(45.0), false),
        "7 15 PM",
    );
    let tone = settings
        .alert_sound
        .then(|| (settings.emergency_sound.non_warning().clone(), settings.alert_volume));
    crate::speech::announce(crate::speech::Priority::Emergency, tone, vec![script]);
}

/// Piper: the local neural voice, and the one download this app ever offers.
///
/// Native release packages include Amy. These fields remain for existing custom Piper voices;
/// choosing one overrides the bundle without changing saved installations.
#[cfg(not(target_arch = "wasm32"))]
fn piper_row(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.add_space(4.0);
    let mut edited = false;
    ui.horizontal(|ui| {
        ui.label("Piper binary:");
        edited |= ui
            .add(
                egui::TextEdit::singleline(&mut settings.piper_path)
                    .hint_text("blank = find `piper` on PATH"),
            )
            .changed();
    });
    ui.horizontal(|ui| {
        ui.label("Voice model:");
        edited |= ui
            .add(
                egui::TextEdit::singleline(&mut settings.piper_voice)
                    .hint_text("path to a .onnx voice"),
            )
            .changed();
    });
    if edited {
        crate::speech::set_piper(&settings.piper_path, &settings.piper_voice);
    }
    // Only once a voice is chosen: until then Piper is off on purpose and there is nothing wrong.
    // Android's Piper bridge has no desktop binary to diagnose — and the runtime
    // `if !cfg!(android)` at the call site still compiles this body, so the gate stays here.
    #[cfg(not(target_os = "android"))]
    if !settings.piper_voice.is_empty() {
        if let Some(problem) = crate::speech::piper_problem() {
            ui.colored_label(ui.visuals().warn_fg_color, problem);
        }
    }
    // The picker downloads; the field above is what actually gets spoken with. Picking a voice
    // that is already on disk switches to it without touching the network.
    ui.horizontal(|ui| {
        let status = crate::speech::voice_status();
        let mut want = settings.piper_download_voice.clone();
        if want.is_empty() {
            want = crate::speech::DEFAULT_VOICE.to_string();
        }
        egui::ComboBox::from_id_salt("piper-voice-pick")
            .selected_text(&want)
            .show_ui(ui, |ui| {
                for id in crate::speech::VOICES {
                    if ui.selectable_label(want == *id, *id).clicked() {
                        settings.piper_download_voice = (*id).to_string();
                    }
                }
            });
        let on_disk = crate::speech::voice_path(&want).filter(|p| p.exists());
        match on_disk {
            Some(p) if settings.piper_voice != p.to_string_lossy() => {
                if ui.button("Use this voice").clicked() {
                    settings.piper_voice = p.to_string_lossy().into_owned();
                    crate::speech::set_piper(&settings.piper_path, &settings.piper_voice);
                }
            }
            Some(_) => {
                ui.weak("in use");
            }
            None => {
                if !status.busy && ui.button("Download").clicked() {
                    crate::speech::request_voice_download(&want);
                }
            }
        }
        if !status.text.is_empty() {
            ui.weak(&status.text);
        }
    });
    // A finished download is only useful once something points at it, and the user asking for a
    // voice is the whole configuration step — so adopt it as soon as it lands.
    if settings.piper_voice.is_empty() {
        let want = if settings.piper_download_voice.is_empty() {
            crate::speech::DEFAULT_VOICE.to_string()
        } else {
            settings.piper_download_voice.clone()
        };
        if let Some(p) = crate::speech::voice_path(&want).filter(|p| p.exists()) {
            settings.piper_voice = p.to_string_lossy().into_owned();
            crate::speech::set_piper(&settings.piper_path, &settings.piper_voice);
        }
    }
    ui.checkbox(
        &mut settings.speak_position,
        "Speak the nearest storm's bearing while chasing",
    );
}

/// Delivery health for the Android alert stack: what the OS is currently letting us do, and the
/// two prompts that change it.
///
/// Worth its own panel because every honest answer to "why didn't I get that warning" is here,
/// and none of it is visible anywhere else on the phone. The Samsung line is not an excuse — it
/// is the truth, and a user who knows to check One UI's app-sleep list is better off than one
/// who thinks the app is broken.
fn alert_health(ui: &mut egui::Ui) {
    let Some(h) = crate::platform::alert_health() else {
        return;
    };
    let ago = |d: Option<std::time::Duration>| match d {
        Some(d) if d.as_secs() < 90 => format!("{} s", d.as_secs()),
        Some(d) => format!("{} min", d.as_secs() / 60),
        None => "never".to_string(),
    };
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Last check:");
        ui.strong(ago(h.since_poll));
        ui.label("· next in");
        ui.strong(match h.until_next {
            Some(d) => format!("{} min", d.as_secs() / 60),
            None => "not scheduled".to_string(),
        });
    });
    if !h.exact {
        ui.horizontal(|ui| {
            ui.colored_label(
                egui::Color32::from_rgb(230, 160, 60),
                "\u{26a0} Inexact alarms",
            );
            if ui.button("Allow exact alarms").clicked() {
                crate::platform::request_exact_alarms();
            }
        });
        ui.weak("Without this, checks arrive on Android's own schedule — minutes late, or later.");
    }
    if !h.exempt {
        ui.horizontal(|ui| {
            ui.colored_label(
                egui::Color32::from_rgb(230, 160, 60),
                "\u{26a0} Battery optimised",
            );
            if ui.button("Exempt from battery optimisation").clicked() {
                crate::platform::request_battery_exemption();
            }
        });
        ui.weak("This is the one that decides whether overnight warnings arrive.");
    }
    if h.exact && h.exempt {
        ui.weak(
            "Exact alarms and battery exemption are both granted. Samsung's One UI can still put \
             the app to sleep on its own — that switch lives in Settings \u{2192} Battery \u{2192} \
             Background usage limits, and is outside what any app can set for you.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_tabs_preserve_preferences_and_map_visibility() {
        for width in [320.0, 720.0] {
            for (tab, _) in AlertTab::ALL {
                let ctx = egui::Context::default();
                let mut settings = Settings { alert_min_escalation: 2, ..Default::default() };
                let before = serde_json::to_value(&settings).unwrap();
                let mut filters = crate::app::OverlayFilters::default();
                for _ in 0..3 {
                    let _ = ctx.run_ui(Default::default(), |ui| {
                        ui.set_width(width);
                        let mut selected = tab;
                        alert_navigation(ui, &mut selected);
                        assert!(selected == tab);
                        assert!(!alerts_tab(ui, &mut settings, &mut filters, tab));
                        assert!(ui.min_rect().width() <= width + 1.0, "alert page overflow: {:?}", ui.min_rect());
                    });
                }
                assert_eq!(serde_json::to_value(&settings).unwrap(), before);
                assert!(filters.show_alerts && filters.show_watches && filters.show_tracks);
                assert_eq!(filters.alert_cats, [true; 6]);
            }
        }
    }

    #[test]
    fn home_cards_fit_compact_and_desktop_widths() {
        assert!(SettingsWindow::default().tab == Tab::Home);
        for width in [300.0, 480.0, 720.0] {
            let ctx = egui::Context::default();
            for _ in 0..3 {
                let _ = ctx.run_ui(Default::default(), |ui| {
                    ui.set_width(width);
                    assert!(settings_home(ui, Theme::Dark).is_none());
                    assert!(ui.min_rect().width() <= width + 1.0);
                });
            }
        }
    }

    #[test]
    fn focused_pages_fit_a_phone_without_changing_preferences() {
        for page in [appearance_tab, units_tab, radar_defaults, basemaps_tab] {
            let ctx = egui::Context::default();
            let mut settings = Settings::default();
            let before = serde_json::to_value(&settings).unwrap();
            for _ in 0..3 {
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_width(320.0);
                    page(ui, &mut settings);
                    assert!(ui.min_rect().width() <= 321.0, "page overflow: {:?}", ui.min_rect());
                });
            }
            assert_eq!(serde_json::to_value(&settings).unwrap(), before);
        }
    }
}
