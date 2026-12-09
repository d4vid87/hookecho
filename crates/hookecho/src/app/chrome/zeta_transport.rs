//! A map-centered transport for the radar workspace, sharing the existing timeline and actions.
use super::*;
use chrono::Timelike as _;
use crate::ui::a11y::Named as _;

impl HookEchoApp {
    /// Composite playback lives in the imagery bar; keep navigation without fictitious tilts.
    pub(super) fn worldwide_transport(&mut self, ctx: &egui::Context) {
        let mut active = self.active;
        let mut choice = None;
        let area = egui::Area::new("worldwide_controls".into())
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((self.chrome_rect.width() - 32.0).clamp(240.0, 560.0));
                    ui.horizontal_wrapped(|ui| {
                        choice = zeta_layout_menu(ui, self, &mut active);
                        self.worldwide_source_controls(ui);
                    });
                    let source = self.views[self.active].basemap;
                    if let Some(kind) = source.weather_product_kind() { ui.weak(kind); }
                    if !source.available(false, false, false) {
                        ui.label("South Korea radar needs KMA access enabled on the server.");
                    }
                    ui.weak("Coverage varies; a blank area may have no radar coverage.");
                });
            });
        self.mobile_occlusion.push(area.response.rect);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("corner_scrubber_rect"), area.response.rect));
        if active < self.views.len() { self.active = active; }
        match choice {
            Some(ZetaLayoutChoice::Radar) => self.return_to_radar(ctx),
            Some(ZetaLayoutChoice::Worldwide) => self.open_worldwide_radar(ctx),
            Some(ZetaLayoutChoice::Workspace(index)) => self.activate_workspace_view(index, ctx),
            Some(ZetaLayoutChoice::Panes(count)) => self.set_pane_count(count),
            None => {}
        }
    }

    pub(super) fn zeta_transport(&mut self, ctx: &egui::Context) {
        use egui_phosphor::regular as ph;
        let idx = self.active;
        let next_velocity_cut = self.next_velocity_cut_hint(idx, ctx);
        let active_field = crate::render::FieldLayer::draw_order().rev()
            .find(|field| self.views[idx].fields_on.contains(field));
        let active_mrms = if self.views[idx].show_radar { None } else { active_field };
        let before = (
            self.views[idx].timeline.playhead,
            self.views[idx].timeline.playing,
            self.views[idx].timeline.following,
        );
        let statuses = self.timeline_frame_statuses();
        let mut warning_selection = None;
        let tz = self.active_tz();
        let max_loop = self.live_loop_limit(idx);
        let v = &self.views[idx];
        let radar_visible = v.show_radar;
        let imagery_map = v.basemap.timed() || v.abi_scene.is_some();
        let field = active_field;
        let mrms_loop = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .map(|loop_state| (loop_state.frames.len(), loop_state.index, loop_state.playing));
        let mrms_archive_at = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .and_then(|loop_state| loop_state.requested_at);
        let mrms_follow_archive = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .is_some_and(|loop_state| loop_state.follow_through_archive);
        let mrms_reverse_playback = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .is_some_and(|loop_state| loop_state.reverse_playback);
        let mrms_last_time = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .and_then(|loop_state| loop_state.frames.last().map(|frame| frame.stamp.valid_time));
        let mrms_first_time = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .and_then(|loop_state| loop_state.frames.first().map(|frame| frame.stamp.valid_time));
        let mrms_error = self.mrms_loops.iter()
            .find(|loop_state| !radar_visible && Some(loop_state.layer) == field)
            .and_then(|loop_state| loop_state.error.clone());
        let mrms_loading = self.mrms_loops.iter()
            .any(|loop_state| !radar_visible && Some(loop_state.layer) == field && loop_state.loading);
        let field_name = field
            .and_then(|field| field.descriptor())
            .map_or("Radar controls", |d| d.display_name);
        let field_time = field.and_then(|field| self.field_time_status(idx, field));
        let latest_cut = v.volume.as_ref().and_then(|volume| {
            volume
                .live_status
                .as_ref()
                .filter(|s| s.stream_active)
                .and_then(|_| volume.cuts.last())
                .and_then(|cut| chrono::DateTime::from_timestamp_millis(cut.ended_at_ms))
        });
        let loaded_time = v.presented_time();
        let product_unavailable = v.product_unavailable();
        let preparing = v.volume.is_some() && (v.displayed_time() != loaded_time
            || v.volume.as_ref().is_some_and(Volume::display_pending));
        let requested_time = v.timeline.selected_time();
        let site = v.site.clone().unwrap_or_else(|| "No site".into());
        let retained = v.retained_station.clone();
        let error = v.error.clone();
        let loading = v.loading;
        let buffering = v.buffering;
        let skipped = v
            .last_skipped_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5));
        let comparison_gap = comparison_time_gap(self.views.iter()
            .filter(|view| view.show_radar).filter_map(MapView::presented_time));
        let age = loaded_time.map(|time| {
            format!(
                "{} · displayed scan {} ago",
                v.radar_source_label(),
                humanize((Utc::now() - time).num_seconds().max(0))
            )
        });
        let load_label = match v.load_phase {
            Some(level2::LoadPhase::Downloading) => "Downloading radar…",
            Some(level2::LoadPhase::Decoding) => "Decoding radar…",
            None => "Loading radar…",
        };
        let was_cut_playback = v.timeline.cut_playback;
        let mut loop_frames = self.settings.live_loop_frames;
        let mut loop_minutes = self.settings.live_loop_minutes;
        #[cfg(target_arch = "wasm32")]
        let mut radar_memory_mib = self.settings.web_radar_memory_mib;
        let effective_loop = v.timeline.requested_window(loop_minutes, loop_frames).clamp(1, max_loop);
        let listed_loop = effective_loop.min(v.timeline.frames.len());
        let cached_loop = cached_loop_tail(&v.timeline.frames, listed_loop, |name| {
            v.has_decoded_frame(name) || self.scan_cache.contains(&name.to_string())
        });
        let forecast_hour = v.timeline.forecast_hour();
        let forecast_valid = self.hrrr_valid.filter(|_| self.hrrr_fetched_hour == forecast_hour);
        let at_latest = v.timeline.at_head() && (!v.timeline.cut_playback || latest_cut.is_none_or(|latest| loaded_time.is_some_and(|shown| shown >= latest)));
        let radar_mode = if forecast_hour.is_some() { "Forecast" }
        else if product_unavailable { "Product unavailable" }
        else if retained.is_some() || error.is_some() {
            if error.is_some() { "Unavailable" } else { "Loading" }
        } else if buffering || preparing { "Buffering" }
        else if loading { "Loading" }
        else { radar_playback_mode(v.timeline.following, v.timeline.playing, at_latest, loaded_time, Utc::now()) };
        let mode = if radar_visible { radar_mode } else {
            match field_time {
                _ if mrms_loading => "Loading archive",
                _ if mrms_error.is_some() => "Archive unavailable",
                _ if mrms_archive_at.is_some() => "Archive",
                Some((_, _, _, true)) if mrms_loop.is_some_and(|(len, index, _)| index + 1 < len) => "Replay",
                Some((_, _, _, true)) => "Field valid",
                Some((_, _, _, false)) => "Field hidden",
                None if field.is_some() => "Awaiting field",
                None => "Radar hidden",
            }
        };
        let status = if !radar_visible {
            if mrms_loading { "Loading selected history".into() }
            else if let Some(error) = &mrms_error { format!("Archive: {error}") }
            else { field_time.map_or_else(String::new, |(valid, _, _, aligned)|
                format!("{}{}", crate::timefmt::fmt_date_clock(valid, tz),
                    if aligned { "" } else { " · outside selected time tolerance" })) }
        } else if let Some(hour) = forecast_hour {
            forecast_valid.map_or_else(|| format!("HRRR F+{hour}h · awaiting forecast"),
                |valid| format!("HRRR F+{hour}h · valid {}", crate::timefmt::fmt_date_clock(valid, tz)))
        } else if product_unavailable {
            format!("{} {}{}", crate::products::info(v.moment).short,
                if v.tdwr_archive_retry.is_some() { "unavailable · retrying" } else { "unavailable in selected scan" },
                if loaded_time.is_some() { " · showing previous scan" } else { "" })
        } else if let Some(previous) = &retained {
            format!("Showing {previous} · {site} {}", if error.is_some() { "unavailable" } else { "loading" })
        } else if let Some(error) = &error { format!("{site}: {error}") }
        else if v.feed_recovery.probe.is_some() { v.feed_recovery.notice.clone().unwrap_or_default() }
        else if preparing { "Preparing selected radar scan…".into() }
        else if let Some(notice) = v.tdwr_archive_notice() { notice.into() }
        else if buffering { format!("Buffering · {cached_loop}/{listed_loop} frames ready") }
        else if loading { load_label.into() }
        else if skipped { "Skipped unavailable radar frame".into() }
        else if v.timeline.playing && listed_loop > 0 && cached_loop < listed_loop {
            format!("{cached_loop}/{listed_loop} frames ready")
        } else { age.clone().unwrap_or_else(|| "No displayed scan".into()) };
        let displayed_clock = if radar_visible && forecast_hour.is_some() {
            forecast_hour.map(|hour| format!("F+{hour}h"))
        } else if radar_visible {
            loaded_time.map(|time| crate::timefmt::fmt_clock(time, tz, v.timeline.cut_playback))
        } else { field_time.map(|(time, _, _, _)| crate::timefmt::fmt_clock(time, tz, false)) };
        let current_clock = crate::timefmt::fmt_clock(Utc::now(), tz, false);
        let span = radar_visible.then(|| super::scrubber::ready_loop_span(&v.timeline, &statuses, loop_minutes)).flatten();
        let status_hint = format!("Source: {}\nDisplayed scan: {}\nRequested scan: {}\nNewest received cut: {}\nClock: {}\n{}\n{}",
            v.radar_source_label(), scan_timestamp(loaded_time), scan_timestamp(requested_time), scan_timestamp(latest_cut),
            v.painted_frame_details().and_then(|frame| frame["time_basis"].as_str()).unwrap_or_else(|| v.time_basis()),
            status, v.feed_recovery.notice.as_deref().unwrap_or_default());
        let mut action = None;
        let mut layout_choice = None;
        let mut active_pane = idx;
        let mut show_layers = false;
        let mut mrms_step = 0isize;
        let mut mrms_boundary_step = 0isize;
        let mut mrms_seek = None;
        let mut mrms_toggle = false;
        let mut mrms_archive_request = None;
        let mut mrms_follow_change = None;
        let mut mrms_reverse_change = None;
        #[cfg(target_arch = "wasm32")]
        let mut save_pack = false;
        #[cfg(target_arch = "wasm32")]
        let mut load_pack = None;
        let dark = ctx.global_style().visuals.dark_mode;
        let accent = if dark { egui::Color32::from_rgb(255, 190, 42) }
            else { egui::Color32::from_rgb(134, 79, 0) };
        let live_color = if dark { ui::style::ZETA_GREEN }
            else { egui::Color32::from_rgb(22, 110, 57) };
        let expanded_id = egui::Id::new("zeta_transport_expanded");
        let map_width = self.chrome_rect.width();
        let split = map_width >= 1100.0;
        let mut expanded = ctx.data_mut(|d| d.get_temp::<bool>(expanded_id).unwrap_or(false));
        let was_expanded = expanded;
        let warning_markers = if expanded { self.warning_timeline_markers() } else { Arc::from([]) };
        let area = if expanded { egui::Area::new(egui::Id::new("zeta_transport"))
            .order(egui::Order::Middle)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
            .show(ctx, |ui| {
                ui::style::zeta_glass(ui)
                    .show(ui, |ui| {
                        ui.set_width((map_width - 48.0).clamp(1.0, 440.0));
                        ui::style::zeta_controls(ui);
                        ui.horizontal_wrapped(|ui| {
                            if radar_visible {
                            egui::ComboBox::from_id_salt("zeta_frame_count")
                                .width(92.0)
                                .height(600.0)
                                .selected_text(egui::RichText::new(loop_minutes.map_or_else(
                                    || format!("{effective_loop} Frames"), |minutes| format!("{minutes} min")
                                )).color(accent))
                                .show_ui(ui, |ui| {
                                    #[cfg(target_arch = "wasm32")]
                                    {
                                        super::scrubber::browser_radar_memory_controls(ui, &mut radar_memory_mib, max_loop);
                                        ui.separator();
                                    }
                                    if super::scrubber::loop_minute_presets(ui, &mut loop_minutes) { ui.close(); }
                                    ui.separator();
                                    let choices: &[usize] = &[2, 3, 4, 6, 7, 10, 14, 21, 30, 50, 75, 100, 150, 200, 250];
                                    for &count in choices {
                                        ui.add_enabled_ui(count <= max_loop, |ui| {
                                            if ui.selectable_label(loop_minutes.is_none() && loop_frames == count, format!("{count} Frames")).clicked() {
                                                loop_frames = count;
                                                loop_minutes = None;
                                                ui.close();
                                            }
                                        });
                                    }
                                    if !cfg!(target_arch = "wasm32") && max_loop < 7 {
                                        ui.weak(format!("This device supports up to {max_loop} live-loop frames."));
                                    }
                                    ui.weak("Limits the live loop; archive frames remain available.");
                                })
                                .response.named("Live radar loop frame count");
                            let history = ui.button(egui::RichText::new(ph::CLOCK_COUNTER_CLOCKWISE).color(accent))
                                .named("Open radar history and playback settings");
                            super::scrubber::history_popup(&history, false, |ui| {
                                let result = super::scrubber::history_controls(ui, &site, &mut self.views[idx].timeline, &mut loop_frames, &mut loop_minutes, max_loop,
                                    #[cfg(target_arch = "wasm32")] &mut radar_memory_mib,
                                );
                                self.radar_inspection.playback_controls(ui, self.settings.reduce_motion);
                                if result.go_live { action = Some(PaletteAction::GoLive); }
                                #[cfg(target_arch = "wasm32")]
                                {
                                    save_pack |= result.save_pack;
                                    if result.load_pack.is_some() { load_pack = result.load_pack; }
                                }
                            });
                            ui.vertical(|ui| self.radar_product_controls(ui, true));
                            }
                            if !radar_visible {
                                ui.label(egui::RichText::new(field_name).size(12.0).color(accent));
                                if let Some(layer) = field.filter(|_| mrms_loop.is_some()) {
                                    egui::containers::menu::MenuButton::new("History")
                                        .config(egui::containers::menu::MenuConfig::new()
                                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
                                        .ui(ui, |ui| {
                                        ui.set_min_width(360.0_f32.min((self.chrome_rect.width() - 48.0).max(240.0)));
                                        ui.strong("Public MRMS archive");
                                        ui.weak("Seek anywhere in a UTC day; each position loads six mosaics.");
                                        let default_at = mrms_archive_at.or(mrms_last_time).unwrap_or_else(Utc::now);
                                        let id = egui::Id::new(("mrms-archive-window", layer.stable_id()));
                                        let mut draft: (String, u32, Option<chrono::DateTime<Utc>>) = ui.data_mut(|d| d.get_temp(id))
                                            .unwrap_or_else(|| (default_at.format("%Y-%m-%d").to_string(),
                                                default_at.hour() * 60 + default_at.minute(), mrms_archive_at));
                                        if draft.2 != mrms_archive_at {
                                            draft = (default_at.format("%Y-%m-%d").to_string(),
                                                default_at.hour() * 60 + default_at.minute(), mrms_archive_at);
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label("Date");
                                            ui.add(egui::TextEdit::singleline(&mut draft.0).desired_width(100.0))
                                                .on_hover_text("UTC date, YYYY-MM-DD");
                                        });
                                        ui.label(format!("UTC time {:02}:{:02}", draft.1 / 60, draft.1 % 60));
                                        let seek = ui.horizontal(|ui| {
                                            ui.weak("00:00");
                                            let width = (ui.available_width() - 55.0).clamp(140.0, 300.0);
                                            ui.spacing_mut().slider_width = width;
                                            let response = ui.add(egui::Slider::new(&mut draft.1, 0..=1439).show_value(false))
                                                .on_hover_text("Seek through the selected UTC day; release to load six frames");
                                            ui.weak("23:59");
                                            response
                                        }).inner;
                                        let parsed = chrono::NaiveDate::parse_from_str(&draft.0, "%Y-%m-%d").ok();
                                        let seek_finished = seek.drag_stopped() || (seek.changed() && !seek.dragged());
                                        let load_clicked = ui.add_enabled(parsed.is_some(), egui::Button::new("Load selected time"))
                                            .clicked();
                                        if (seek_finished || load_clicked) && parsed.is_some() {
                                            if let Some(at) = parsed.and_then(|day| day.and_hms_opt(draft.1 / 60, draft.1 % 60, 59)) {
                                                mrms_archive_request = Some(Some(at.and_utc().min(Utc::now())));
                                                ui.close();
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            if ui.add_enabled(mrms_first_time.is_some() && !mrms_loading && mrms_error.is_none(),
                                                egui::Button::new("← Earlier six"))
                                                .on_hover_text("Load the six mosaics before this window")
                                                .clicked() {
                                                mrms_archive_request = mrms_first_time.map(|time|
                                                    Some(time - chrono::Duration::seconds(1)));
                                                if let Some(Some(at)) = mrms_archive_request {
                                                    draft = (at.format("%Y-%m-%d").to_string(), at.hour() * 60 + at.minute(), Some(at));
                                                }
                                                ui.close();
                                            }
                                            if ui.add_enabled(mrms_archive_at.is_some() && mrms_last_time.is_some()
                                                && !mrms_loading && mrms_error.is_none()
                                                && mrms_last_time.is_some_and(|time| time < Utc::now() - chrono::Duration::minutes(12)),
                                                egui::Button::new("Later six →"))
                                                .on_hover_text("Load the next six mosaics toward live")
                                                .clicked() {
                                                mrms_archive_request = mrms_last_time.map(|time|
                                                    Some((time + chrono::Duration::minutes(13)).min(Utc::now())));
                                                if let Some(Some(at)) = mrms_archive_request {
                                                    draft = (at.format("%Y-%m-%d").to_string(), at.hour() * 60 + at.minute(), Some(at));
                                                }
                                                ui.close();
                                            }
                                        });
                                        if parsed.is_none() { ui.weak("Enter a complete YYYY-MM-DD date."); }
                                        if ui.button("Return to latest").clicked() {
                                            mrms_archive_request = Some(None);
                                            let now = Utc::now();
                                            draft = (now.format("%Y-%m-%d").to_string(), now.hour() * 60 + now.minute(), None);
                                            ui.close();
                                        }
                                        if mrms_archive_at.is_some() {
                                            let mut follow = mrms_follow_archive;
                                            if ui.checkbox(&mut follow, "Continue playback across archive windows").changed() {
                                                mrms_follow_change = Some(follow);
                                            }
                                        }
                                        let mut reverse = mrms_reverse_playback;
                                        if ui.checkbox(&mut reverse, "Play backward").on_hover_text(
                                            "Replay older mosaics first. With continuous archive playback enabled, cross into earlier six-frame windows."
                                        ).changed() {
                                            mrms_reverse_change = Some(reverse);
                                        }
                                        if let Some(error) = mrms_error.as_deref() {
                                            let message = if error.contains("no MRMS frames found before") {
                                                "No mosaics for this date and time. Choose another window."
                                            } else { error };
                                            ui.add(egui::Label::new(
                                                egui::RichText::new(message).color(egui::Color32::from_rgb(255, 190, 42))
                                            ).wrap());
                                        }
                                        ui.data_mut(|d| d.insert_temp(id, draft));
                                    });
                                }
                                if field == Some(crate::render::FieldLayer::HailSwath) {
                                    let size = if self.hail_threshold_inches == 0 {
                                        "All".to_owned()
                                    } else {
                                        format!("{}+ in", self.hail_threshold_inches)
                                    };
                                    ui.menu_button(format!("Hail: {size}"), |ui| {
                                        ui.strong("Public MRMS estimated hail size");
                                        ui.label("Size filter");
                                        let mut changed = false;
                                        for (inches, label) in [(0, "All"), (1, "1+ in"), (2, "2+ in"), (3, "3+ in")] {
                                            changed |= ui.selectable_value(&mut self.hail_threshold_inches, inches, label).changed();
                                        }
                                        if changed {
                                            if let Some(state) = self.fields.get_mut(&crate::render::FieldLayer::HailSwath) {
                                                if let Some(frame) = state.frame.as_ref() {
                                                    state.pending = Some(crate::app::field_upload_indexed_filtered(
                                                        crate::render::FieldLayer::HailSwath,
                                                        frame.field(), self.hail_threshold_inches,
                                                    ));
                                                }
                                            }
                                        }
                                        ui.separator();
                                        ui.label("Maximum over");
                                        for (minutes, label) in [(30, "30m"), (60, "1h"), (120, "2h"), (360, "6h"), (1440, "24h")] {
                                            if ui.selectable_value(&mut self.hail_minutes, minutes, label).changed() {
                                                if let Some(state) = self.fields.get_mut(&crate::render::FieldLayer::HailSwath) {
                                                    state.last_fetch = None;
                                                }
                                            }
                                        }
                                    }).response.named("Hail swath size and time window");
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            let color = if mode == "Live" { live_color } else { accent };
                            ui.label(egui::RichText::new(format!("● {mode}")).size(11.0).color(color))
                                .on_hover_text(&status_hint);
                            ui.label(egui::RichText::new(displayed_clock.as_deref().unwrap_or("No displayed scan")).size(12.0));
                            if displayed_clock.is_some() { ui.weak(format!("Now {current_clock}")); }
                        });
                        ui.horizontal_wrapped(|ui| {
                            layout_choice = zeta_layout_menu(ui, self, &mut active_pane);
                            if ui.button(format!("{} Minimal controls", ph::CARET_DOWN))
                                .named("Minimal playback controls")
                                .on_hover_text("Collapse playback controls")
                                .clicked() { expanded = false; }
                        });
                        if let Some(span) = &span { ui.weak(span); }
                        let t = &mut self.views[idx].timeline;
                        if !radar_visible {
                            ui.weak(if mrms_loading {
                                "Loading selected history".to_owned()
                            } else if let Some(at) = mrms_archive_at {
                                format!("Public MRMS archive · window ending {} UTC", at.format("%Y-%m-%d %H:%M"))
                            } else if field.is_some() {
                                if mrms_loop.is_some() { "Public MRMS mosaic history".to_owned() }
                                else { "Latest field only · mosaic history is not available".to_owned() }
                            } else if imagery_map {
                                "Radar timeline · imagery has separate time controls".to_owned()
                            } else {
                                "Radar timeline · radar hidden".to_owned()
                            });
                        }
                        if radar_visible && t.slot_count() > 0 {
                            let window = t.live_window;
                            super::scrubber::track(ui, t, tz, accent, (window, false), &statuses,
                                (&warning_markers, &mut warning_selection));
                        }
                        if let Some((len, index, _)) = mrms_loop.filter(|(len, _, _)| *len > 1) {
                            let mut selected = index;
                            if ui.add(egui::Slider::new(&mut selected, 0..=len - 1).show_value(false))
                                .on_hover_text("Scrub public MRMS mosaic frames").changed() {
                                mrms_seek = Some(selected);
                            }
                        }
                        if radar_visible && t.following && t.playing && listed_loop > 0 && cached_loop < listed_loop {
                            ui.weak(format!("Loop: {cached_loop}/{listed_loop} recent frames ready"));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if radar_visible {
                            if zeta_button(ui, ph::SKIP_BACK, "Previous frame", false).clicked() { self.views[idx].timeline.step_cut(-1); }
                            let playing = self.views[idx].timeline.playing;
                            if zeta_button(ui, if playing { ph::PAUSE } else { ph::PLAY }, if playing { "Pause" } else { "Play" }, playing).clicked() { self.views[idx].timeline.toggle_play(); }
                            if zeta_button(ui, ph::SKIP_FORWARD, "Next frame", false).clicked() { self.views[idx].timeline.step_cut(1); }
                            if zeta_button(ui, ph::BROADCAST, "Return to live", self.views[idx].timeline.following).clicked() { action = Some(PaletteAction::GoLive); }
                            ui.separator();
                            }
                            if let Some((len, index, playing)) = mrms_loop.filter(|(len, _, _)| *len > 1) {
                                if zeta_button(ui, ph::SKIP_BACK, "Previous mosaic", false).clicked() {
                                    if mrms_archive_at.is_some() && index == 0 { mrms_boundary_step = -1; }
                                    else { mrms_step = -1; }
                                }
                                if zeta_button(ui, if playing { ph::PAUSE } else { ph::PLAY },
                                    if playing { "Pause mosaic" } else if mrms_reverse_playback { "Play mosaic backward" }
                                    else { "Play mosaic forward" }, playing).clicked() { mrms_toggle = true; }
                                if zeta_button(ui, ph::SKIP_FORWARD, "Next mosaic", false).clicked() {
                                    if mrms_archive_at.is_some() && index + 1 == len { mrms_boundary_step = 1; }
                                    else { mrms_step = 1; }
                                }
                                if zeta_button(ui, ph::BROADCAST, "Latest mosaic", index + 1 == len).clicked() { mrms_seek = Some(len - 1); }
                                ui.weak(format!("{}/{len}", index + 1));
                                ui.separator();
                            }
                            if zeta_button(ui, ph::MAP_PIN, "Set chase location", self.tool == MapTool::Chase).clicked() { action = Some(PaletteAction::Tool(MapTool::Chase)); }
                            if zeta_button(ui, ph::CROSSHAIR, "Inspect radar value", self.tool == MapTool::Interrogate).clicked() { action = Some(PaletteAction::Tool(MapTool::Interrogate)); }
                            if zeta_button(ui, ph::MAGNIFYING_GLASS_PLUS, "Zoom to area", self.tool == MapTool::BoxZoom).clicked() { action = Some(PaletteAction::Tool(MapTool::BoxZoom)); }
                            if let Some(shortcut) = self.transport_shortcuts(ui) { action = Some(shortcut); }
                                self.radar_opacity_menu(ui);
                            if zeta_button(ui, ph::STACK, "Layers", self.panel_open && self.panel_section == PanelSection::Overlays).clicked() { show_layers = true; }
                            if zeta_button(ui, ph::RULER, "Measure distance and bearing", self.tool == MapTool::Measure).clicked() { action = Some(PaletteAction::Tool(MapTool::Measure)); }
                            if zeta_button(ui, ph::PATH, "Draw a manual storm track", self.tool == MapTool::StormTrack).clicked() { action = Some(PaletteAction::Tool(MapTool::StormTrack)); }
                            if zeta_button(ui, ph::PENCIL_SIMPLE, "Draw on the map", self.tool == MapTool::Draw).clicked() { action = Some(PaletteAction::Tool(MapTool::Draw)); }
                            self.velocity_pin_menu(ui);
                            if self.storm_slots_menu(ui) { ui.close(); }
                        });

                        if let Some(gap) = comparison_gap {
                            ui.colored_label(accent, format!("Pane times differ by {}", humanize(gap)));
                        }
                        if let Some(next) = &next_velocity_cut { ui.weak(next); }
                        if !status.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(&status).size(11.0).weak()).wrap())
                                .on_hover_text(&status_hint);
                        }
                    });
            })
        } else {
            egui::Area::new(egui::Id::new("zeta_transport_compact"))
                .order(egui::Order::Middle)
                .constrain_to(self.chrome_rect)
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -18.0))
                .show(ctx, |ui| {
                    ui::style::zeta_glass(ui)
                        .show(ui, |ui| {
                            // Reserve both corner cards; additional pinned shortcuts wrap within the dock.
                            ui.set_max_width((map_width - if split { 560.0 } else { 48.0 })
                                .clamp(1.0, 760.0));
                            ui::style::zeta_controls(ui);
                            ui.horizontal_wrapped(|ui| {
                                if radar_visible {
                                    if zeta_button(ui, ph::SKIP_BACK, "Previous frame", false).clicked() { self.views[idx].timeline.step_cut(-1); }
                                    let playing = self.views[idx].timeline.playing;
                                    if zeta_button(ui, if playing { ph::PAUSE } else { ph::PLAY }, if playing { "Pause" } else { "Play" }, playing).clicked() { self.views[idx].timeline.toggle_play(); }
                                    if zeta_button(ui, ph::SKIP_FORWARD, "Next frame", false).clicked() { self.views[idx].timeline.step_cut(1); }
                                    ui.separator();
                                }
                                layout_choice = zeta_layout_menu(ui, self, &mut active_pane);
                                if let Some(shortcut) = self.transport_shortcuts(ui) { action = Some(shortcut); }
                                self.radar_opacity_menu(ui);
                                if let Some(gap) = comparison_gap {
                                    ui.colored_label(accent, format!("Δ {}", humanize(gap)))
                                        .on_hover_text("Radar pane observation times differ.");
                                }
                                egui::containers::menu::MenuButton::from_button(egui::Button::new("Tools")
                                    .min_size(egui::vec2(60.0, ui::style::zeta_control_height(ui))))
                                    .ui(ui, |ui| {
                                    for (label, selected, tool) in [
                                        ("Set chase location", self.tool == MapTool::Chase, MapTool::Chase),
                                        ("Inspect radar value", self.tool == MapTool::Interrogate, MapTool::Interrogate),
                                        ("Zoom to area", self.tool == MapTool::BoxZoom, MapTool::BoxZoom),
                                        ("Measure distance and bearing", self.tool == MapTool::Measure, MapTool::Measure),
                                        ("Draw a manual storm track", self.tool == MapTool::StormTrack, MapTool::StormTrack),
                                        ("Draw on the map", self.tool == MapTool::Draw, MapTool::Draw),
                                    ] {
                                        if ui.selectable_label(selected, label).named_toggle(label, selected).clicked() {
                                            action = Some(PaletteAction::Tool(tool)); ui.close();
                                        }
                                    }
                                    if self.velocity_pin_menu(ui) { ui.close(); }
                                    if self.storm_slots_menu(ui) { ui.close(); }
                                    if ui.button("Choose outlooks").clicked() { action = Some(PaletteAction::OpenOutlooks); ui.close(); }
                                    if ui.button("Layers").clicked() { show_layers = true; ui.close(); }
                                }).0.named("Map tools");
                                if zeta_button(ui, ph::SLIDERS_HORIZONTAL, "Full playback controls", false).clicked() { expanded = true; }
                            });
                            if self.views.len() > 1 {
                                ui.small(format!("Pane {} · Maps {} · Times {}", idx + 1,
                                    if self.link_cameras { "linked" } else { "independent" },
                                    if self.link_times { "linked" } else { "independent" }));
                            }
                            if !split {
                                ui.horizontal_wrapped(|ui| {
                                    let height = ui::style::zeta_control_height(ui);
                                    let _ = self.quick_radar_compare(ui, height);
                                    self.radar_comparison_status(ui, height);
                                });
                                if ui.add(egui::Button::new(format!("{mode} · {}", displayed_clock.as_deref().unwrap_or("No displayed scan"))).wrap())
                                    .named("Playback status — open full controls").on_hover_text(
                                        next_velocity_cut.as_ref().map_or_else(|| status_hint.clone(), |next| format!("{status_hint}\n{next}"))
                                    ).clicked() { expanded = true; }
                                ui.add(egui::Label::new(&status).wrap());
                                if let Some(next) = &next_velocity_cut { ui.weak(next); }
                                if displayed_clock.is_some() { ui.weak(format!("Now {current_clock}")); }
                            }
                        });
                })
        };
        if split && !was_expanded {
            let history = egui::Area::new(egui::Id::new("zeta_history_compact"))
                .order(egui::Order::Middle)
                .constrain_to(self.chrome_rect)
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -18.0))
                .show(ctx, |ui| {
                    let card = ui::style::zeta_glass(ui).show(ui, |ui| {
                        ui.set_width(228.0);
                        ui.set_min_height(ui::style::ZETA_CONTROL_HEIGHT);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            let color = if mode == "Live" { live_color } else { accent };
                            ui.label(egui::RichText::new(format!("● {mode}")).size(11.0).color(color));
                            ui.label(egui::RichText::new(displayed_clock.as_deref().unwrap_or("No displayed scan"))
                                .size(13.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(egui::RichText::new(ph::CARET_UP).size(12.0));
                                ui.label(egui::RichText::new(format!("{effective_loop} frames")).size(10.0).weak());
                            });
                        });
                        ui.add(egui::Label::new(egui::RichText::new(&status).size(11.0).weak()).wrap());
                        if let Some(next) = &next_velocity_cut { ui.weak(next); }
                        if displayed_clock.is_some() { ui.weak(format!("Now {current_clock}")); }
                    });
                    if card.response.interact(egui::Sense::click())
                        .named("Playback status — open full controls")
                        .on_hover_text(format!("{effective_loop} frames · {status_hint}"))
                        .clicked() { expanded = true; }
                });
            self.mobile_occlusion.push(history.response.rect);
            let product = egui::Area::new(egui::Id::new("zeta_product_compact"))
                .order(egui::Order::Middle)
                .constrain_to(self.chrome_rect)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -18.0))
                .show(ctx, |ui| {
                    ui::style::zeta_glass(ui).show(ui, |ui| {
                        ui.set_max_width(228.0);
                        ui::style::zeta_controls(ui);
                        let height = ui::style::zeta_control_height(ui);
                        let rail = if self.worldwide_view() {
                            None
                        } else {
                            self.quick_radar_compare(ui, height)
                        };
                        if let Some(rect) = rail {
                            self.tour_anchors.product = Some(rect);
                            self.radar_comparison_status(ui, height);
                        } else {
                            self.radar_product_controls(ui, true);
                        }
                    });
                });
            self.mobile_occlusion.push(product.response.rect);
        }
        ctx.data_mut(|d| d.insert_temp(expanded_id, expanded));
        if let Some(index) = warning_selection {
            self.open_warning_timeline_marker(&warning_markers[index], &statuses);
        }
        if let (Some(layer), Some(index)) = (active_mrms, mrms_seek) {
            if let Some(loop_state) = self.mrms_loops.iter_mut().find(|loop_state| loop_state.layer == layer) {
                loop_state.index = index;
                loop_state.follow_newest_history = false;
                loop_state.playing = false;
            }
            self.show_mrms_loop_frame(layer);
        } else if mrms_step != 0 {
            if let Some(layer) = active_mrms {
                if let Some(loop_state) = self.mrms_loops.iter_mut().find(|loop_state| loop_state.layer == layer) { loop_state.playing = false; }
                self.step_mrms_loop(layer, mrms_step, Instant::now());
            }
        }
        if mrms_boundary_step != 0 {
            if let Some(layer) = active_mrms {
                self.request_mrms_adjacent_window(layer, mrms_boundary_step, false);
            }
        }
        if mrms_toggle {
            if let Some(loop_state) = self.mrms_loops.iter_mut().find(|loop_state| Some(loop_state.layer) == active_mrms) {
                loop_state.playing = !loop_state.playing;
                loop_state.last_step = Instant::now();
            }
        }
        if let (Some(layer), Some(follow)) = (active_mrms, mrms_follow_change) {
            if let Some(loop_state) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) {
                loop_state.follow_through_archive = follow;
            }
        }
        if let (Some(layer), Some(reverse)) = (active_mrms, mrms_reverse_change) {
            if let Some(loop_state) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) {
                loop_state.reverse_playback = reverse;
                loop_state.last_step = Instant::now();
            }
        }
        if let (Some(layer), Some(at)) = (active_mrms, mrms_archive_request) {
            if let Some(loop_state) = self.mrms_loops.iter_mut().find(|state| state.layer == layer) {
                loop_state.requested_at = at;
                loop_state.follow_from = None;
                loop_state.backward_from = None;
                if at.is_none() { loop_state.follow_through_archive = false; }
                loop_state.playing = false;
                loop_state.error = None;
                loop_state.loading = true;
            }
            self.fields.entry(layer).or_default().last_fetch = None;
        }
        self.settings.live_loop_frames = loop_frames;
        self.settings.live_loop_minutes = loop_minutes;
        #[cfg(target_arch = "wasm32")]
        { self.settings.web_radar_memory_mib = radar_memory_mib; }
        if was_cut_playback && !self.views[idx].timeline.cut_playback {
            self.views[idx].cut_selection = None;
        }
        if let Some(action) = action {
            self.apply_palette(action, ctx);
        }
        if show_layers {
            self.panel_open = true;
            self.panel_section = PanelSection::Overlays;
            self.show_alert_panel = false;
            self.sidebar_focus_search = false;
            self.layers_query.clear();
            self.drawer.show_search();
            ctx.data_mut(|d| {
                d.remove::<Option<&'static str>>(egui::Id::new("panel_settings_page"));
                d.insert_temp(egui::Id::new(super::clearview::HOME_KEY), false);
                d.insert_temp(egui::Id::new("context_all_controls"), false);
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            if save_pack {
                self.save_offline_pack(ctx);
            }
            if let Some(pack) = load_pack {
                self.load_offline_pack(pack);
            }
        }
        self.mobile_occlusion.push(area.response.rect);
        self.tour_anchors.timeline = Some(area.response.rect);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("corner_scrubber_rect"), area.response.rect));
        let after = (
            self.views[idx].timeline.playhead,
            self.views[idx].timeline.playing,
            self.views[idx].timeline.following,
        );
        if before != after {
            self.record_interaction("timeline_transport");
        }
        if active_pane < self.views.len() { self.active = active_pane; }
        match layout_choice {
            Some(ZetaLayoutChoice::Radar) => self.return_to_radar(ctx),
            Some(ZetaLayoutChoice::Worldwide) => self.open_worldwide_radar(ctx),
            Some(ZetaLayoutChoice::Workspace(index)) => self.activate_workspace_view(index, ctx),
            Some(ZetaLayoutChoice::Panes(count)) => {
                self.compare_radar_products(count, ctx);
            }
            None => {}
        }
    }

    fn transport_shortcuts(&mut self, ui: &mut egui::Ui) -> Option<PaletteAction> {
        type Pinned = (Vec<String>, [bool; Moment::ALL.len()], Vec<PaletteEntry>);
        let cache_id = ui.id().with("toolbar_shortcuts");
        let have = self.available_moments();
        let cached = ui.data_mut(|data| data.get_temp::<Pinned>(cache_id));
        let pinned = match cached {
            Some((keys, moments, entries)) if keys == self.settings.compact_shortcuts && moments == have => entries,
            _ => {
                let catalog = self.palette_entries();
                let entries: Vec<_> = normalized_shortcuts(&self.settings.compact_shortcuts, &catalog).iter()
                    .filter_map(|key| catalog.iter().find(|entry| shortcut_key(entry.action).as_ref() == Some(key)).cloned()).collect();
                ui.data_mut(|data| data.insert_temp(cache_id, (self.settings.compact_shortcuts.clone(), have, entries.clone())));
                entries
            }
        };
        let mut action = None;
        for entry in &pinned {
            let on = match entry.action {
                PaletteAction::SetMoment(moment, relative) => self.views[self.active].moment == moment
                    && (moment != Moment::Velocity || self.views[self.active].srv == relative),
                PaletteAction::ToggleField(layer) => self.views[self.active].fields_on.contains(&layer),
                PaletteAction::OpenOutlooks => self.filters.outlook_day != 0,
                PaletteAction::ToggleOverlay(overlay) => *self.overlay_flag(overlay),
                PaletteAction::Tool(tool) => self.tool == tool,
                PaletteAction::OpenWindow(AppWindow::Markers) => self.marker_window.open,
                _ => false,
            };
            let label = shortcut_label(entry);
            if ui::style::zeta_chip(ui, &label, 56.0, on)
                .named_toggle(&entry.label, on).on_hover_text(entry.desc).clicked() {
                action = Some(entry.action);
            }
        }
        let mut changed = false;
        let pin_size = ui::style::zeta_control_height(ui);
        egui::containers::menu::MenuButton::from_button(egui::Button::new(egui_phosphor::regular::PUSH_PIN)
            .min_size(egui::vec2(pin_size, pin_size))).ui(ui, |ui| {
            let entries = self.palette_entries();
            let mut choices: Vec<_> = entries.iter().filter(|entry| shortcut_key(entry.action).is_some()).collect();
            choices.sort_by_key(|entry| (!entry.favorite, !entry.common));
            let mut seen = std::collections::HashSet::new();
            choices.retain(|entry| seen.insert(shortcut_key(entry.action)));
            ui.set_max_width(330.0);
            ui.strong("Toolbar shortcuts");
            ui.weak("Choose up to four. Your starred products appear first.");
            let keys = normalized_shortcuts(&self.settings.compact_shortcuts, &entries);
            let mut selected = keys.clone();
            for (index, key) in keys.iter().enumerate() {
                let label = entries.iter().find(|entry| shortcut_key(entry.action).as_ref() == Some(key))
                    .map(|entry| entry.label.clone()).unwrap_or_else(|| {
                        let (moment, relative) = shortcut_moment(key).expect("normalized product");
                        format!("{} · unavailable at this site", if relative { "SRV" } else { moment.short_name() })
                    });
                ui.horizontal(|ui| {
                    if ui.add_enabled(index > 0, egui::Button::new("↑")).on_hover_text("Move shortcut left").clicked() {
                        selected.swap(index, index - 1);
                        changed = true;
                    }
                    if ui.button("×").on_hover_text("Unpin shortcut").clicked() {
                        selected.retain(|saved| saved != key);
                        changed = true;
                    }
                    ui.label(label);
                });
            }
            ui.separator();
            let search_id = ui.id().with("shortcut_search");
            let mut search = ui.data_mut(|data| data.get_temp::<String>(search_id).unwrap_or_default());
            ui.add(egui::TextEdit::singleline(&mut search).hint_text("Find a product or tool"));
            let query = search.to_lowercase();
            ui.data_mut(|data| data.insert_temp(search_id, search));
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for entry in choices.iter().filter(|entry| query.is_empty() || entry.label.to_lowercase().contains(&query)) {
                    let key = shortcut_key(entry.action).expect("filtered shortcut");
                    let mut pinned = selected.contains(&key);
                    let response = ui.add_enabled(pinned || selected.len() < 4,
                        egui::Checkbox::new(&mut pinned, format!("{}{}", if entry.favorite { "★ " } else { "" }, entry.label)))
                        .on_hover_text(entry.desc);
                    ui::a11y::record_target(&response, &format!("Pin toolbar shortcut: {}", entry.label));
                    if response.changed() {
                        if pinned { selected.push(key); } else { selected.retain(|saved| saved != &key); }
                        changed = true;
                    }
                }
            });
            if ui.button("Reset to MRMS + SPC").clicked() {
                selected = crate::settings::default_compact_shortcuts();
                changed = true;
            }
            if changed { self.settings.compact_shortcuts = selected; }
        }).0.named("Customize toolbar shortcuts").on_hover_text("Pin your favorite products and tools");
        if changed { self.request_settings_save(); }
        action
    }
}


fn shortcut_key(action: PaletteAction) -> Option<String> {
    match action {
        PaletteAction::SetMoment(moment, relative) => Some(radar_favorite_id(moment, relative)),
        PaletteAction::ToggleField(layer) => Some(layer.stable_id().into()),
        PaletteAction::OpenOutlooks => Some("outlooks".into()),
        PaletteAction::ToggleOverlay(overlay) => serde_json::to_string(&overlay).ok().map(|key| format!("overlay:{key}")),
        PaletteAction::Tool(tool) => serde_json::to_string(&tool).ok().map(|key| format!("tool:{key}")),
        PaletteAction::OpenWindow(AppWindow::Markers) => Some("places".into()),
        _ => None,
    }
}

fn shortcut_moment(key: &str) -> Option<(Moment, bool)> {
    Moment::ALL.iter().copied().flat_map(|moment| [(moment, false), (moment, true)])
        .find(|(moment, relative)| (!relative || *moment == Moment::Velocity) && radar_favorite_id(*moment, *relative) == key)
}

fn normalized_shortcuts(keys: &[String], entries: &[PaletteEntry]) -> Vec<String> {
    let mut selected = Vec::new();
    for key in keys {
        if selected.len() == 4 { break; }
        if !selected.contains(key) && (shortcut_moment(key).is_some()
            || entries.iter().any(|entry| shortcut_key(entry.action).as_ref() == Some(key))) {
            selected.push(key.clone());
        }
    }
    selected
}

fn shortcut_label(entry: &PaletteEntry) -> String {
    match entry.action {
        PaletteAction::ToggleField(crate::render::FieldLayer::Mrms) => "MRMS".into(),
        PaletteAction::OpenOutlooks => "SPC".into(),
        PaletteAction::SetMoment(moment, relative) => if relative { "SRV".into() } else { moment.short_name().into() },
        _ => {
            let mut label: String = entry.label.chars().take(14).collect();
            if entry.label.chars().count() > 14 { label.push('…'); }
            label
        }
    }
}
enum ZetaLayoutChoice { Radar, Worldwide, Workspace(usize), Panes(usize) }

fn zeta_layout_menu(ui: &mut egui::Ui, app: &mut HookEchoApp, active: &mut usize) -> Option<ZetaLayoutChoice> {
    use egui_phosphor::regular as ph;
    let active_workspace = app.active_workspace.as_deref();
    let analyst_open = app.analyst_open;
    let pane_count = app.views.len();
    let workspaces = &app.settings.workspaces;
    let link_maps = &mut app.link_cameras;
    let link_times = &mut app.link_times;
    let mut choice = None;
    egui::containers::menu::MenuButton::from_button(egui::Button::new(
        egui::RichText::new(format!("{} Layout", ph::SQUARES_FOUR)).size(13.0),
    ).min_size(egui::vec2(88.0, ui::style::zeta_control_height(ui))))
    .config(egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
    .ui(ui, |ui| {
        ui.set_min_width(220.0);
        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 80.0).max(180.0)).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        ui.strong("Map layout");
        if ui.selectable_label(!analyst_open && active_workspace.is_none(), "Radar")
            .named("Single radar layout").clicked() { choice = Some(ZetaLayoutChoice::Radar); ui.close(); }
        if ui.selectable_label(active_workspace == Some("Worldwide radar"), "Worldwide radar")
            .named("Worldwide radar layout").clicked() { choice = Some(ZetaLayoutChoice::Worldwide); ui.close(); }
        for name in ["Chase", "National overview", "Analysis"] {
            if let Some(index) = workspaces.iter().position(|ws| ws.name == name) {
                if ui.selectable_label(active_workspace == Some(name), name)
                    .named(name).clicked() { choice = Some(ZetaLayoutChoice::Workspace(index)); ui.close(); }
            }
        }
        ui.separator();
        ui.label("Panes");
        for count in [1, 2, 4] {
            if ui.selectable_label(pane_count == count, format!("{count} pane{}", if count == 1 { "" } else { "s" }))
                .named(&format!("Show {count} map panes")).clicked() {
                choice = Some(if count == 1 { ZetaLayoutChoice::Radar } else { ZetaLayoutChoice::Panes(count) });
                ui.close();
            }
        }
        if pane_count > 1 {
            ui.separator();
            ui.label("Active pane");
            ui.horizontal_wrapped(|ui| {
                for index in 0..pane_count {
                    ui.selectable_value(active, index, format!("Pane {}", index + 1));
                }
            });
            ui.checkbox(link_maps, "Link map positions");
            let times_linked = *link_times;
            ui.checkbox(link_times, "Link timelines").named_toggle("Link timelines", times_linked);
            ui.weak("Product controls apply to the active pane.");
        }
        });
    }).0.named("Choose map layout and pane count");
    choice
}

#[inline(never)]
fn scan_timestamp(time: Option<chrono::DateTime<Utc>>) -> String {
    time.map_or_else(|| "unavailable".into(), |time| time.to_rfc3339())
}

fn radar_playback_mode(following: bool, playing: bool, at_latest: bool, displayed: Option<chrono::DateTime<Utc>>, now: chrono::DateTime<Utc>) -> &'static str {
    let Some(displayed) = displayed else { return "Waiting"; };
    if !following { "History" }
    else if playing { "Loop" }
    else if !at_latest { "Paused" }
    else if (now - displayed).num_seconds() >= 900 { "Stale" }
    else { "Live" }
}

#[inline(never)]
fn zeta_button(ui: &mut egui::Ui, glyph: &str, label: &str, active: bool) -> egui::Response {
    let size = ui::style::zeta_control_height(ui);
    ui.add_sized(
        [size, size],
        egui::Button::new(egui::RichText::new(glyph).size(18.0).color(if active {
            if ui.visuals().dark_mode { egui::Color32::from_rgb(255, 190, 42) }
            else { egui::Color32::from_rgb(134, 79, 0) }
        } else {
            ui.visuals().text_color()
        }))
        .fill(if active {
            egui::Color32::from_rgba_unmultiplied(182, 126, 22, 40)
        } else {
            ui.visuals().widgets.inactive.weak_bg_fill
        })
        .stroke(if active { egui::Stroke::new(1.0, egui::Color32::from_rgb(166, 128, 46)) }
            else { ui.visuals().widgets.inactive.bg_stroke })
        .corner_radius(9.0),
    )
    .named_toggle(label, active)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_mode_describes_displayed_frame_not_newest_received_cut() {
        let now = Utc::now();
        let old = Some(now - chrono::Duration::minutes(20));
        assert_eq!(radar_playback_mode(true, false, true, old, now), "Stale");
        assert_eq!(radar_playback_mode(true, true, true, old, now), "Loop");
        assert_eq!(radar_playback_mode(false, false, true, Some(now), now), "History");
        assert_eq!(radar_playback_mode(true, false, true, None, now), "Waiting");
        assert_eq!(radar_playback_mode(true, false, true, Some(now), now), "Live");
        assert_eq!(radar_playback_mode(true, false, false, Some(now - chrono::Duration::minutes(5)), now), "Paused");
    }


    #[test]
    fn toolbar_defaults_roundtrip_and_unknown_shortcuts_do_not_execute() {
        let settings: crate::settings::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.compact_shortcuts, crate::settings::default_compact_shortcuts());
        let mut entries = Vec::new();
        for action in [
            PaletteAction::ToggleField(crate::render::FieldLayer::Mrms),
            PaletteAction::OpenOutlooks,
            PaletteAction::SetMoment(Moment::Velocity, false),
            PaletteAction::Tool(MapTool::Measure),
            PaletteAction::Tool(MapTool::Draw),
        ] {
            entries.push(PaletteEntry {
                label: "Test".into(), category: "Tools", action, on: None, desc: "",
                common: true, key: None, health: None, favorite: false, recent: None,
            });
        }
        let defaults = normalized_shortcuts(&settings.compact_shortcuts, &entries);
        assert_eq!(defaults, settings.compact_shortcuts);
        let mut keys = vec!["unknown".into(), defaults[0].clone(), defaults[0].clone()];
        keys.extend(entries.iter().filter_map(|entry| shortcut_key(entry.action)));
        let selected = normalized_shortcuts(&keys, &entries);
        assert_eq!(selected.len(), 4);
        assert_eq!(selected[0], defaults[0]);
        assert!(!selected.contains(&"unknown".into()));
        assert!(shortcut_key(PaletteAction::Reload).is_none());
        assert!(shortcut_key(PaletteAction::ApplyWorkspace(0)).is_none());
        let settings = crate::settings::Settings { compact_shortcuts: selected.clone(), ..settings };
        let restored: crate::settings::Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.compact_shortcuts, selected);
        assert!(normalized_shortcuts(&[], &entries).is_empty());
        let product = radar_favorite_id(Moment::Reflectivity, false);
        let stored = vec![product.clone(), "outlooks".into()];
        assert_eq!(normalized_shortcuts(&stored, &entries), stored,
            "editing shortcuts at a site without a pinned product must retain that product");
    }

    #[test]
    fn desktop_transport_icons_and_labels_share_height_without_cramping_text() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1464.0, 1029.0))), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            ui::style::zeta_controls(ui);
            ui.horizontal(|ui| {
                let icon = zeta_button(ui, "▶", "Play", false);
                let mrms = ui::style::zeta_chip(ui, "MRMS", 56.0, false);
                let spc = ui::style::zeta_chip(ui, "SPC", 56.0, true);
                assert_eq!(icon.rect.height(), 36.0);
                assert_eq!(mrms.rect.height(), icon.rect.height());
                assert_eq!(spc.rect.height(), icon.rect.height());
                assert!(mrms.rect.width() >= 56.0);
                assert!((mrms.rect.left() - icon.rect.right() - 6.0).abs() < 0.01);
                assert!((spc.rect.left() - mrms.rect.right() - 6.0).abs() < 0.01);
            });
        });
    }

    #[test]
    fn compact_tool_buttons_have_touch_sized_hit_areas() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(390.0, 844.0))), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| {
            let response = zeta_button(ui, "▶", "Play", false);
            assert!(response.rect.width() >= 44.0 && response.rect.height() >= 44.0);
        });
    }
}
