use super::*;

pub(super) fn valid_link(url: &str) -> bool {
    !url.is_empty()
        && reqwest::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}


impl HookEchoApp {
    /// Detail card for a tapped Spotter Network beacon.
    pub(super) fn open_spotter(&mut self, sp: &wxdata::spotters::Spotter, ctx: &egui::Context) {
        let age = (Utc::now() - sp.time).num_minutes().max(0);
        let stream = sp.youtube_url.as_deref().and_then(wxdata::youtube::Target::parse).map(|target| target.url());
        if let Some(url) = &stream { self.request_chaser_status(url, ctx); }
        let video = stream.as_ref().map_or_else(|| "No public YouTube link supplied".into(), |url| self.chaser_video_label(url));
        let body = format!(
            "SPOTTER NETWORK  ·  {} min ago\n{}\n{:.4}°, {:.4}°\n{}\nVideo: {}",
            age, sp.status, sp.lat, sp.lon,
            crate::timefmt::fmt_date_clock(sp.time, self.active_tz()), video,
        );
        self.cell_popup = None;
        self.detail = Some(Detail {
            outlook: None,
            camera: None,
            title: sp.name.clone(), body, color: [105, 203, 255, 255], image: None,
            link: stream.as_ref().map(|url| ("Self-published YouTube".into(), url.clone())),
            stream,
        });
    }

    pub(crate) fn camera_stream_is_live(&self, url: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        { crate::platform::hookEchoHlsIsLive(url) }
        #[cfg(not(target_arch = "wasm32"))]
        { self.video_player.as_ref().is_some_and(|player| player.url == url && player.receiving_live()) }
    }

    /// Use a pinned player for HLS or a specific YouTube video on web. Channel links
    /// and watch pages open on their own sites where providers handle authentication.
    pub(super) fn watch_stream(&mut self, title: String, url: String) {
        if !valid_link(url.trim()) { return; }
        #[cfg(target_arch = "wasm32")]
        if let Some(video @ wxdata::youtube::Target::Video(_)) = wxdata::youtube::Target::parse(&url) {
            if crate::platform::open_hls_player(&title, &video.url()).is_ok() { return; }
        }
        #[cfg(target_arch = "wasm32")]
        if url.split(['?', '#']).next().is_some_and(|path| path.to_ascii_lowercase().ends_with(".m3u8")) {
            if let Err(e) = crate::platform::open_hls_player(&title, &url) {
                log::warn!("open browser HLS player failed: {e}");
            }
            return;
        }
        if ui::video_window::playable_in_app(&url) {
            self.video_player = Some(ui::video_window::VideoPlayer::start(
                title,
                url,
                &self.spawner,
            ));
        } else if let Err(e) = crate::platform::open_url(&url) {
            log::warn!("open stream URL failed: {e}");
        }
    }

    fn detail_image(&mut self, source: PhotoSource) -> DetailImage {
        self.next_detail_photo = self.next_detail_photo.wrapping_add(1);
        DetailImage::new(self.next_detail_photo, source)
    }

    /// Open a camera site's detail popup and start pulling its newest frame.
    pub(super) fn open_webcam(&mut self, site: &wxdata::webcams::CamSite, ctx: &egui::Context) {
        let mut body = String::new();
        if !site.icao.is_empty() {
            body.push_str(&format!("{} ({})\n", site.icao, site.ident));
        }
        for c in &site.cameras {
            let state = if c.out_of_order {
                "  (out of order)"
            } else {
                ""
            };
            body.push_str(&format!("{}  {}{}\n", c.name, c.direction, state));
        }
        // Which network this came from, and the credit each one is owed. Windy's terms require a
        // visible "Webcams provided by Windy.com" wherever their cameras appear.
        let from_windy = site.link.is_some();
        body.push_str(if from_windy {
            "\nWebcams provided by Windy.com"
        } else {
            "\nFAA WeatherCams"
        });
        // The first working camera is the one we show; the rest are listed above.
        let cam = site.cameras.iter().find(|c| !c.out_of_order);
        let image = cam.map(|c| self.detail_image(PhotoSource::Webcam(c.id)));
        let request = image.as_ref().map(|image| image.request);
        self.detail = Some(Detail {
            outlook: None,
            camera: Some(ui::detail_window::CameraIdentity {
                site: site.name.clone(),
                location: cam.map(|camera| camera.name.as_str()).filter(|name|
                    !name.is_empty() && *name != site.name).unwrap_or(&site.state).to_owned(),
                provider: if from_windy { "Windy.com" } else { "FAA WeatherCams" }.to_owned(),
                point: [site.lon, site.lat],
                bearing: cam.and_then(|camera| camera.bearing),
                horizontal_fov: None,
            }),
            title: "Weather camera".into(),
            body,
            color: [110, 180, 240, 255],
            image,
            // Not decoration: the link back to the camera's own page is a condition of using
            // Windy's images at all.
            link: site
                .link
                .clone()
                .map(|u| ("View on Windy.com".to_string(), u)),
            stream: None,
        });
        self.webcam_detail_last_fetch = Some(Instant::now());
        let (Some(request), Some(cam)) = (request, cam) else {
            return;
        };
        let http = self.http.clone();
        let tx = self.pf_icon_tx.clone();
        let ctx2 = ctx.clone();
        // Windy hands back the still's URL inline, so only the FAA needs a second round trip.
        let inline = cam.image_url.clone();
        let cam_id = cam.id;
        self.spawner.spawn(async move {
            let photo = match inline {
                Some(url) => Some(wxdata::webcams::WebcamPhoto { url, captured_at: None }),
                None => match wxdata::webcams::latest_photo(&http, cam_id).await {
                    Ok(photo) => photo,
                    Err(e) => {
                        log::warn!("webcam {cam_id} lookup failed: {e}");
                        None
                    }
                },
            };
            let Some(wxdata::webcams::WebcamPhoto { url, captured_at }) = photo else {
                log::info!("camera {cam_id} has no recent image");
                return;
            };
            match fetch_icon_sheet(&http, &url, ctx2.input(|i| i.max_texture_side), false).await {
                Ok(image) => {
                    let _ = tx.send((ImageTarget::Webcam(request, captured_at), image));
                    ctx2.request_repaint();
                }
                Err(e) => log::warn!("webcam image {url} failed: {e}"),
            }
        });
    }

    /// FAA publishes new stills at its own cadence. Keep an open card current without blanking
    /// it between the metadata lookup and the replacement image arriving.
    pub(super) fn refresh_open_webcam(&mut self, ctx: &egui::Context) {
        let Some((request, cam_id, loaded)) = self.detail.as_ref().and_then(|detail| {
            if detail.link.is_some() { return None; } // Windy URLs arrive with the site list.
            let image = detail.image.as_ref()?;
            let PhotoSource::Webcam(cam_id) = image.source else { return None; };
            Some((image.request, cam_id, image.texture.is_some()))
        }) else {
            self.webcam_detail_last_fetch = None;
            return;
        };
        let interval = Duration::from_secs(if loaded { 600 } else { 60 });
        let elapsed = self.webcam_detail_last_fetch.map(|time| time.elapsed()).unwrap_or_default();
        if elapsed < interval {
            ctx.request_repaint_after(interval - elapsed);
            return;
        }
        self.webcam_detail_last_fetch = Some(Instant::now());
        let (http, tx, ctx2) = (self.http.clone(), self.pf_icon_tx.clone(), ctx.clone());
        self.spawner.spawn(async move {
            match wxdata::webcams::latest_photo(&http, cam_id).await {
                Ok(Some(wxdata::webcams::WebcamPhoto { url, captured_at })) => match fetch_icon_sheet(&http, &url, ctx2.input(|i| i.max_texture_side), false).await {
                    Ok(image) => {
                        let _ = tx.send((ImageTarget::Webcam(request, captured_at), image));
                        ctx2.request_repaint();
                    }
                    Err(e) => log::warn!("webcam image {url} refresh failed: {e}"),
                },
                Ok(None) => log::info!("camera {cam_id} has no recent image"),
                Err(e) => log::warn!("webcam {cam_id} refresh failed: {e}"),
            }
        });
    }

    /// Open a public highway camera directly, without requiring a nearby station card.
    pub(super) fn open_dotcam(&mut self, cam: &wxdata::dotcams::DotCam, ctx: &egui::Context) {
        let title = if cam.name.is_empty() { cam.id.clone() } else { cam.name.clone() };
        let image = cam.image_url.as_ref().map(|_| self.detail_image(PhotoSource::Highway));
        let request = image.as_ref().map(|image| image.request);
        let capability = if cam.stream_url.is_some() { "Video available" } else { "Still image only" };
        self.detail = Some(Detail {
            outlook: None,
            camera: Some(ui::detail_window::CameraIdentity {
                site: title,
                location: match (cam.place.is_empty(), cam.route.is_empty()) {
                    (false, false) => format!("{} · {}", cam.place, cam.route),
                    (true, _) => cam.route.clone(),
                    (_, true) => cam.place.clone(),
                },
                provider: cam.agency.clone(),
                point: [cam.lon, cam.lat],
                bearing: None,
                horizontal_fov: None,
            }),
            title: "Highway camera".into(),
            body: if image.is_some() { format!("{capability} · Refreshes every minute") } else { capability.into() },
            color: [91, 220, 206, 255],
            image,
            link: cam.image_url.as_ref()
                .map(|url| ("Open original image".to_string(), url.clone())),
            stream: cam.stream_url.clone(),
        });
        self.dotcam_detail_last_fetch = Some(Instant::now());
        ctx.request_repaint_after(Duration::from_secs(60));
        let (Some(request), Some(url)) = (request, cam.image_url.clone()) else { return; };
        self.fetch_dotcam_still(request, url, ctx);
    }

    pub(super) fn show_public_streams(&mut self, ctx: &egui::Context) {
        let bounds = self.view_bounds();
        let warnings: Vec<_> = self.active_alert_features().iter()
            .filter(|feature| feature.kind == overlay::FeatureKind::Warning).collect();
        let mut cameras: Vec<_> = self.stations.cams.iter()
            .filter(|cam| cam.stream_url.is_some())
            .filter(|cam| cam.lon >= bounds.0 && cam.lon <= bounds.2
                && cam.lat >= bounds.1 && cam.lat <= bounds.3)
            .filter(|cam| !self.stream_inside_warnings
                || warnings.iter().any(|warning| warning.distance_km(cam.lon, cam.lat) == 0.0))
            .cloned().collect();
        cameras.sort_by(|a, b| (&a.agency, &a.place, &a.name, &a.id)
            .cmp(&(&b.agency, &b.place, &b.name, &b.id)));
        let mut open = self.show_stream_dashboard;
        let mut warning_only = self.stream_inside_warnings;
        let mut refresh = false;
        let mut selected = None;
        let mut show_california = false;
        let mut close_requested = false;
        egui::Window::new("Public camera streams")
            .default_pos(egui::pos2((ctx.content_rect().width() - 380.0).max(0.0) * 0.5, 70.0))
            .open(&mut open)
            .default_width(370.0)
            .max_width(460.0)
            .show(ctx, |ui| {
                ui.label("Public highway camera streams in the current map view.");
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut warning_only, false, "All Streaming");
                    ui.selectable_value(&mut warning_only, true, "Inside Warnings");
                    if ui.button("Refresh").clicked() { refresh = true; }
                    if ui.button("Camera replay").clicked() { self.camera_replay.open = true; }
                });
                ui.separator();
                if cameras.is_empty() {
                    if self.dotcam_last_fetch.is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
                        ui.spinner();
                        ui.label("Checking public camera feeds…");
                    } else if warning_only {
                        ui.label("No public streams inside current NWS warnings in this view.");
                    } else {
                        ui.label("No public streams in this view.");
                    }
                    ui.label("Caltrans publishes highway streams in California.");
                    if ui.button("Show California cameras").clicked() { show_california = true; }
                } else {
                    ui.label(format!("{} streaming cameras", cameras.len()));
                    egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                        for cam in &cameras {
                            ui.horizontal(|ui| {
                                if ui.button("View").clicked() { selected = Some(cam.clone()); }
                                ui.vertical(|ui| {
                                    ui.strong(if cam.name.is_empty() { &cam.id } else { &cam.name });
                                    ui.small(format!("{} · {}", cam.agency, cam.place));
                                    if cam.stream_url.as_deref().is_some_and(|url| self.camera_stream_is_live(url)) {
                                        ui.small("Live · frames received");
                                    }
                                });
                            });
                            ui.separator();
                        }
                    });
                }
                ui.small("Fixed highway cameras; these are not moving chaser feeds.");
                if ui.button("Close dashboard").clicked() { close_requested = true; }
            });
        self.show_stream_dashboard = open && !close_requested;
        self.stream_inside_warnings = warning_only;
        if refresh || show_california {
            if show_california {
                self.views[self.active].camera = crate::render::mercator::Camera::at_lonlat(-121.49, 38.58, 9.0);
                self.stream_inside_warnings = false;
            }
            self.dotcam_bounds = None;
            self.dotcam_last_fetch = None;
            ctx.request_repaint();
        }
        if let Some(cam) = selected {
            self.show_stream_dashboard = false;
            self.open_dotcam(&cam, ctx);
            ctx.request_repaint();
        }
    }

    fn fetch_dotcam_still(&self, request: u64, url: String, ctx: &egui::Context) {
        let (http, tx, ctx2) = (self.http.clone(), self.pf_icon_tx.clone(), ctx.clone());
        // The JPEG URL stays fixed while its bytes change. A shared minute bucket bypasses older
        // browser-cache entries without making every viewer use a unique proxy cache key.
        let separator = if url.contains('?') { '&' } else { '?' };
        let request_url = format!("{url}{separator}he_still={}", Utc::now().timestamp() / 60);
        self.spawner.spawn(async move {
            match crate::stationlayer::fetch_camera(&http, &request_url, ctx2.input(|i| i.max_texture_side)).await {
                Ok((image, captured_at)) => {
                    let _ = tx.send((ImageTarget::Webcam(request, captured_at), image));
                    ctx2.request_repaint();
                }
                Err(e) => log::warn!("highway camera still {url}: {e}"),
            }
        });
    }

    pub(super) fn refresh_open_dotcam(&mut self, ctx: &egui::Context) {
        let Some((image, url)) = self.detail.as_ref().and_then(|detail| {
            let image = detail.image.as_ref().filter(|image| matches!(image.source, PhotoSource::Highway))?;
            Some((image, &detail.link.as_ref()?.1))
        }) else {
            self.dotcam_detail_last_fetch = None;
            return;
        };
        let elapsed = self.dotcam_detail_last_fetch.map(|time| time.elapsed()).unwrap_or_default();
        if elapsed < Duration::from_secs(60) {
            ctx.request_repaint_after(Duration::from_secs(60) - elapsed);
            return;
        }
        let (request, url) = (image.request, url.clone());
        self.dotcam_detail_last_fetch = Some(Instant::now());
        self.fetch_dotcam_still(request, url, ctx);
        ctx.request_repaint_after(Duration::from_secs(60));
    }

    /// The weather-radio rows: pick a configured relay, play or stop it, and see honestly whether
    /// it is actually on the air. One stream at a time.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn nwr_rows(&mut self, ui: &mut egui::Ui) {
        // The player decodes MP3 into a native audio device; the web build says so rather than
        // showing a play button that can't do anything.
        ui.weak("Weather radio playback is desktop and Android only.");
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn nwr_rows(&mut self, ui: &mut egui::Ui) {
        if self.settings.nwr_streams.is_empty() {
            ui.weak("No relays yet — add one in Settings → Alerts.");
            ui.weak("NOAA broadcasts on VHF only; these are listener-run relays.");
            return;
        }
        let playing = self.nwr.as_ref().map(|p| p.name.clone());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("nwr_pick")
                .selected_text(if self.nwr_pick.is_empty() {
                    "Pick a relay".to_string()
                } else {
                    self.nwr_pick.clone()
                })
                .show_ui(ui, |ui| {
                    for s in &self.settings.nwr_streams {
                        ui.selectable_value(&mut self.nwr_pick, s.name.clone(), &s.name);
                    }
                });
            match &playing {
                Some(_) => {
                    if ui.button("⏹ Stop").clicked() {
                        self.nwr = None; // Drop stops the thread.
                    }
                }
                None => {
                    let stream = self
                        .settings
                        .nwr_streams
                        .iter()
                        .find(|s| s.name == self.nwr_pick)
                        .cloned();
                    if ui
                        .add_enabled(stream.is_some(), egui::Button::new("▶ Play"))
                        .clicked()
                    {
                        if let Some(s) = stream {
                            self.nwr = Some(crate::nwr::Player::start(
                                s.name,
                                s.url,
                                self.settings.alert_volume,
                                self._rt.handle(),
                            ));
                        }
                    }
                }
            }
        });
        if let Some(p) = &self.nwr {
            match p.status() {
                crate::nwr::Status::Playing => ui.weak(format!("🔊 {}", p.name)),
                crate::nwr::Status::Connecting => ui.weak("connecting…"),
                crate::nwr::Status::Offline(why) => ui.colored_label(
                    egui::Color32::from_rgb(230, 150, 90),
                    format!("stream offline ({why}) — retrying"),
                ),
                crate::nwr::Status::Stopped => ui.weak("stopped"),
            };
        }
    }

    /// Open a damage-survey point's detail popup, pulling its survey photo when one was attached.
    pub(super) fn open_damage_point(&mut self, p: &wxdata::dat::DamagePoint, ctx: &egui::Context) {
        let mut body = String::new();
        if !p.damage.is_empty() {
            body.push_str(&format!("{}\n", p.damage));
        }
        if !p.dod.is_empty() {
            body.push_str(&format!("{}\n", p.dod));
        }
        if let Some(w) = p.windspeed {
            body.push_str(&format!("Estimated wind: {w} mph\n"));
        }
        if p.deaths > 0 || p.injuries > 0 {
            body.push_str(&format!("Deaths {} · injuries {}\n", p.deaths, p.injuries));
        }
        if let Some(t) = p.storm {
            body.push_str(&format!("Storm: {}\n", t.format("%Y-%m-%d %H:%M UTC")));
        }
        if let Some(c) = &p.comments {
            body.push_str(&format!("\n{c}\n"));
        }
        body.push_str(&format!("\nNWS {} survey (DAT)", p.office));
        let image = p.image.as_ref().map(|_| self.detail_image(PhotoSource::Survey));
        let request = image.as_ref().map(|image| image.request);
        let color = ef_color(&p.efscale).to_array();
        self.detail = Some(Detail {
            outlook: None,
            camera: None,
            title: format!(
                "{} damage",
                if p.efscale.is_empty() {
                    "Surveyed"
                } else {
                    &p.efscale
                }
            ),
            body,
            color,
            image,
            link: None,
            stream: None,
        });
        let (Some(request), Some(url)) = (request, p.image.clone()) else {
            return;
        };
        let http = self.http.clone();
        let tx = self.pf_icon_tx.clone();
        let ctx2 = ctx.clone();
        self.spawner.spawn(async move {
            match fetch_icon_sheet(&http, &url, ctx2.input(|i| i.max_texture_side), false).await {
                Ok(image) => {
                    let _ = tx.send((ImageTarget::Detail(request), image));
                    ctx2.request_repaint();
                }
                Err(e) => log::warn!("survey photo {url} failed: {e}"),
            }
        });
    }
}
