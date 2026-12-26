use super::*;

impl HookEchoApp {
    /// Start a loop export (GIF or MP4): rewind the active timeline and capture every frame.
    pub(super) fn start_loop_export(&mut self, format: crate::loopexport::LoopFormat) {
        if self.loop_export.is_some() || self.loop_encoding.is_some() { return; }
        if !self.views[self.active].show_radar {
            self.toast(ToastKind::Info, "Turn on radar to export a radar loop");
            return;
        }
        use crate::loopexport::LoopFormat;
        let (name, ext) = match format {
            LoopFormat::Gif => ("hookecho-loop.gif", "gif"),
            LoopFormat::Mp4 => ("hookecho-loop.mp4", "mp4"),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let Some(path) = crate::dialog::save_path(name, ext) else { return; };
        #[cfg(target_arch = "wasm32")]
        let path = std::path::PathBuf::from(name);
        #[cfg(target_arch = "wasm32")]
        let _ = ext;
        let v = &mut self.views[self.active];
        let targets = v.timeline.export_frames();
        let slots = targets.len();
        if slots == 0 {
            log::warn!("loop export: no timeline frames");
            self.toast(
                ToastKind::Info,
                "Nothing to export — no frames in the timeline yet",
            );
            return;
        }
        let speed = v.timeline.speed;
        let (lon, lat) =
            crate::render::mercator::world_to_lonlat(v.camera.center.0, v.camera.center.1);
        let cursor = v.timeline.begin_export();
        let prior_cut = v.recovery_cut.take().or_else(|| {
            Some(crate::view::RecoveryCut {
                site: v.site.clone(),
                volume_ms: v.volume.as_ref()?.time.timestamp_millis(),
                selection: v.cut_selection?,
            })
        });
        v.cut_selection = None;
        self.loop_export = Some(LoopExport {
            aspect: self.studio_aspect,
            view_index: self.active,
            dest: path,
            format,
            cursor,
            prior_cut,
            targets,
            frames: Vec::with_capacity(slots),
            capture_dimensions: None,
            remaining: slots,
            requested_count: slots,
            wait_started: wxdata::clock::Instant::now(),
            capturing: false,
            fps: speed,
            site: v.site.clone(),
            product: v
                .custom_product
                .clone()
                .unwrap_or_else(|| v.moment.short_name().to_string()),
            units: v.moment.units(),
            tilt: v.tilt,
            center: [lon, lat],
            zoom: v.camera.zoom,
            sources: Vec::with_capacity(slots),
        });
    }

    /// Advance the loop export: wait for the stepped radar to settle, then request a screenshot.
    pub(super) fn drive_loop_export(&mut self, ctx: &egui::Context) {
        if self.loop_export.as_ref().is_some_and(|le| {
            let view = &self.views[self.active];
            le.view_index != self.active || !view.show_radar || le.site != view.site
                || le.cursor.date != view.timeline.date
                || le.product != view.custom_product.as_deref().unwrap_or_else(|| view.moment.short_name())
        }) {
            self.cancel_loop_export();
            return;
        }
        let Some(le) = &mut self.loop_export else {
            return;
        };
        let wait = std::time::Duration::from_millis(50);
        let expired = le.wait_started.elapsed() >= std::time::Duration::from_secs(30);
        if le.capturing {
            if expired {
                self.cancel_loop_export();
                self.toast(ToastKind::Error, "Loop capture timed out");
            } else {
                ctx.request_repaint_after(wait);
            }
            return;
        }
        let source = &le.targets[le.requested_count - le.remaining];
        let view = &mut self.views[self.active];
        let index = if view.timeline.current().is_some_and(|frame| frame.name() == source) {
            Some(view.timeline.playhead)
        } else {
            view.timeline.frames.iter().position(|frame| frame.name() == source)
        };
        if let Some(index) = index {
            if view.timeline.playhead != index || view.timeline.following || view.timeline.playing {
                view.timeline.playhead = index;
                view.timeline.following = false;
                view.timeline.playing = false;
                ctx.request_repaint();
            }
        }
        let token = self.pane_upload_tokens.get(&self.active).copied().unwrap_or(0);
        let painted = crate::gpu_metrics::painted_tokens().get(self.active).copied().unwrap_or(0);
        if !expired && index.is_some() && self.screenshot_pending.is_none() && self.share_card.is_none()
            && radar_frame_painted(view, self.pane_shown.get(&self.active), token, painted)
        {
            let source = source.clone();
            le.capturing = true;
            self.request_capture(ctx, ShotDest::Loop { source, token, request: egui::UserData::new(()) });
            return;
        }
        if expired || index.is_none() || view.failed_frame.as_deref() == Some(source) {
            log::warn!("loop export skipped unpainted radar frame: {source}");
            le.remaining -= 1;
            if le.remaining == 0 {
                self.finish_loop_export(ctx);
                return;
            }
            le.wait_started = wxdata::clock::Instant::now();
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(wait);
        }
    }

    /// Record one captured loop frame; step to the next, or finish + encode the GIF.
    fn record_loop_frame(&mut self, ctx: &egui::Context, image: &egui::ColorImage, source: String, token: u64) {
        // Screenshot events arrive before drive_loop_export runs. If the user switched
        // panes while a capture was in flight, do not append that pane's image to this clip.
        if self.loop_export.as_ref().is_some_and(|le| le.view_index != self.active) {
            self.cancel_loop_export();
            return;
        }
        let Some(le) = &mut self.loop_export else { return; };
        le.capturing = false;
        // The backend returns the screenshot on the next update. Reject a different sweep
        // painted during capture, including while the share caption was being laid out.
        let view = &self.views[self.active];
        if le.site != view.site || le.cursor.date != view.timeline.date
            || le.product != view.custom_product.as_deref().unwrap_or_else(|| view.moment.short_name())
            || source != le.targets[le.requested_count - le.remaining]
            || !frame_result_is_current(&view.timeline, &source)
            || self.pane_upload_tokens.get(&self.active) != Some(&token)
            || crate::gpu_metrics::painted_tokens().get(self.active) != Some(&token)
        {
            ctx.request_repaint();
            return;
        }
        let (w, h) = (image.size[0] as u32, image.size[1] as u32);
        let dimensions = match le.capture_dimensions {
            Some((original, dimensions)) if original == (w, h) => Ok(dimensions),
            Some(_) => Err(anyhow::anyhow!("The viewport changed size during export; try again")),
            None => crate::loopexport::studio_dimensions(w, h, le.requested_count, cfg!(target_arch = "wasm32"), le.aspect),
        }.and_then(|dimensions| {
            crate::loopexport::validate_capture_bytes(dimensions.0, dimensions.1, le.frames.len() + 1, cfg!(target_arch = "wasm32"))?;
            Ok(dimensions)
        });
        let (width, height) = match dimensions {
            Ok(dimensions) => dimensions,
            Err(error) => {
                self.cancel_loop_export();
                self.toast(ToastKind::Error, format!("Loop export failed: {error}"));
                return;
            }
        };
        le.capture_dimensions = Some(((w, h), (width, height)));
        // Sample directly into the bounded image; a full-resolution intermediate doubles peak memory.
        let (left, top, iw, ih) = crate::loopexport::fit_frame(w, h, width, height);
        let img = image::RgbaImage::from_fn(width, height, |x, y| {
            if x < left || y < top || x >= left + iw || y >= top + ih {
                return image::Rgba([9, 18, 28, 255]);
            }
            let sx = (x - left) as usize * image.size[0] / iw as usize;
            let sy = (y - top) as usize * image.size[1] / ih as usize;
            let px = image.pixels[sy * image.size[0] + sx];
            image::Rgba([px.r(), px.g(), px.b(), px.a()])
        });
        le.frames.push(img);
        le.sources.push(source);
        le.remaining -= 1;
        if le.remaining > 0 {
            le.wait_started = wxdata::clock::Instant::now();
        } else {
            self.finish_loop_export(ctx);
        }
    }

    fn finish_loop_export(&mut self, ctx: &egui::Context) {
        let mut le = self.loop_export.take().unwrap();
        self.restore_loop_timeline(&mut le);
        if le.frames.is_empty() {
            self.toast(ToastKind::Error, "Loop export failed: no radar frames were available");
            return;
        }
        let total = le.frames.len();
        let control = crate::loopexport::ExportControl::default();
        let tx = self.loop_encode_tx.clone();
        let repaint = ctx.clone();
        #[cfg(target_arch = "wasm32")]
        {
            match crate::loopexport::begin_browser_export(le.frames, le.fps, le.format, control.clone()) {
                Ok(job) => {
                    self.loop_encoding = Some(LoopEncoding { control, total, cancel_browser: job.cancel.clone() });
                    wasm_bindgen_futures::spawn_local(async move {
                        let outcome = wasm_bindgen_futures::JsFuture::from(job.promise.clone()).await
                            .map(|value| value.as_string().unwrap_or_else(|| "Loop ready to save".to_string()))
                            .map_err(|error| {
                                error.as_string().or_else(|| js_sys::Reflect::get(&error, &"message".into()).ok()?.as_string())
                                    .unwrap_or_else(|| format!("{error:?}"))
                            });
                        drop(job);
                        let _ = tx.send(outcome);
                        repaint.request_repaint();
                    });
                }
                Err(error) => self.toast(ToastKind::Error, format!("Loop export failed: {error}")),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.loop_encoding = Some(LoopEncoding { control: control.clone(), total, dest: le.dest.clone() });
            self.spawner.spawn_blocking(move || {
                let result = crate::loopexport::encode_export(&le.frames, le.format, &le.dest,
                    &crate::loopexport::Manifest {
                        site: le.site.as_deref(), product: &le.product, units: le.units, tilt: le.tilt,
                        fps: le.fps, center: le.center, zoom: le.zoom,
                    }, &le.sources, &control)
                    .map(|()| if total == le.requested_count {
                        format!("Loop saved ({total} frames)")
                    } else {
                        format!("Loop saved ({total} of {} frames; unavailable scans skipped)", le.requested_count)
                    }).map_err(|error| error.to_string());
                let _ = tx.send(result);
                repaint.request_repaint();
            });
        }
    }

    fn restore_loop_timeline(&mut self, le: &mut LoopExport) {
        let Some(view) = self.views.get_mut(le.view_index) else { return; };
        if view.site != le.site || view.timeline.date != le.cursor.date {
            return;
        }
        le.cursor.restore(&mut view.timeline);
        if le.product == view.custom_product.as_deref().unwrap_or_else(|| view.moment.short_name()) {
            view.tilt = le.tilt;
            if let Some(cut) = le.prior_cut.take() {
                if view.volume.as_ref().is_some_and(|vol| vol.time.timestamp_millis() == cut.volume_ms) {
                    view.cut_selection = Some(cut.selection);
                } else {
                    view.recovery_cut = Some(cut);
                }
            }
        }
    }

    pub(super) fn cancel_loop_export(&mut self) {
        if let Some(encoding) = &self.loop_encoding {
            encoding.control.cancel();
            #[cfg(target_arch = "wasm32")]
            let _ = encoding.cancel_browser.call0(&wasm_bindgen::JsValue::UNDEFINED);
            return;
        }
        let Some(mut le) = self.loop_export.take() else { return; };
        self.restore_loop_timeline(&mut le);
        if matches!(self.screenshot_pending.as_ref(), Some(ShotDest::Loop { .. })) {
            self.screenshot_pending = None;
        }
        if matches!(self.share_card.as_ref(), Some((ShotDest::Loop { .. }, _))) {
            self.share_card = None;
            self.share_card_capture_frames = 0;
        }
        self.toast(ToastKind::Info, "Loop export cancelled");
    }

    pub(super) fn loop_export_progress(&mut self, ctx: &egui::Context) {
        // Screenshots are the source frames for the export. Hide this control while a
        // screenshot is pending so the progress UI never becomes part of the image.
        let (done, total, label, cancelling) = if let Some(le) = &self.loop_export {
            if le.capturing { return; }
            (le.requested_count.saturating_sub(le.remaining), le.requested_count, "Capturing radar loop", false)
        } else if let Some(encoding) = &self.loop_encoding {
            ctx.request_repaint_after(Duration::from_millis(100));
            (encoding.control.completed(), encoding.total, "Encoding radar loop", encoding.control.is_cancelled())
        } else { return; };
        let fraction = done as f32 / total.max(1) as f32;
        let mut cancel = false;
        egui::Area::new(egui::Id::new("loop_export_progress"))
            .order(egui::Order::Tooltip)
            .fade_in(false)
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(16.0, -16.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(9, 23, 39))
                    .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(95, 159, 218)))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.label(format!("{label} · {done}/{total} scans"));
                        ui.add(egui::ProgressBar::new(fraction).desired_width(220.0));
                        cancel = ui.add_enabled(!cancelling, egui::Button::new(if cancelling { "Cancelling…" } else { "Cancel export" })).clicked();
                    });
            });
        if cancel { self.cancel_loop_export(); }
    }

    pub(super) fn poll_loop_encoding(&mut self) {
        if let Ok(result) = self.loop_encode_rx.try_recv() {
            let Some(encoding) = self.loop_encoding.take() else { return; };
            #[cfg(not(target_arch = "wasm32"))]
            let result = result.and_then(|message| crate::dialog::finish_save(&encoding.dest).map(|_| message));
            #[cfg(target_arch = "wasm32")]
            let _ = encoding;
            match result {
                Ok(message) => self.toast(ToastKind::Success, message),
                Err(error) if error == "Loop export cancelled" => self.toast(ToastKind::Info, error),
                Err(error) => self.toast(ToastKind::Error, format!("Loop export failed: {error}")),
            }
        }
    }

    /// A warning asked for a radar picture: take one, as long as nothing else is mid-capture.
    ///
    /// Deliberately the live view rather than a headless render — it is the picture the user is
    /// looking at, product, overlays, zoom and all, and it costs one frame instead of a second
    /// render path. Skipped on Android, where the alert path runs in a service with no surface.
    pub(super) fn drive_snapshot_push(&mut self, ctx: &egui::Context) {
        if self.snapshot_push.is_none()
            || self.screenshot_pending.is_some()
            || self.share_card.is_some()
            || cfg!(target_os = "android")
        {
            return;
        }
        let title = self.snapshot_push.take().expect("checked above");
        self.request_capture(ctx, ShotDest::Push(title));
    }

    /// PUT a captured frame to the user's ntfy topic as an attachment.
    fn push_snapshot(&self, topic: String, title: String, image: &egui::ColorImage) {
        if topic.is_empty() {
            return;
        }
        let (w, h) = (image.size[0] as u32, image.size[1] as u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for px in &image.pixels {
            rgba.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
        }
        let mut png = std::io::Cursor::new(Vec::new());
        if let Err(e) = image::write_buffer_with_format(
            &mut png,
            &rgba,
            w,
            h,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        ) {
            log::warn!("alert snapshot encode failed: {e}");
            return;
        }
        let body = png.into_inner();
        // ntfy caps attachments (a few MB on the public server); a screen-sized PNG is well under,
        // but say so in the log rather than wondering why nothing arrived.
        log::debug!("pushing alert snapshot: {} KiB", body.len() / 1024);
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let res = http
                .put(format!("https://ntfy.sh/{topic}"))
                .header("Title", title)
                .header("Filename", "radar.png")
                .body(body)
                .send()
                .await;
            if let Err(e) = res.and_then(reqwest::Response::error_for_status) {
                log::warn!("ntfy snapshot push failed: {}", e.without_url());
            }
        });
    }

    /// Ask the viewport for an image, `dest` decides where it lands.
    ///
    /// With the share card on, the request waits two frames while [`share_card_footer`] draws the
    /// caption band, so the capture contains it.
    ///
    /// ponytail: the caption is drawn by egui into the frame rather than composited into the
    /// pixels afterwards — text layout, fonts and the theme are already solved here, and
    /// compositing them onto a raw RGBA buffer is a rasterizer we would have to grow.
    pub(super) fn request_capture(&mut self, ctx: &egui::Context, dest: ShotDest) {
        if self.settings.share_card {
            // Two frames: one to lay the band out, one to be sure it is on screen when the
            // viewport grabs the image.
            self.share_card = Some((dest, 2));
            ctx.request_repaint();
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(dest.capture_data()));
            self.screenshot_pending = Some(dest);
        }
    }

    /// The share card: a caption beneath the header naming what the picture shows,
    /// drawn only on the frames a capture is waiting for. A radar screenshot with no site, product
    /// or time on it is a pretty picture; this is the difference between that and a report.
    pub(super) fn share_card_footer(&mut self, ctx: &egui::Context) {
        if self.share_card.is_none() && self.share_card_capture_frames == 0 {
            return;
        }
        self.share_card_capture_frames = self.share_card_capture_frames.saturating_sub(1);
        let fire = if let Some((_, frames)) = &mut self.share_card {
            *frames = frames.saturating_sub(1);
            *frames == 0
        } else {
            false
        };

        if self.views.len() > 1 && !self.analysis_focused()
            && !chrome::compact(ctx)
            && self.pane_bounds.len() == self.views.len()
        {
            self.draw_multi_share_cards(ctx);
        } else {
            self.draw_single_share_card(ctx);
        }

        if !self.settings.broadcast_branding.trim().is_empty() {
            egui::Area::new(egui::Id::new("studio-credit"))
                .order(egui::Order::Tooltip)
                .fade_in(false)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12., -68.))
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(self.settings.broadcast_branding.trim())
                            .size(16.)
                            .strong()
                            .color(egui::Color32::WHITE)
                            .background_color(egui::Color32::from_rgb(9, 23, 39)),
                    );
                });
        }
        if fire {
            // Keep drawing the footer until the backend returns the captured frame.
            let (dest, _) = self.share_card.take().expect("checked above");
            self.share_card_capture_frames = 5;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(dest.capture_data()));
            self.screenshot_pending = Some(dest);
        }
        ctx.request_repaint();
    }

    fn draw_single_share_card(&self, ctx: &egui::Context) {
        let v = &self.views[self.active];
        let site = v.displayed_station().or(v.site.as_deref())
            .unwrap_or("no site").to_string();
        let product = v.custom_product.clone().unwrap_or_else(|| crate::products::info(v.moment).name.to_string());
        let time = v
            .presented_time()
            .map(|time| crate::timefmt::fmt_date_clock(time, self.active_tz()))
            .unwrap_or_default();
        let source = v.displayed_station().or(v.site.as_deref())
            .and_then(data_attribution)
            .unwrap_or("Radar data: NOAA/NWS");
        let accent = crate::theme::accent(self.settings.theme);
        let logo = crate::icon::texture(ctx, 64);
        // The classic Views menu occupies the upper-left corner in exported frames. Keep the
        // caption beside it so the site, time and source remain readable after GIF downscaling.
        let caption_x = if self.chrome_rect.width() >= 760.0 { 236.0 } else { 16.0 };
        egui::Area::new(egui::Id::new("share_card"))
            // Export capture arrives within a couple of frames. The default Area fade-in
            // leaves the card translucent at that point, especially after GIF quantization.
            .order(egui::Order::Tooltip)
            .fade_in(false)
            .constrain_to(self.chrome_rect)
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(caption_x, 88.0))
            .show(ctx, |ui| {
                // GIF's 256-colour palette makes translucent, anti-aliased type disappear
                // against detailed radar. A solid branded card survives that reduction.
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(9, 23, 39))
                    .stroke(egui::Stroke::new(1.5, egui::Color32::from_rgb(95, 159, 218)))
                    .corner_radius(9.0)
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(&site)
                                .size(16.0)
                                .strong()
                                .color(accent),
                        );
                        let mut line = product;
                        if !time.is_empty() {
                            line.push_str(" · ");
                            line.push_str(&time);
                        }
                        ui.label(
                            egui::RichText::new(line)
                                .size(16.0)
                                .strong()
                                .color(egui::Color32::from_gray(238)),
                        );
                    });
                    ui.horizontal(|ui| {
                        // The mark rides with the caption when a shared loop leaves the app.
                        ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(18.0, 18.0)));
                        ui.label(egui::RichText::new(format!("HookEcho · {source}"))
                            .size(13.0).color(egui::Color32::from_gray(230)));
                    });
                });
            });
    }

    fn draw_multi_share_cards(&self, ctx: &egui::Context) {
        let accent = crate::theme::accent(self.settings.theme);
        let logo = crate::icon::texture(ctx, 64);
        for (idx, (v, rect)) in self.views.iter().zip(&self.pane_bounds).enumerate() {
            let linked_scan_hidden = idx != self.active && self.link_times
                && v.show_radar
                && !v.alignment_acceptable(self.settings.linked_time_limit_seconds);
            let site = if linked_scan_hidden { v.site.as_deref() }
                else { v.displayed_station().or(v.site.as_deref()) }
                .unwrap_or("no site");
            let product = v.custom_product.as_deref()
                .unwrap_or_else(|| crate::products::info(v.moment).name);
            let tilt = if linked_scan_hidden { String::new() } else {
                v.volume.as_ref()
                    .and_then(|volume| volume.elevations.get(v.tilt))
                    .map_or_else(String::new, |angle| format!(" · {angle:.1}°"))
            };
            let time = if linked_scan_hidden {
                match self.settings.linked_time_limit_seconds {
                    Some(limit) => format!("No scan within {limit}s of linked time"),
                    None => "No matching linked scan".to_string(),
                }
            } else {
                v.presented_time()
                    .map(|time| crate::timefmt::fmt_date_clock(time, self.active_tz()))
                    .unwrap_or_else(|| "scan time unavailable".to_string())
            };
            let source = if linked_scan_hidden { "Radar hidden" } else {
                v.displayed_station().or(v.site.as_deref())
                    .and_then(data_attribution)
                    .unwrap_or("Radar data: NOAA/NWS")
            };
            egui::Area::new(egui::Id::new(("share_pane_card", idx)))
                .order(egui::Order::Tooltip)
                .fade_in(false)
                .interactable(false)
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(rect.left_bottom() + egui::vec2(10.0, -10.0))
                .constrain_to(*rect)
                .show(ctx, |ui| {
                    ui.set_max_width((rect.width() - 20.0).max(160.0));
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(9, 23, 39))
                        .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(95, 159, 218)))
                        .corner_radius(7.0)
                        .inner_margin(egui::Margin::symmetric(9, 7))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(format!("Pane {} · {site} · {product}{tilt}", idx + 1))
                                .size(13.0).strong().color(accent));
                            ui.horizontal(|ui| {
                                ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::vec2(15.0, 15.0)));
                                ui.label(egui::RichText::new(format!("{time} · {source}"))
                                    .size(11.0).color(egui::Color32::from_gray(230)));
                            });
                        });
                });
        }
    }

    /// If a screenshot was requested, save the delivered image event to the pending path.
    pub(super) fn save_pending_screenshot(&mut self, ctx: &egui::Context) {
        let Some(dest) = &self.screenshot_pending else { return; };
        let request = dest.capture_data();
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { user_data, image, .. } if *user_data == request => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let dest = self.screenshot_pending.take().unwrap();
            self.share_card_capture_frames = 0;
            match dest {
                #[cfg(target_arch = "wasm32")]
                ShotDest::Download => {
                    use image::ImageEncoder;
                    let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                    for px in &image.pixels {
                        rgba.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                    }
                    let mut png = Vec::new();
                    let result = image::codecs::png::PngEncoder::new(&mut png)
                        .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8);
                    match result {
                        Ok(()) => match crate::dialog::save_bytes("hookecho-view.png", "png", &png) {
                            crate::dialog::Saved::Where(_) => self.toast(ToastKind::Success, "Screenshot downloaded"),
                            crate::dialog::Saved::Failed(e) => self.toast(ToastKind::Error, format!("Screenshot download failed: {e}")),
                            crate::dialog::Saved::Cancelled => {}
                        },
                        Err(e) => self.toast(ToastKind::Error, format!("Screenshot encode failed: {e}")),
                    }
                }
                ShotDest::File(path) => {
                    let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                    for px in &image.pixels {
                        rgba.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                    }
                    match image::save_buffer(&path, &rgba, w, h, image::ColorType::Rgba8)
                        .map_err(|error| error.to_string())
                        .and_then(|()| crate::dialog::finish_save(&path)) {
                        Ok(where_) => {
                            log::info!("screenshot saved: {}", path.display());
                            let msg = format!("Saved to {where_}");
                            self.toast(ToastKind::Success, msg);
                        }
                        Err(e) => {
                            log::warn!("screenshot save failed: {e}");
                            self.toast(ToastKind::Error, format!("Screenshot failed: {e}"));
                        }
                    }
                }
                ShotDest::Clipboard => {
                    // `image` here is already an egui ColorImage; hand it straight to the clipboard.
                    ctx.copy_image((*image).clone());
                    log::info!("view copied to clipboard");
                    self.toast(ToastKind::Success, "View copied to clipboard");
                }
                ShotDest::Loop { source, token, .. } => self.record_loop_frame(ctx, &image, source, token),
                ShotDest::Push(title) => self.push_snapshot(self.settings.ntfy_topic.trim().into(), title, &image),
                #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                ShotDest::StudioPush(topic) => self.push_snapshot(topic, "HookEcho radar".into(), &image),
                #[cfg(target_os = "android")]
                ShotDest::Widget(path) => self.queue_widget_write(Some((path, image))),
            }
        }
    }
}
