//! The scrubber pill: the transport, the clock, and a drawn time track, floating over the map's
//! bottom edge.
//!
//! The track is drawn rather than being an `egui::Slider` because it carries more than a value:
//! volume ticks, hour labels, the forecast tail and the live loop window all have to read off the
//! same axis.

use super::*;
use crate::app::warning_timeline::{self, Marker};
use crate::ui::a11y::Named as _;

impl HookEchoApp {
    pub(crate) fn timeline_frame_statuses(&self) -> Vec<crate::timeline::FrameStatus> {
        use crate::timeline::FrameStatus as State;
        let view = &self.views[self.active];
        let downloads = book(&self.prefetching);
        view.timeline
            .frames
            .iter()
            .map(|frame| {
                let name = frame.name();
                if view.has_decoded_frame(name) || self.scan_cache.contains(&name.to_owned()) {
                    State::Ready
                } else if view.timeline.current().is_none_or(|current| current.name() != name)
                    && view.frame_history.iter().any(|(previous, state)|
                        previous == name && *state == State::Skipped)
                {
                    // Retrying in the background does not undo the skip the user just saw.
                    State::Skipped
                } else if view.frame_request.pending_name() == Some(name) {
                    if view.load_phase == Some(level2::LoadPhase::Decoding) {
                        State::Decoding
                    } else {
                        State::Downloading
                    }
                } else if downloads
                    .get(name)
                    .is_some_and(|job| job.started.elapsed() < VOLUME_TIMEOUT)
                {
                    State::Downloading
                } else {
                    view.frame_history
                        .iter()
                        .find(|(previous, _)| previous == name)
                        .map_or(State::Unloaded, |(_, state)| *state)
                }
            })
            .collect()
    }

    pub(crate) fn scrubber(&mut self, ctx: &egui::Context) {
        crate::prof_scope!("scrubber");
        self.sync_animation_speed(ctx);
        if self.worldwide_view() { self.worldwide_transport(ctx); return; }
        let view = &self.views[self.active];
        if view.basemap.ndfd_layer().is_some() && !view.show_radar && view.fields_on.is_empty() {
            ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::new("corner_scrubber_rect")));
            return;
        }
        if self.settings.radar_workspace && !compact(ctx) {
            self.zeta_transport(ctx);
            return;
        }
        use egui_phosphor::regular as ph;
        #[cfg(target_os = "android")]
        if !self.analyst_open {
            self.signal_scrubber(ctx);
            return;
        }
        let frame_statuses = self.timeline_frame_statuses();
        let warning_markers = self.warning_timeline_markers();
        let mut warning_selection = None;
        let before_transport = (
            self.views[self.active].timeline.playhead,
            self.views[self.active].timeline.playing,
            self.views[self.active].timeline.following,
        );
        let next_velocity_cut = self.next_velocity_cut_hint(self.active, ctx);
        let accent = egui::Color32::WHITE;
        let tz = self.active_tz();
        let loaded_time = self.views[self.active].presented_time();
        let current_clock = crate::timefmt::fmt_clock(Utc::now(), tz, false);
        let product_unavailable = self.views[self.active].product_unavailable();
        let archive_notice = self.views[self.active].tdwr_archive_notice();
        let preparing = self.views[self.active].volume.is_some()
            && (self.views[self.active].displayed_time() != loaded_time
                || self.views[self.active].volume.as_ref().is_some_and(Volume::display_pending));
        let fresh = loaded_time.is_some_and(|time| (Utc::now() - time).num_seconds() < 900);
        // Site and data age used to live in the docked status bar; the clock belongs with the clock.
        let site = self.views[self.active]
            .site
            .clone()
            .unwrap_or_else(|| "no site".to_string());
        let age = loaded_time.map(|time| {
            let secs = (Utc::now() - time)
                .num_seconds()
                .max(0);
            format!(
                "{} · {} {} ago",
                self.views[self.active].radar_source_label(),
                "Displayed scan",
                humanize(secs)
            )
        });
        let feed_notice = self.views[self.active].feed_recovery.notice.clone().unwrap_or_default();
        let retained_station = self.views[self.active].retained_station.clone();
        let station_failed = self.views[self.active].error.is_some();
        let loading = self.views[self.active].loading;
        let requested_time = self.views[self.active].timeline.selected_time();
        let buffering = self.views[self.active].buffering;
        let skipped_recently = self.views[self.active]
            .last_skipped_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5));
        let load_label = match self.views[self.active].load_phase {
            Some(level2::LoadPhase::Downloading) => "Downloading radar…",
            Some(level2::LoadPhase::Decoding) => "Decoding radar…",
            None => "Loading radar…",
        };
        // Which mechanism is actually feeding the pane: the sweep-by-sweep chunk stream, or the
        // interval poller it falls back to when the stream can't run.
        let streaming = self
            .live_stream
            .as_ref()
            .is_some_and(|(v, _, _)| *v == self.active);
        // NEXRAD and TDWR have timestamped archives. DWD's empty timeline is live-only; an empty
        // NEXRAD/TDWR listing can instead indicate that no archive volumes were found.
        let archived = self.views[self.active]
            .site
            .as_deref()
            .is_some_and(|site| wxdata::sites::is_nexrad(site) || wxdata::tdwr::is_tdwr(site));
        let mut go_head = false;
        let mut history_popup_id = None;
        // Offline chase packs are a browser-only idea: on desktop the volumes are already on disk.
        #[cfg(target_arch = "wasm32")]
        let mut save_pack = false;
        #[cfg(target_arch = "wasm32")]
        let mut load_pack = None;
        // Soonest rain arrival and the DVR buffer depth ride the pill: both are about time, and
        // both used to sit in an always-on chip in the opposite corner.
        let rain = self
            .rain_eta
            .iter()
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(name, min)| format!("\u{1f327} {name} ~{min:.0} min"));
        let dvr = self.dvr_depth();
        // Edited through a local so the pill closure keeps its single `&mut self.views` borrow.
        let mut loop_frames = self.settings.live_loop_frames;
        let mut loop_minutes = self.settings.live_loop_minutes;
        #[cfg(target_arch = "wasm32")]
        let mut radar_memory_mib = self.settings.web_radar_memory_mib;
        let max_loop = self.live_loop_limit(self.active);
        let narrow = super::overlay::compact(ctx);
        let phone_landscape = narrow && self.chrome_rect.width() > self.chrome_rect.height();
        let corner = !narrow && !self.analyst_open;
        let compact_live = narrow || corner;
        // Where the scrubber lands, for the tour's spotlight (same reason: no `self` in there).
        let mut scrub_rect = None;
        // Wide enough for the track to be worth scrubbing, never so wide it spans a 4K map — and
        // never wider than the screen, which on a phone the 420 pt floor would otherwise be.
        let width = if corner {
            super::clearview::CORNER_WIDTH - 22.0
        } else if phone_landscape {
            (self.chrome_rect.width() * 0.5 - 20.0).max(220.0)
        } else {
            (self.chrome_rect.width() - 160.0)
                .clamp(420.0, if narrow { 420.0 } else { 520.0 })
                .min(self.chrome_rect.width() - 16.0)
        };
        // The phone's pill drops the two extras: the readouts fit a desktop row, not a 400 pt one,
        // and rain arrival has its own chip lane.
        let (dvr, rain) = if narrow { (0, None) } else { (dvr, rain) };
        let live_window = self.views[self.active].timeline.live_window;
        let was_cut_playback = self.views[self.active].timeline.cut_playback;
        let area = egui::Area::new(egui::Id::new("scrubber"))
            .constrain_to(self.chrome_rect)
            .anchor(
                if corner { egui::Align2::RIGHT_BOTTOM } else if phone_landscape { egui::Align2::LEFT_BOTTOM } else { egui::Align2::CENTER_BOTTOM },
                egui::vec2(if corner { -super::clearview::CORNER_RIGHT } else if phone_landscape { 10.0 } else { 0.0 }, if narrow && self.settings.radar_workspace && (Self::station_inspector_open(ctx) || self.map_margin_open()) { -6.0 } else if cfg!(target_os = "android") && narrow && !self.analyst_open { -80.0 } else if narrow { -84.0 } else { -super::clearview::CORNER_BOTTOM }),
            )
            .show(ctx, |ui| {
                crate::ui::style::glass(ui, 255)
                    .fill(egui::Color32::from_rgb(32, 78, 153))
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(154, 191, 255)))
                    .inner_margin(egui::Margin::symmetric(
                        if compact_live { 10 } else { 12 },
                        if compact_live { 4 } else { 6 },
                    ))
                    .show(ui, |ui| {
                ui.set_width(width);
                if cfg!(target_os = "android") && narrow && !self.analyst_open {
                    ui.label(egui::RichText::new("RADAR PLAYBACK").size(10.0).strong().color(egui::Color32::from_rgb(166, 217, 252)));
                }
                if compact_live {
                    ui.spacing_mut().item_spacing = egui::vec2(if corner { 3.0 } else { 4.0 }, 0.0);
                }
                let t = &mut self.views[self.active].timeline;
                if t.slot_count() > 0 {
                    scrub_rect = Some(track(ui, t, tz, accent, (live_window, compact_live), &frame_statuses,
                        (&warning_markers, &mut warning_selection)));
                }
                if loaded_time.is_some() {
                    ui.weak(format!("Now {current_clock}"));
                }
                if let Some(span) = ready_loop_span(t, &frame_statuses, loop_minutes) {
                    ui.weak(span);
                }
                if !narrow { ui.add_space(2.0); }
                let row = ui.horizontal(|ui| {
                    // The phone says the site in its search pill; a second copy here is 60 pt of
                    // a 400 pt row spent saying it twice, and the clock loses that argument.
                    if !narrow {
                        ui.label(
                            egui::RichText::new(&site)
                                .size(if corner { 11.0 } else { crate::ui::style::FONT_BASE })
                                .strong()
                                .color(egui::Color32::WHITE),
                        );
                    }
                    let btn = |ui: &mut egui::Ui, glyph: &str, on: bool, name: &str| {
                        let primary = name == "Play" || name == "Pause";
                        let fg = if primary {
                            egui::Color32::from_rgb(23, 62, 123)
                        } else {
                            accent
                        };
                        ui.add(
                            egui::Button::new(egui::RichText::new(glyph).size(if primary && !compact_live { 20.0 } else { 16.0 }).color(fg))
                                .min_size(egui::vec2(
                                    if corner { if primary { 28.0 } else { 24.0 } } else if narrow { 28.0 } else if primary { 36.0 } else { 32.0 },
                                    if corner { if primary { 28.0 } else { 24.0 } } else if narrow { 28.0 } else if primary { 36.0 } else { 32.0 },
                                ))
                                .fill(if primary { accent } else { egui::Color32::TRANSPARENT })
                                .corner_radius(24.0)
                                .stroke(if primary { egui::Stroke::new(1.0, accent) } else { egui::Stroke::NONE }),
                        )
                        .named_toggle(name, on)
                        .clicked()
                    };
                    if btn(ui, ph::SKIP_BACK, false, "Previous frame") {
                        t.step_cut(-1);
                    }
                    let playing = t.playing;
                    if btn(
                        ui,
                        if playing { ph::PAUSE } else { ph::PLAY },
                        playing,
                        if playing { "Pause" } else { "Play" },
                    ) {
                        t.toggle_play();
                    }
                    if btn(ui, ph::SKIP_FORWARD, false, "Next frame") {
                        t.step_cut(1);
                    }
                    let clock_size = egui::vec2(if corner { 90.0 } else if narrow { 100.0 } else { (ui.available_width() - 175.0).max(125.0) }, if compact_live { 28.0 } else { 38.0 });
                    ui.allocate_ui_with_layout(
                        clock_size,
                        egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Center),
                        |ui| {
                    ui.set_min_size(clock_size);
                    ui.set_max_width(clock_size.x);
                    // The clock and status readouts share the broadcast row beneath the track.
                    let observed = t.frames.len();
                    if observed == 0 {
                        ui.label(egui::RichText::new(if t.listing {
                            "listing volumes\u{2026}"
                        } else if archived {
                            "(no volumes)"
                        } else {
                            "live only"
                        }).color(egui::Color32::from_rgb(217, 231, 255)));
                    } else {
                        let readout = match t.forecast_hour() {
                            Some(h) => format!("F+{h}h"),
                            // The transport, the badge, the clock and the age share one row, and
                            // on a phone that leaves the clock about a hundred points —
                            // "5:10:35 PM CDT" ran off the edge and under the age readout. When
                            // the room is not there the seconds and the zone go first: a phone's
                            // zone is the one it is standing in.
                            None => loaded_time
                                .map(|d| match tz {
                                    Some(tz) if compact_live || ui.available_width() < 190.0 => {
                                        d.with_timezone(&tz).format("%-I:%M %p").to_string()
                                    }
                                    _ => crate::timefmt::fmt_clock(d, tz, t.cut_playback),
                                })
                                .unwrap_or_default(),
                        };
                        ui.add_sized(clock_size, egui::Label::new(
                            egui::RichText::new(readout)
                                .size(if corner { 18.0 } else if narrow { 15.0 } else { 22.0 })
                                .strong()
                                .color(egui::Color32::WHITE),
                        ));
                    }
                    });
                    // Live / archive badge: click to re-pin to the newest volume.
                    //
                    // Pinned to live but the newest volume is old means the site's feed has
                    // stopped, not that playback drifted — there is nothing newer to jump to.
                    // The colour said so already; saying "LIVE" over a volume hours old did not.
                    let (col, text, hint) = if retained_station.is_some() {
                        (egui::Color32::from_rgb(255, 218, 140), if station_failed { "Unavailable" } else { "Loading" }.to_string(),
                            "The selected station is not ready. The map retains the explicitly identified previous station's scan.")
                    } else if product_unavailable {
                        (egui::Color32::from_rgb(255, 218, 140), "Product unavailable".to_string(),
                            archive_notice.unwrap_or("This scan does not contain the selected measurement. Any retained image is from the previous scan of the same product."))
                    } else if preparing {
                        (egui::Color32::from_rgb(255, 218, 140), "Preparing".to_string(),
                            "Preparing the selected radar scan. The clock still identifies the image on screen.")
                    } else if let Some(notice) = archive_notice {
                        (egui::Color32::from_rgb(255, 218, 140), "Partial archive".to_string(), notice)
                    } else if t.following && fresh {
                        (
                            mobile::ZETA_GREEN,
                            "Live".to_string(),
                            if streaming {
                                "Following the newest volume, sweep by sweep (live stream)."
                            } else {
                                "Following the newest volume, polling for new ones (no live \
                                 stream — this site has none, or it is retrying)."
                            },
                        )
                    } else if t.following {
                        (
                            egui::Color32::from_rgb(255, 222, 112),
                            "Stale".to_string(),
                            "Following the newest volume, but this site has not produced one \
                             recently — its feed has stopped. The age next to the clock is how \
                             far behind it is.",
                        )
                    } else {
                        (
                            egui::Color32::from_rgb(217, 231, 255),
                            if compact_live { "Archive".to_string() } else { format!("Archive {}", t.date.format("%m/%d")) },
                            "Browsing older data. Use Return to live to follow the latest scan.",
                        )
                    };
                    let badge = ui.label(egui::RichText::new(format!("● {text}")).size(if corner { 10.0 } else { 12.0 }).strong().color(col)).on_hover_text(hint);
                    // Right-click the badge, or use the calendar button, for archive and playback
                    // settings. Both open this one existing menu.
                    let timeline_popup = egui::Popup::default_response_id(&badge);
                    history_popup_id = Some((timeline_popup, ui.data(|d| d.get_temp::<bool>(timeline_popup)).unwrap_or(false)));
                    history_popup(&badge, true, |ui| {
                        let result = history_controls(ui, &site, t, &mut loop_frames, &mut loop_minutes, max_loop,
                            #[cfg(target_arch = "wasm32")] &mut radar_memory_mib,
                        );
                        self.radar_inspection.playback_controls(ui, self.settings.reduce_motion);
                        if dvr > 1 {
                            ui.label(
                                egui::RichText::new(format!("\u{27f2} {dvr}"))
                                    .size(crate::ui::style::FONT_SM)
                                    .color(egui::Color32::from_gray(150)),
                            )
                            .on_hover_text("Frames buffered in memory for instant replay (R)");
                        }
                        if let Some(r) = &rain {
                            ui.label(
                                egui::RichText::new(r)
                                    .size(crate::ui::style::FONT_SM)
                                    .color(egui::Color32::from_rgb(110, 180, 240)),
                            )
                            .on_hover_text(
                                "Estimated from storm motion \u{2014} rough for backbuilding storms",
                            );
                        }

                        go_head |= result.go_live;
                        #[cfg(target_arch = "wasm32")]
                        {
                            save_pack |= result.save_pack;
                            if result.load_pack.is_some() { load_pack = result.load_pack; }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // "15.1y ago" next to an ARCHIVE 04/27 badge is the same fact twice, and
                        // on a phone the two of them plus the clock overrun the row and draw on
                        // top of each other. Scrubbed to the archive, the badge already carries
                        // the date; the age only earns its place while the timeline is live.
                        let age = match (&age, t.following) {
                            _ if compact_live || retained_station.is_some() => &None,
                            (Some(_), false) if ui.available_width() < 150.0 => &None,
                            _ => &age,
                        };
                        if let Some(age) = age {
                            ui.label(
                                egui::RichText::new(age)
                                    .size(crate::ui::style::FONT_SM)
                                    .color(egui::Color32::from_rgb(217, 231, 255)),
                            );
                        } else if loading && !compact_live && retained_station.is_none() {
                            ui.label(
                                egui::RichText::new(load_label)
                                    .size(crate::ui::style::FONT_SM)
                                    .color(egui::Color32::from_rgb(217, 231, 255)),
                            );
                        }
                    });
                });
                if let Some(rect) = &mut scrub_rect {
                    *rect = rect.union(row.response.rect);
                }
                let actions = ui.horizontal(|ui| {
                    if let Some((popup, was_open)) = history_popup_id {
                        if ui.add_sized([88.0, 44.0], egui::Button::new("History")).named("Open radar history and playback settings").clicked() {
                            ui.data_mut(|d| d.insert_temp(popup, !was_open));
                        }
                    }
                    if (!t.following || t.cut_playback) && ui.add_sized([132.0, 44.0], egui::Button::new("Return to live")).named("Follow the latest radar scan").clicked() { go_head = true; }
                });
                if let Some(rect) = &mut scrub_rect { *rect = rect.union(actions.response.rect); }
                if let Some(next) = &next_velocity_cut {
                    let label = ui.weak(next);
                    if let Some(rect) = &mut scrub_rect { *rect = rect.union(label.rect); }
                }
                if compact_live {
                    let status = if !t.following {
                        t.date.format("%Y-%m-%d").to_string()
                    } else {
                        age.clone().unwrap_or_else(|| if loading { load_label.into() } else { String::new() })
                    };
                    let status = if let Some(previous) = &retained_station {
                        format!("Showing {previous} · {} {site}", if station_failed { "unavailable" } else { "loading" })
                    } else if product_unavailable { "Selected product unavailable in this scan".to_owned() }
                        else if preparing { "Preparing selected radar scan…".to_owned() }
                        else if let Some(notice) = archive_notice { notice.to_owned() }
                        else if buffering { "Buffering next radar frame…".to_owned() }
                        else if loading { load_label.to_owned() }
                        else if skipped_recently { "Skipped unavailable radar frame".to_owned() }
                        else { status };
                    let response = ui.label(egui::RichText::new(status).small().color(egui::Color32::from_rgb(217, 231, 255)));
                    response.clone().on_hover_text(format!("Displayed scan: {}\nRequested scan: {}\n{}", loaded_time.map_or_else(|| "unavailable".into(), |time| time.to_rfc3339()), requested_time.map_or_else(|| "unavailable".into(), |time| time.to_rfc3339()), feed_notice));
                    if let Some(rect) = &mut scrub_rect {
                        *rect = rect.union(response.rect);
                    }
                }
                });
            });
        if corner {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("corner_scrubber_rect"), area.response.rect)
            });
        }
        self.settings.live_loop_frames = loop_frames;
        self.settings.live_loop_minutes = loop_minutes;
        #[cfg(target_arch = "wasm32")]
        { self.settings.web_radar_memory_mib = radar_memory_mib; }
        if was_cut_playback && !self.views[self.active].timeline.cut_playback {
            self.views[self.active].cut_selection = None;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if save_pack {
                self.save_offline_pack(ctx);
            }
            if let Some(p) = load_pack {
                self.load_offline_pack(p);
            }
        }
        if let Some(r) = scrub_rect {
            // The scrubber swallows two-finger gestures on the phone like any other surface.
            self.mobile_occlusion.push(r);
        }
        self.tour_anchors.timeline = scrub_rect;
        if go_head {
            self.views[self.active].timeline.go_head();
            self.views[self.active].pin_low_cut();
        }
        if let Some(index) = warning_selection {
            self.open_warning_timeline_marker(&warning_markers[index], &frame_statuses);
        }
        let after = (
            self.views[self.active].timeline.playhead,
            self.views[self.active].timeline.playing,
            self.views[self.active].timeline.following,
        );
        if before_transport != after {
            self.record_interaction("timeline_transport");
        }
    }

    /// The compact transport used by the Android Signal Deck. It controls the same timeline as
    /// the desktop transport; only its presentation changes.
    #[cfg(target_os = "android")]
    fn signal_scrubber(&mut self, ctx: &egui::Context) {
        let next_velocity_cut = self.next_velocity_cut_hint(self.active, ctx);
        let site = self.views[self.active].site.clone().unwrap_or_else(|| "No site".into());
        let max_loop = self.live_loop_limit(self.active);
        let mut loop_frames = self.settings.live_loop_frames;
        let mut loop_minutes = self.settings.live_loop_minutes;
        let was_cut_playback = self.views[self.active].timeline.cut_playback;
        let retained_station = self.views[self.active].retained_station.clone();
        let before_transport = (
            self.views[self.active].timeline.playhead,
            self.views[self.active].timeline.playing,
            self.views[self.active].timeline.following,
        );
        let frame_statuses = self.timeline_frame_statuses();
        let warning_markers = self.warning_timeline_markers();
        let mut warning_selection = None;
        use egui_phosphor::regular as ph;
        let tz = self.active_tz();
        let loaded_time = self.views[self.active].presented_time();
        let current_clock = crate::timefmt::fmt_clock(Utc::now(), tz, false);
        let fresh = self.views[self.active].presented_time().is_some_and(|time| (Utc::now() - time).num_seconds() < 900);
        let product_unavailable = self.views[self.active].product_unavailable();
        let archive_notice = self.views[self.active].tdwr_archive_notice();
        let preparing = self.views[self.active].volume.is_some()
            && self.views[self.active].displayed_time() != self.views[self.active].presented_time();
        let mut go_head = false;
        let area = egui::Area::new(egui::Id::new("signal_scrubber"))
            .order(egui::Order::Foreground)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, if self.settings.radar_workspace && (Self::station_inspector_open(ctx) || self.map_margin_open()) { -6.0 } else { -46.0 }))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(14, 38, 60))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgb(83, 125, 157),
                    ))
                    .corner_radius(13.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(self.chrome_rect.width() - 40.0);
                        ui.spacing_mut().item_spacing = egui::vec2(5.0, 3.0);
                        ui.spacing_mut().interact_size.y = 26.0;
                        ui.label(
                            egui::RichText::new("RADAR PLAYBACK")
                                .size(9.0)
                                .strong()
                                .color(egui::Color32::from_rgb(163, 209, 236)),
                        );
                        if let Some(time) = loaded_time {
                            ui.small(format!("Scan {} · Now {current_clock}", crate::timefmt::fmt_clock(time, tz, false)));
                        }
                        if let Some(span) = ready_loop_span(&self.views[self.active].timeline, &frame_statuses, loop_minutes) {
                            ui.weak(span);
                        }
                        let t = &mut self.views[self.active].timeline;
                        if t.slot_count() > 0 {
                            let live_window = t.live_window;
                            track(
                                ui,
                                t,
                                tz,
                                egui::Color32::from_rgb(103, 185, 255),
                                (live_window, true),
                                &frame_statuses,
                                (&warning_markers, &mut warning_selection),
                            );
                        }
                        let short_time = |id: Option<&wxdata::level2::Identifier>| -> String {
                            id.and_then(|id| id.date_time())
                                .map(|dt| match tz {
                                    Some(zone) => {
                                        dt.with_timezone(&zone).format("%-I:%M %p").to_string()
                                    }
                                    None => dt.format("%-I:%M %p").to_string(),
                                })
                                .unwrap_or_else(|| "—".into())
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(short_time(t.frames.first()))
                                    .size(9.0)
                                    .color(egui::Color32::from_rgb(169, 193, 210)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(short_time(t.frames.last()))
                                            .size(9.0)
                                            .color(egui::Color32::from_rgb(169, 193, 210)),
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            let transport =
                                |ui: &mut egui::Ui, glyph: &str, name: &str, primary: bool| {
                                    ui.add_sized(
                                        [30.0, 30.0],
                                        egui::Button::new(
                                            egui::RichText::new(glyph).size(15.0).color(
                                                if primary {
                                                    egui::Color32::from_rgb(8, 31, 48)
                                                } else {
                                                    egui::Color32::WHITE
                                                },
                                            ),
                                        )
                                        .fill(if primary {
                                            egui::Color32::from_rgb(103, 185, 255)
                                        } else {
                                            egui::Color32::from_rgb(23, 52, 76)
                                        })
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            egui::Color32::from_rgb(82, 126, 157),
                                        ))
                                        .corner_radius(7.0),
                                    )
                                    .named(name)
                                    .clicked()
                                };
                            if transport(ui, ph::SKIP_BACK, "Previous frame", false) {
                                t.step_cut(-1);
                            }
                            let playing = t.playing;
                            if transport(
                                ui,
                                if playing { ph::PAUSE } else { ph::PLAY },
                                if playing { "Pause" } else { "Play" },
                                true,
                            ) {
                                t.toggle_play();
                            }
                            if transport(ui, ph::SKIP_FORWARD, "Next frame", false) {
                                t.step_cut(1);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let status = if let Some(previous) = &retained_station {
                                        format!("Showing {previous}")
                                    } else if product_unavailable {
                                        "Product unavailable".into()
                                    } else if preparing {
                                        "Preparing radar".into()
                                    } else if archive_notice.is_some() {
                                        "Partial archive".into()
                                    } else if !t.following {
                                        "Archive radar".into()
                                    } else if fresh {
                                        "Live radar".into()
                                    } else {
                                        "Radar stale".into()
                                    };
                                    ui.label(
                                        egui::RichText::new(status)
                                            .size(13.0)
                                            .strong()
                                            .color(egui::Color32::WHITE),
                                    );
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().interact_size.y = 44.0;
                            if (!t.following || t.cut_playback)
                                && ui.button("Return to live").clicked()
                            {
                                go_head = true;
                            }
                            let history = ui.button("History").named("Open radar history and playback settings");
                            history_popup(&history, false, |ui| {
                                go_head |= history_controls(ui, &site, t, &mut loop_frames, &mut loop_minutes, max_loop).go_live;
                                self.radar_inspection.playback_controls(ui, self.settings.reduce_motion);
                            });
                        });
                        if let Some(next) = &next_velocity_cut { ui.weak(next); }
                    });
            });
        self.settings.live_loop_frames = loop_frames;
        self.settings.live_loop_minutes = loop_minutes;
        if was_cut_playback && !self.views[self.active].timeline.cut_playback {
            self.views[self.active].cut_selection = None;
        }
        self.mobile_occlusion.push(area.response.rect);
        self.tour_anchors.timeline = Some(area.response.rect);
        if go_head {
            self.views[self.active].timeline.go_head();
            self.views[self.active].pin_low_cut();
        }
        if let Some(index) = warning_selection {
            self.open_warning_timeline_marker(&warning_markers[index], &frame_statuses);
        }
        let after = (
            self.views[self.active].timeline.playhead,
            self.views[self.active].timeline.playing,
            self.views[self.active].timeline.following,
        );
        if before_transport != after {
            self.record_interaction("timeline_transport");
        }
    }
}

/// The time track: one tick per volume, hour labels, the forecast tail, the live loop window,
/// and a knob you can drag. Returns its rect for the tour's spotlight.
pub(super) fn track(
    ui: &mut egui::Ui,
    t: &mut crate::timeline::Timeline,
    tz: Option<wxdata::tz::Tz>,
    accent: egui::Color32,
    (live_window, compact): (usize, bool),
    frame_statuses: &[crate::timeline::FrameStatus],
    (warning_markers, selected_warning): (&[Marker], &mut Option<usize>),
) -> egui::Rect {
    let slots = t.slot_count();
    let marker_lane = if warning_markers.is_empty() { 0.0 }
        else if super::compact(ui.ctx()) { 34.0 } else { 22.0 };
    let (track_rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), marker_lane + if compact { 10.0 } else { 26.0 }),
        egui::Sense::hover(),
    );
    let rect = egui::Rect::from_min_max(track_rect.left_top() + egui::vec2(0.0, marker_lane), track_rect.right_bottom());
    let resp = ui.interact(rect, ui.id().with("radar-timeline-track"), egui::Sense::click_and_drag());
    let p = ui.painter_at(track_rect);
    let bar = if compact {
        egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 3.0))
    } else {
        egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.bottom() - 12.0),
            egui::pos2(rect.right(), rect.bottom() - 6.0),
        )
    };
    let x_of = |i: usize| bar.left() + t.slot_fraction(i) * bar.width();
    let x_at_time = |time| t.time_fraction(time)
        .map(|fraction| bar.left() + t.observed_fraction(fraction) * bar.width());
    let slot_edges = |index: usize| {
        let x = x_of(index);
        let left = if index == 0 { bar.left() } else { (x_of(index - 1) + x) * 0.5 };
        let right = if index + 1 >= slots { bar.right() } else { (x + x_of(index + 1)) * 0.5 };
        (left, right)
    };
    let slot_at_x = |x: f32| {
        let (mut lo, mut hi) = (0, slots.saturating_sub(1));
        while lo < hi {
            let mid = (lo + hi) / 2;
            if x > slot_edges(mid).1 { lo = mid + 1; } else { hi = mid; }
        }
        lo
    };
    let x_playhead = if t.cut_playback && t.cut_count > 0 && t.playhead < t.frames.len() {
        let (left, right) = slot_edges(t.playhead);
        left + (right - left) * (t.cut_index as f32 + 0.5) / t.cut_count as f32
    } else {
        x_of(t.playhead)
    };
    p.rect_filled(bar, 3.0, egui::Color32::from_rgb(120, 155, 207));

    let observed = t.frames.len();
    // The model tail is a different kind of time and says so, exactly as the old slider did.
    if slots > observed && observed > 0 {
        let x = x_of(observed);
        p.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x, bar.top()),
                egui::pos2(bar.right(), bar.bottom()),
            ),
            3.0,
            egui::Color32::from_rgba_unmultiplied(120, 170, 240, 90),
        );
        if !compact {
            p.line_segment(
                [egui::pos2(x, rect.top() + 6.0), egui::pos2(x, bar.bottom())],
                egui::Stroke::new(1.0, egui::Color32::from_rgb(120, 170, 240)),
            );
        }
    }
    // The live loop window: the stretch ▶ actually cycles through when pinned to live. Without
    // it, pressing play on a day of frames looks like it jumped backwards for no reason.
    if t.following && observed > 0 {
        let (from, to) = t.loop_bounds().unwrap_or((observed.saturating_sub(live_window.max(1)), observed - 1));
        p.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x_of(from), bar.top()),
                egui::pos2(x_of(to), bar.bottom()),
            ),
            3.0,
            accent.gamma_multiply(0.35),
        );
    }
    // Played-so-far fill, then one tick per volume with an hour label wherever the hour turns
    // over — the axis a chaser reads to find "the 22Z scan" without scrubbing for it.
    p.rect_filled(
        egui::Rect::from_min_max(bar.left_top(), egui::pos2(x_playhead, bar.bottom())),
        3.0,
        accent,
    );
    if !compact {
        let mut last_hour = None;
        let mut last_label_x = f32::NEG_INFINITY;
        for (i, id) in t.frames.iter().enumerate() {
            let x = x_of(i);
            p.line_segment(
                [
                    egui::pos2(x, bar.top() - 3.0),
                    egui::pos2(x, bar.top() - 1.0),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_gray(120)),
            );
            let Some(dt) = id.date_time() else { continue };
            let hour = hour_key(dt, tz);
            let turned = last_hour != Some(hour);
            last_hour = Some(hour);
            // Label the hour, not the volume: a five-minute clock on every tick is a smear. 96 px
            // of clearance, and both ends have to fit inside the track or the pill clips them.
            let half = 26.0;
            if !turned
                || x - last_label_x < 96.0
                || x - half < rect.left()
                || x + half > rect.right()
            {
                continue;
            }
            p.text(
                egui::pos2(x, rect.top() + 1.0),
                egui::Align2::CENTER_TOP,
                hour_label(dt, tz),
                egui::FontId::proportional(crate::ui::style::FONT_SM),
                egui::Color32::from_rgb(217, 231, 255),
            );
            p.line_segment(
                [
                    egui::pos2(x, bar.top() - 6.0),
                    egui::pos2(x, bar.top() - 1.0),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_gray(150)),
            );
            last_label_x = x;
        }
    }
    // Thin availability strip remains visible under the playhead fill on every screen size.
    for (index, state) in frame_statuses.iter().enumerate() {
        use crate::timeline::FrameStatus as State;
        let color = match state {
            State::Ready => egui::Color32::from_rgb(115, 230, 169),
            State::Downloading | State::Decoding => egui::Color32::from_rgb(255, 213, 116),
            State::Unavailable => egui::Color32::from_rgb(255, 128, 128),
            State::Skipped => egui::Color32::from_rgb(218, 155, 255),
            State::Unloaded => egui::Color32::from_gray(125),
        };
        let (left_edge, right_edge) = slot_edges(index);
        let half = bar.width() / (2.0 * slots as f32);
        let left = left_edge.max(x_of(index) - half);
        let right = right_edge.min(x_of(index) + half);
        p.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(left, bar.bottom() - 2.0),
                egui::pos2(right, bar.bottom()),
            ),
            0.0,
            color,
        );
    }
    if let Some(pos) = resp.hover_pos() {
        let index = slot_at_x(pos.x);
        if let Some(state) = frame_statuses.get(index) {
            let time = t
                .frames
                .get(index)
                .and_then(|frame| frame.date_time())
                .map_or_else(|| "Unknown time".into(), |time| time.to_rfc3339());
            resp.clone().on_hover_text(format!("{time} · {}\nGreen: ready · Yellow: downloading/decoding\nRed: unavailable · Purple: skipped · Gray: not downloaded", state.label()));
        }
    }
    let knob = egui::pos2(x_playhead, bar.center().y);
    let knob_radius = if compact { 4.0 } else { 7.0 };
    p.circle_filled(knob, knob_radius, accent);
    p.circle_stroke(
        knob,
        knob_radius,
        egui::Stroke::new(1.0, egui::Color32::from_gray(230)),
    );

    if marker_lane > 0.0 {
        let lane = egui::Rect::from_min_max(track_rect.left_top(), rect.right_top());
        *selected_warning = warning_timeline::draw_markers(ui, &p, lane, warning_markers, x_at_time, tz);
    }
    // Click anywhere on the track, or drag the knob: both are the same "put the playhead here".
    if selected_warning.is_none() && (resp.dragged() || resp.clicked()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let idx = slot_at_x(pos.x);
            let (left, right) = slot_edges(idx);
            let fraction = ((pos.x - left) / (right - left).max(f32::EPSILON)).clamp(0.0, 1.0);
            let cut = if t.cut_playback && idx == t.playhead && t.cut_count > 0 {
                ((fraction * t.cut_count as f32) as usize).min(t.cut_count - 1)
            } else {
                0
            };
            if idx != t.playhead || (t.cut_playback && cut != t.cut_index) {
                t.scrub_to(idx, fraction);
                // One detent per frame: the track has no ticks under a thumb that covers it, so
                // the frames are felt instead.
                crate::platform::haptic(crate::platform::Haptic::Tick);
            }
        }
    }
    // The track is painted rather than built from widgets, so its accessibility node is empty
    // unless we fill it in. Where the playhead sits is the whole of what it says.
    let (at, of) = (t.playhead + 1, slots.max(1));
    let label = if t.cut_playback && t.cut_count > 0 {
        format!(
            "Timeline, volume {at} of {of}, cut {} of {}",
            t.cut_index + 1,
            t.cut_count
        )
    } else {
        format!("Timeline, frame {at} of {of}")
    };
    let status = frame_statuses
        .get(t.playhead)
        .map_or("Forecast", |state| state.label());
    let label = format!("{label}, {status}");
    resp.widget_info(|| egui::WidgetInfo::slider(true, at as f64, label.clone()));
    track_rect
}

/// Which hour a frame falls in, in the radar's own zone — the axis the labels step along.
fn hour_key(dt: chrono::DateTime<Utc>, tz: Option<wxdata::tz::Tz>) -> (u32, u32) {
    use chrono::{Datelike, Timelike};
    match tz {
        Some(tz) => {
            let l = dt.with_timezone(&tz);
            (l.ordinal(), l.hour())
        }
        None => (dt.ordinal(), dt.hour()),
    }
}

/// Hour tick label: short enough to repeat across the track ("8 PM", or "20Z" in Zulu).
fn hour_label(dt: chrono::DateTime<Utc>, tz: Option<wxdata::tz::Tz>) -> String {
    match tz {
        Some(tz) => dt.with_timezone(&tz).format("%-I %p").to_string(),
        None => dt.format("%HZ").to_string(),
    }
}

/// Commands which need application state after the timeline menu releases its borrow.
#[derive(Default)]
pub(super) struct HistoryActions {
    pub go_live: bool,
    #[cfg(target_arch = "wasm32")]
    pub save_pack: bool,
    #[cfg(target_arch = "wasm32")]
    pub load_pack: Option<std::sync::Arc<crate::webcache::Pack>>,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn family_hub_history_opens_at_a_one_frame_limit_without_changing_the_saved_loop() {
    let mut timeline = crate::timeline::Timeline::default();
    let mut frames = 6;
    let _ = egui::Context::default().run_ui(Default::default(), |ui| {
        history_controls(ui, "KFWS", &mut timeline, &mut frames, &mut None, 1);
    });
    assert_eq!(frames, 6);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn opening_history_preserves_saved_speeds_outside_the_slider_range() {
    let ctx = egui::Context::default();
    for speed in [0.5, 20.0] {
        let mut timeline = crate::timeline::Timeline::default();
        timeline.speed = speed;
        let mut frames = 6;
        let _ = ctx.run_ui(Default::default(), |ui| {
            history_controls(ui, "KTLX", &mut timeline, &mut frames, &mut None, 250);
        });
        assert_eq!(timeline.speed, speed);
    }
}

const HISTORY_LAVENDER: egui::Color32 = egui::Color32::from_rgb(210, 187, 255);
const HISTORY_WELL: egui::Color32 = egui::Color32::from_rgb(34, 37, 53);
const HISTORY_EDGE: egui::Color32 = egui::Color32::from_rgb(66, 68, 87);

#[test]
fn history_owns_escape_before_transport_is_drawn() {
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| {
        let opener = ui.button("History");
        let id = egui::Popup::default_response_id(&opener);
        ui.data_mut(|d| d.insert_temp(id, true));
        history_popup(&opener, false, |ui| { ui.label("History & playback"); });
    });
    let escape = egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let input = egui::RawInput { events: vec![escape], ..Default::default() };
    let _ = ctx.run_ui(input, |ui| {
        let opener = ui.button("History");
        assert_eq!(open_history_menu(ui.ctx()), Some(egui::Popup::default_response_id(&opener)));
        assert!(!egui::Popup::is_any_open(ui.ctx()));
        history_popup(&opener, false, |ui| { ui.label("History & playback"); });
        assert_eq!(open_history_menu(ui.ctx()), None);
    });
}

/// Global shortcuts run before the transport draws. Only a visible History menu owns its keys.
pub(in crate::app) fn open_history_menu(ctx: &egui::Context) -> Option<egui::Id> {
    let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("visible-history-menu")))?;
    (ctx.data(|d| d.get_temp::<bool>(id)) == Some(true) && ctx.read_response(id).is_some()).then_some(id)
}

fn toggle_history_popup(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| {
        let open = d.get_temp_mut_or_insert_with(id, || false);
        *open = !*open;
    });
}

/// Keep the History surface open while its native calendar uses egui's shared popup slot.
pub(super) fn history_popup(button: &egui::Response, secondary: bool, contents: impl FnOnce(&mut egui::Ui)) {
    let ctx = &button.ctx;
    let id = egui::Popup::default_response_id(button);
    let clicked = if secondary { button.secondary_clicked() } else { button.clicked() };
    if clicked {
        toggle_history_popup(ctx, id);
    }
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if !open {
        return;
    }
    let mut popup = egui::Popup::menu(button);
    if secondary {
        popup = popup.align(egui::RectAlign::TOP_START);
    }
    let close = egui::PopupCloseBehavior::CloseOnClickOutside;
    #[cfg(not(target_arch = "wasm32"))]
    let close = {
        let calendar = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("history-calendar")));
        let pointer = ctx.pointer_interact_pos().and_then(|p| ctx.layer_id_at(p));
        if calendar.is_some_and(|calendar| {
            ctx.read_response(calendar).is_some()
                && pointer.is_some_and(|layer| layer.id == calendar || egui::Popup::is_id_open(ctx, layer.id))
        }) {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            close
        }
    };
    let panel = popup
        .open_bool(&mut open)
        .layout(egui::Layout::top_down(egui::Align::Min))
        .close_behavior(close)
        .style(|style: &mut egui::Style| {
            let visuals = &mut style.visuals;
            *visuals = egui::Visuals::dark();
            visuals.window_fill = egui::Color32::from_rgb(32, 30, 49);
            visuals.window_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(108, 89, 127));
            visuals.menu_corner_radius = egui::CornerRadius::same(17);
            visuals.weak_text_color = Some(egui::Color32::from_rgb(180, 178, 198));
            visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::from_rgb(242, 244, 252);
            visuals.widgets.noninteractive.bg_stroke.color = HISTORY_EDGE;
            visuals.widgets.inactive.weak_bg_fill = HISTORY_WELL;
            visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, HISTORY_EDGE);
            visuals.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(58, 53, 74);
            visuals.widgets.hovered.bg_stroke.color = HISTORY_LAVENDER;
            visuals.selection.bg_fill = egui::Color32::from_rgb(68, 64, 87);
            visuals.selection.stroke = egui::Stroke::new(1.0, HISTORY_LAVENDER);
            visuals.extreme_bg_color = HISTORY_WELL;
            for widget in
                [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered, &mut visuals.widgets.active]
            {
                widget.corner_radius = egui::CornerRadius::same(6);
            }
            style.spacing.menu_margin = egui::Margin::ZERO;
            style.spacing.button_padding = egui::vec2(7.0, 3.0);
        })
        .show(|ui| {
            let screen = ui.ctx().content_rect().size();
            let width = (screen.x - 18.0).clamp(1.0, 363.0);
            ui.set_width(width);
            let background = ui.painter().add(egui::Shape::Noop);
            let card = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width((width - 28.0).max(1.0));
                ui.spacing_mut().interact_size.y =
                    if compact(ui.ctx()) || ui.input(|i| i.has_touch_screen()) { 44.0 } else { 30.0 };
                ui.spacing_mut().item_spacing = egui::vec2(5.0, 7.0);
                let max_height = (screen.y - 44.0).max(64.0);
                ui.set_max_height(max_height);
                egui::ScrollArea::vertical()
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show(ui, contents);
            });
            let key = egui::Id::new("history-plum-gradient");
            let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
                let gradient =
                    egui::ColorImage::from_rgb([2, 2], &[41, 36, 59, 33, 31, 49, 31, 30, 47, 24, 28, 41]);
                let texture = ui.ctx().load_texture("History surface", gradient, egui::TextureOptions::LINEAR);
                ui.data_mut(|d| d.insert_temp(key, texture.clone()));
                texture
            });
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().set(
                background,
                egui::epaint::RectShape::filled(card.response.rect, 16, egui::Color32::WHITE)
                    .with_texture(texture.id(), uv),
            );
        });
    ctx.data_mut(|d| {
        d.insert_temp(id, open);
        if open { d.insert_temp(egui::Id::new("visible-history-menu"), id); }
    });
    if let Some(panel) = panel {
        crate::ui::a11y::record_target(&panel.response, "History & playback menu");
    }
}

#[inline(never)]
pub(super) fn history_controls(
    ui: &mut egui::Ui,
    site: &str,
    t: &mut crate::timeline::Timeline,
    loop_frames: &mut usize,
    loop_minutes: &mut Option<u16>,
    max_loop: usize,
    #[cfg(target_arch = "wasm32")] radar_memory_mib: &mut usize,
) -> HistoryActions {
    use egui::{Button, RichText};
    use egui_phosphor::regular as ph;

    let mut result = HistoryActions::default();
    let height = ui.spacing().interact_size.y;
    let station =
        wxdata::sites::site_by_id(site).map_or_else(|| site.to_owned(), |s| format!("{site}  ·  {}", s.city));
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(station).size(12.0).strong().color(HISTORY_LAVENDER));
            ui.label(RichText::new("History & playback").strong().size(23.0));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_sized([height, height], Button::new(ph::X).frame(false))
                .named("Close history and playback")
                .clicked()
            {
                ui.close();
            }
        });
    });
    let today = chrono::Utc::now().date_naive();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Archive date").size(13.0));
        ui.weak(RichText::new("UTC").monospace().size(10.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let next = ui
                .add_enabled(t.date < today, Button::new(ph::CARET_RIGHT).min_size(egui::vec2(height, height)))
                .named("Next archive day")
                .clicked();
            #[cfg(not(target_arch = "wasm32"))]
            {
                let calendar = ui.make_persistent_id(Some("archive-day"));
                ui.data_mut(|d| d.insert_temp(egui::Id::new("history-calendar"), calendar));
            }
            let picked = archive_day_input(ui, t.date);
            let previous = ui
                .add_enabled(
                    t.date > wxdata::level2::ARCHIVE_START,
                    Button::new(ph::CARET_LEFT).min_size(egui::vec2(height, height)),
                )
                .named("Previous archive day")
                .clicked();
            if picked.is_some() || previous || next {
                t.clear_temporary_loop();
            }
            if let Some(day) = picked {
                t.date = day.clamp(wxdata::level2::ARCHIVE_START, today);
                t.following = t.date == today;
            } else if previous {
                t.date = t.date.pred_opt().unwrap_or(t.date);
                t.following = false;
            } else if next {
                t.date = t.date.succ_opt().unwrap_or(t.date);
            }
        });
    });
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(47, 39, 59))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(80, 68, 94)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Playback speed")
                        .size(13.0)
                        .strong()
                        .color(egui::Color32::from_rgb(226, 214, 250)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("fps").monospace().size(13.0).color(HISTORY_LAVENDER));
                    ui.label(RichText::new(format!("{}", t.effective_speed())).size(36.0).strong().color(HISTORY_LAVENDER));
                });
            });
            ui.spacing_mut().slider_width = ui.available_width();
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.bg_fill = HISTORY_EDGE;
            widgets.inactive.fg_stroke = egui::Stroke::new(3.0, HISTORY_LAVENDER);
            widgets.hovered.bg_fill = HISTORY_LAVENDER;
            widgets.active.bg_fill = HISTORY_LAVENDER;
            ui.visuals_mut().selection.bg_fill = HISTORY_LAVENDER;
            let slider = ui.add_enabled(!t.quick_loop_active(),
                egui::Slider::new(&mut t.speed, 1.0..=15.0)
                    .clamping(egui::SliderClamping::Edits)
                    .step_by(0.5)
                    .trailing_fill(true)
                    .handle_shape(egui::style::HandleShape::Circle)
                    .show_value(false),
            );
            crate::ui::a11y::record_target(&slider, "Radar playback speed");
            slider.widget_info(|| egui::WidgetInfo::slider(true, t.speed as f64, "Radar playback speed"));
            ui.spacing_mut().interact_size.y = 12.0;
            ui.horizontal(|ui| {
                ui.weak(RichText::new("1").monospace().size(10.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(RichText::new("15 fps").monospace().size(10.0));
                });
            });
        });
    ui.horizontal_wrapped(|ui| {
        if ui.add_sized([height, height], Button::new(ph::SKIP_BACK)).named("First radar frame").clicked() {
            t.go_begin();
        }
        let (icon, label) =
            if t.playing { (ph::PAUSE, "Pause radar history") } else { (ph::PLAY, "Play radar history") };
        if ui.add_sized([height, height], Button::new(icon).selected(t.playing)).named(label).clicked() {
            t.toggle_play();
        }
        if ui
            .add(Button::new(format!("{} Loop", ph::REPEAT)).selected(t.loop_enabled))
            .named_toggle("Loop radar playback", t.loop_enabled)
            .clicked()
        {
            t.loop_enabled = !t.loop_enabled;
        }
        let loop_label = match (*loop_minutes, max_loop) {
            (_, 0 | 1) => "1 frame".to_owned(),
            (Some(minutes), _) => format!("{minutes} min"),
            (None, _) => format!("{} frames", (*loop_frames).clamp(2, max_loop)),
        };
        let count = ui.menu_button(loop_label, |ui| {
            if max_loop < 2 {
                ui.weak("Only the latest live frame fits the current radar budget.");
                return;
            }
            ui.spacing_mut().interact_size.y = height;
            egui::ScrollArea::vertical().max_height(220.0).show_rows(ui, height, max_loop - 1, |ui, rows| {
                for row in rows {
                    let count = row + 2;
                    if ui.selectable_label(loop_minutes.is_none() && *loop_frames == count, format!("{count} frames")).clicked() {
                        *loop_frames = count;
                        *loop_minutes = None;
                        ui.close();
                    }
                }
            });
        });
        count
            .response
            .named("Live loop frame count")
            .on_hover_text("How much recent radar to cycle through when live");
        let quick = t.quick_loop_active();
        if ui.add_enabled(quick || t.frames.len() > 1,
            Button::new(if quick { "Exit Quick Loop" } else { "Quick Loop" }).selected(quick))
            .named("Quick Loop").on_hover_text("Up to 15 minutes at 8 FPS with a one-second hold")
            .clicked()
        {
            t.set_quick_loop(!quick);
        }
        let mut cuts = t.cut_playback;
        let response = ui.checkbox(&mut cuts, RichText::new("Play radar cuts").size(12.0));
        crate::ui::a11y::record_target(&response, "Play radar cuts");
        if response
            .on_hover_text(
                "Step through completed sweeps in collection order, including repeated low-level cuts",
            )
            .changed()
        {
            t.enable_cut_playback(cuts);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.weak("Live loop");
        loop_minute_presets(ui, loop_minutes);
    });
    #[cfg(target_arch = "wasm32")]
    browser_radar_memory_controls(ui, radar_memory_mib, max_loop);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        #[cfg(target_arch = "wasm32")]
        if ui
            .add(Button::new(format!("{}  Save loop offline", ph::DOWNLOAD_SIMPLE)).frame(false))
            .named("Save loop offline")
            .on_hover_text("Save this loop’s archived volumes in this browser for replay without a signal.")
            .clicked()
        {
            result.save_pack = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    Button::new(
                        RichText::new(format!("{}  Return to live", ph::BROADCAST)).color(HISTORY_LAVENDER),
                    )
                    .frame(false),
                )
                .named("Return to live")
                .clicked()
            {
                result.go_live = true;
                ui.close();
            }
        });
    });
    #[cfg(target_arch = "wasm32")]
    {
        let packs = crate::webcache::known_packs(ui.ctx());
        for p in packs.iter() {
            ui.horizontal(|ui| {
                if ui.add_enabled(p.available, egui::Button::new(p.label())).clicked() {
                    result.load_pack = Some(p.clone());
                }
                if ui
                    .add_enabled(!crate::webcache::is_saving(), egui::Button::new("\u{d7}").small())
                    .on_hover_text("Delete")
                    .clicked()
                {
                    result.load_pack = None;
                    crate::webcache::spawn_remove(p.key(), ui.ctx());
                }
            });
        }
        let damaged = crate::webcache::damaged_packs();
        for key in &damaged {
            ui.label(format!("Damaged saved replay — {key}"));
        }
        if !damaged.is_empty() {
            ui.weak("Save this loop again for the same radar and date to replace a damaged replay.");
        }
        if let Some(msg) = crate::webcache::status() {
            ui.weak(msg);
        }
    }
    result
}

pub(super) fn loop_minute_presets(ui: &mut egui::Ui, selected: &mut Option<u16>) -> bool {
    let mut clicked = false;
    for minutes in [15, 30, 60] {
        clicked |= ui.selectable_value(selected, Some(minutes), format!("{minutes} min"))
            .named(&format!("Set live loop to {minutes} minutes")).clicked();
    }
    clicked
}

pub(super) fn ready_loop_span(
    timeline: &crate::timeline::Timeline,
    statuses: &[crate::timeline::FrameStatus],
    minutes: Option<u16>,
) -> Option<String> {
    let minutes = if timeline.quick_loop_active() { 15 } else {
        minutes.filter(|minutes| timeline.following && matches!(minutes, 15 | 30 | 60))?
    };
    let (from, to) = timeline.loop_bounds()?;
    let mut ready = (from..=to).filter_map(|index| {
        (statuses.get(index) == Some(&crate::timeline::FrameStatus::Ready))
            .then(|| timeline.frames[index].date_time()).flatten()
    });
    let Some(first) = ready.next() else { return Some(format!("Loading {minutes} min loop")); };
    let (last, count) = ready.fold((first, 1), |(_, count), time| (time, count + 1));
    let span = (last - first).num_minutes();
    Some(format!("Ready span {span} min · {count}/{} scans · {minutes} min requested", to - from + 1))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn browser_radar_memory_controls(ui: &mut egui::Ui, memory_mib: &mut usize, max_loop: usize) {
    if crate::family_hub() {
        let mib = crate::app::RadarLimits::web(*memory_mib, true).payload_bytes / (1024 * 1024);
        ui.label(format!("Family Hub radar memory · {mib} MiB"));
        return;
    }
    ui.label(egui::RichText::new("Browser radar memory").size(13.0));
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).inner_margin(3).corner_radius(7).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let width = (ui.available_width() - 6.0) / 3.0;
        let height = ui.spacing().interact_size.y;
        ui.horizontal(|ui| {
            for mib in [192, 384, 768] {
                let label = format!("{mib} MiB");
                let selected = *memory_mib == mib;
                let button = egui::Button::new(&label).selected(selected).frame(selected);
                let button = if selected {
                    button.fill(ui.visuals().selection.bg_fill).stroke(ui.visuals().selection.stroke)
                } else { button };
                if ui.add_sized([width.max(54.0), height], button).named_toggle(&label, selected)
                    .on_hover_text(format!("Up to {max_loop} frames at the current budget. More memory permits longer loops and downloads more data.")).clicked() {
                    *memory_mib = mib;
                }
            }
        });
    });
}
