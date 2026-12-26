use super::*;

impl HookEchoApp {
    /// `HOOKECHO_GOTO=SITE,lon,lat,zoom[,RFC3339]` opens straight onto a view, archive time and
    /// all — the same deep link the Event Library uses, minus the clicking.
    ///
    /// This exists for the screenshot harness (`scripts/shots/`): staging a historic storm by
    /// driving the UI means hunting for a window's row coordinates, which breaks the moment the
    /// layout moves. Companion to the headless `HOOKECHO_CAM`/`HOOKECHO_BASEMAP` knobs.
    pub(super) fn apply_goto_env(&mut self, ctx: &egui::Context) {
        let Ok(v) = std::env::var("HOOKECHO_GOTO") else {
            return;
        };
        // Desktop app links arrive through the same variable as unattended capture runs.
        self.apply_goto(&v, ctx, v.starts_with(GOTO_SCHEME));
    }

    /// Consume a `goto.txt` dropped in the storage base by the Android notification tap
    /// (`MainActivity`), which is how a background alert deep-links into the storm it fired on.
    /// The file is deleted as it's read so the jump happens once, not on every resume.
    pub(super) fn drain_goto_file(&mut self, ctx: &egui::Context) {
        let Some(path) = crate::paths::goto_file() else {
            return;
        };
        let Ok(v) = std::fs::read_to_string(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let link = v.trim();
        // Alert taps carry bare coordinates. Open those immediately, without
        // spending the welcome. Shared app links keep the first-visit guide.
        self.apply_goto(link, ctx, link.starts_with(GOTO_SCHEME));
    }

    /// `SITE[,lon,lat,zoom][,extra…]`, with or without the `hookecho://goto/` prefix.
    fn apply_goto(&mut self, v: &str, ctx: &egui::Context, keep_welcome: bool) {
        if self.apply_scene_link(v, ctx, false) { return; }
        let Some(g) = parse_goto(v) else {
            log::warn!("HOOKECHO_GOTO: want SITE[,lon,lat,zoom[,RFC3339|product|tilt]], got {v:?}");
            return;
        };
        self.initial_layout_pending = false;
        // A point value belongs to the map location and forecast frame where it was requested.
        // Fragment-only navigation keeps the app alive, so discard that card and any late reply.
        if self.detail.as_ref().is_some_and(|detail| detail.title == "NDFD point forecast") {
            self.detail = None;
        }
        self.ndfd_probe_rx = None;
        self.firstrun.open = false;
        if LIGHTWEIGHT_VIEWER {
            if self.tour.open && !keep_welcome { self.tour.dismiss(); }
        } else {
            self.settings.setup_done = true;
        }
        self.goto_view(&g.site, g.lon, g.lat, g.zoom, g.time);
        if g.basemap.is_some() {
            clear_worldwide_auto_source(ctx, self.active);
        }
        let view = &mut self.views[self.active];
        if let Some(m) = g.moment {
            view.moment = m;
        }
        if let Some(t) = g.tilt {
            view.tilt = t;
        }
        if let Some(slug) = &g.basemap {
            let style = crate::tiles::BasemapStyle::from_slug(slug);
            if style.weather_product_kind().is_some() {
                configure_composite_view(view, style);
                view.satellite.time = g.time;
            } else { view.basemap = style; }
        }
        if let Some(globe) = g.globe { view.camera.set_globe(globe); }
        if g.pitch_deg.is_some() || g.bearing_deg.is_some() {
            view.camera.set_orientation(
                g.pitch_deg.unwrap_or(view.camera.pitch_deg),
                g.bearing_deg.unwrap_or(view.camera.bearing_deg),
            );
        }
        // After the moment, so `VEL,thr:15` thresholds velocity and not whatever was showing.
        if let Some(t) = g.threshold {
            let mi = view.moment.index();
            view.threshold_enabled[mi] = t.is_some();
            if t.is_some() {
                view.thresholds[mi] = t;
            }
        }
        if g.srv {
            view.srv = true;
        }
    }

    /// The browser's own deep link: `https://…/#goto=KTLX,-97.3,35.3,9`. Called at boot, and again
    /// from the poll in `update` — a tab that never navigates away (a Home Assistant browser
    /// card, a kiosk display, a bookmarked tab someone keeps open) only ever gets a fragment-only
    /// navigation when the link changes, which the browser treats as same-document and never
    /// reloads. Without the re-check that tap silently did nothing.
    /// Percent-escapes are decoded by `parse_goto`, so a fragment that came back from a chat
    /// client with its commas and colons escaped still opens.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn apply_goto_hash(&mut self, ctx: &egui::Context, startup: bool) {
        let Some(window) = web_sys::window() else { return; };
        let Ok(h) = window.location().hash() else { return; };
        if self.last_goto_hash.as_deref() == Some(h.as_str()) {
            return;
        }
        self.last_goto_hash = Some(h.clone());
        if h.starts_with("#scene=") {
            // The app writes its own scene fragment as the map moves. A new document should
            // recover that view at live time. Detect older bookmarks on same-tab reloads too.
            let restore_view = startup && !self.embed && program_output().is_none()
                && (window.history().ok().and_then(|history| history.state().ok())
                    .and_then(|state| state.as_string()).as_deref() == Some(h.as_str())
                    || window.performance().is_some_and(|performance| {
                        let navigation = performance.get_entries_by_type("navigation").get(0);
                        js_sys::Reflect::get(&navigation, &"type".into())
                            .is_ok_and(|kind| kind.as_string().as_deref() == Some("reload"))
                    }));
            self.apply_scene_link(&h, ctx, restore_view);
        } else if let Some(v) = h.strip_prefix("#goto=") {
            // A link selects the initial view. It does not complete the radar tour.
            self.apply_goto(v.strip_suffix(",launch").unwrap_or(v), ctx, true);
            // Only a live startup should automatically play away from the requested frame.
            self.autoplay_pending = startup && LIGHTWEIGHT_VIEWER && self.views[self.active].timeline.following;
        }
    }

    /// Ask our own origin where the visitor is (`/geo.json`, answered by the Pages Worker
    /// or the Cloudflare Worker from the request's geo-IP) and open on the nearest radar site.
    ///
    /// Same-origin, so no proxy and no CORS; the reply is `[lon, lat]` or `null` when the edge has
    /// no fix. A deep link wins — someone who opened a share link asked for that site, not this one.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn locate_by_ip(&mut self, ctx: &egui::Context) {
        let Some(win) = web_sys::window() else {
            return;
        };
        if win.location().hash().is_ok_and(|h| h.starts_with("#goto=") || h.starts_with("#scene=")) {
            return;
        }
        let Ok(origin) = win.location().origin() else {
            return;
        };
        let http = self.http.clone();
        let tx = self.ipgeo_tx.clone();
        let ctx = ctx.clone();
        let initial_camera = self.views[self.active].camera;
        let initial_site = self.views[self.active].site.clone();
        self.spawner.spawn(async move {
            // index.html starts this fetch before the wasm has even downloaded, so by now it has
            // almost always landed: the opening site costs no round trip. Falling back to our own
            // request keeps the app working when the page didn't (an embed, a local build).
            let body = match Self::page_geo().await {
                Some(b) => b,
                None => {
                    let Ok(resp) = http.get(format!("{origin}/geo.json")).send().await else {
                        return;
                    };
                    let Ok(b) = resp.text().await else {
                        return;
                    };
                    b
                }
            };
            if let Ok(Some(pos)) = serde_json::from_str::<Option<(f64, f64)>>(&body) {
                let _ = tx.send((pos, initial_camera.center, initial_camera.zoom, initial_site));
                ctx.request_repaint();
            }
        });
    }

    /// The body of the `/geo.json` fetch `web/index.html` started at page load, if it started one.
    #[cfg(target_arch = "wasm32")]
    async fn page_geo() -> Option<String> {
        use wasm_bindgen::JsCast as _;
        let promise: js_sys::Promise = js_sys::Reflect::get(&js_sys::global(), &"__geo".into())
            .ok()?
            .dyn_into()
            .ok()?;
        wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .ok()?
            .as_string()
    }

    /// Post the active pane's state to the embedding page (`?embed`), tagged so the host can tell
    /// it apart from every other frame shouting into the same window. `"*"` as the target origin:
    /// this is view state, nothing secret, and the host has to origin-check us regardless.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn post_state_to_parent(&mut self) {
        let snap = crate::workspace::PaneSnap::capture(&self.views[self.active]);
        if self.last_posted.as_ref() == Some(&snap) {
            return;
        }
        let Some(win) = web_sys::window() else {
            return;
        };
        // No parent (or we are the top frame): nobody to tell.
        let Ok(parent) = win.parent() else { return };
        let Some(parent) = parent.filter(|p| p != &win) else {
            return;
        };
        let Ok(mut v) = serde_json::to_value(&snap) else {
            return;
        };
        if let Some(o) = v.as_object_mut() {
            o.insert("hookecho".into(), serde_json::json!(1));
            // The product goes out as its share-link code ("REF"), not the serde variant name:
            // the host hands this straight back to us in a `#goto`, and `Moment::from_code` only
            // knows the codes. Round-tripping the variant name would silently drop the product.
            o.insert("moment".into(), serde_json::json!(snap.moment.short_name()));
        }
        if parent
            .post_message(&wasm_bindgen::JsValue::from_str(&v.to_string()), "*")
            .is_ok()
        {
            self.last_posted = Some(snap);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn report_program_ready(&self) {
        let Some(revision) = program_output() else { return };
        let ready = self.views.iter().enumerate().all(|(index, view)| {
            if view.show_radar {
                return self.station_measurement_is_painted(index)
                    && view.displayed_station() == view.site.as_deref()
                    && view.presented_time().is_some()
                    && (view.timeline.following || view.timeline.current().is_some_and(|frame| view.displays_frame(frame)));
            }
            view.fields_on.iter().all(|&layer| self.field_state(index, layer).is_some_and(|state|
                state.metadata.is_some()))
        });
        if !ready || !self.program_scene_applied { return; }
        let Some(window) = web_sys::window() else { return };
        let Some(parent) = window.parent().ok().flatten().filter(|parent| parent != &window) else { return };
        let message = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&message, &"hookechoProgramReady".into(), &revision.into());
        let _ = parent.post_message(&message, "*");
    }

    /// Open the gpsd stream and enter chase mode. Shared by the Chase tab's connect button,
    /// the launch-time autoconnect, and the toggle that turns autoconnect on. A daemon that is
    /// not there just logs; chase mode stays manual.
    #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
    pub(super) fn connect_gpsd(&mut self) {
        match crate::gps::spawn() {
            Some(rx) => {
                log::info!("gpsd: connected on localhost:2947, chase mode on");
                self.gps_rx = Some(rx);
                self.chase_mode = true;
            }
            None => log::warn!("gpsd: not reachable on localhost:2947"),
        }
    }

    /// Chase-mode follow-me: when the tracked position changes, hand the active pane off to the
    /// nearest NEXRAD site and recenter on the position. Applied once per position change.
    pub(super) fn apply_chase(&mut self) {
        // Drain any live gpsd fixes into the tracked position (newest wins).
        if let Some(rx) = &self.gps_rx {
            let mut latest = None;
            loop {
                match rx.try_recv() {
                    Ok(pos) => latest = Some(pos),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.gps_rx = None;
                        if LIGHTWEIGHT_VIEWER {
                            latest = None;
                            self.lean_location_failed();
                        }
                        break;
                    }
                }
            }
            if let Some(fix) = latest {
                let (lon, lat) = fix.point;
                self.chase_pos = Some((lon, lat));
                if LIGHTWEIGHT_VIEWER { self.lean_location_fix(fix); }
                // The chase log records every fix the app receives, whether or not follow-me is
                // driving the camera: the track is what you did, not what the map did.
                if self.settings.chase_log {
                    self.chase_track.push(lon, lat, crate::share::now());
                }
            }
        }
        if !self.chase_mode {
            self.chase_applied = None;
            return;
        }
        let Some((lon, lat)) = self.chase_pos else {
            return;
        };
        if self.chase_applied == Some((lon, lat)) {
            return;
        }
        let zoom = self.views[self.active].camera.zoom.max(8.0);
        if let Some(site) = crate::geo::nearest_site_id(lon, lat) {
            if self.worldwide_view() { self.set_basemap(crate::tiles::BasemapStyle::default()); }
            self.views[self.active].show_radar = true;
            self.goto_view(&site, lon, lat, zoom, None);
        } else {
            let style = crate::tiles::BasemapStyle::worldwide_for_location(lon, lat);
            if !self.worldwide_view() || self.views[self.active].basemap != style {
                self.select_worldwide_source(style);
            }
            self.views[self.active].camera.center = crate::render::mercator::lonlat_to_world(lon, lat);
        }
        self.chase_applied = Some((lon, lat));
        self.warm_next_site();
    }

    /// Pull the next site's newest volume into the cache before the handoff needs it.
    ///
    /// Only ever one download ahead, and only once per site: this runs off a GPS fix, which on a
    /// moving car is every couple of seconds. Needs the chase log switched on — the prediction
    /// reads the breadcrumb track, and a single fix has no direction in it.
    fn warm_next_site(&mut self) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(120);
        if !self.settings.chase_log {
            return;
        }
        let current = self.views[self.active].site.clone();
        let Some(site) = crate::chase::next_site(
            &self.chase_track,
            current.as_deref(),
            crate::chase::LOOKAHEAD_MIN,
        ) else {
            return;
        };
        if self
            .warmed_site
            .as_ref()
            .is_some_and(|(s, at)| *s == site && at.elapsed() < EVERY)
        {
            return;
        }
        self.warmed_site = Some((site.clone(), Instant::now()));
        log::debug!("chase: warming {site} ahead of the handoff");
        self.spawner.spawn(crate::chase::warm(site, self.settings.radar_feed.provider()));
    }

    /// Storm-follow camera: re-lock onto the tracked cell in the freshly-applied volume and recenter
    /// the active pane on it. Called from the `Cells` apply arm. Reacquires across SCIT renumbering
    /// by predicting the cell's position from its last motion and adopting the nearest new cell.
    pub(super) fn update_follow(&mut self) {
        let Some((fsite, last, since)) = self.follow_cell.take() else {
            return;
        };
        // Active site changed out from under the follow (site switch) → stop silently.
        if self.cells_site.as_deref() != Some(fsite.as_str()) {
            return;
        }
        // Same SCIT id in the new volume → the easy case.
        if let Some(c) = self
            .storm_cells
            .iter()
            .find(|c| !c.id.is_empty() && c.id == last.id)
            .cloned()
        {
            self.recenter_follow(&c);
            self.follow_cell = Some((fsite, c, Instant::now()));
            return;
        }
        // Renumber/miss: predict where the cell drifted and adopt the nearest new cell within 15 km.
        let elapsed_h = since.elapsed().as_secs_f64() / 3600.0;
        let pred = match (last.mvt_deg, last.mvt_kt) {
            (Some(dir), Some(kt)) if kt > 0.0 => crate::geo::destination_point(
                [last.lon, last.lat],
                dir as f64,
                kt as f64 * 1.852 * elapsed_h,
            ),
            _ => [last.lon, last.lat],
        };
        if let Some(c) = nearest_cell(&self.storm_cells, pred[0], pred[1], 15.0).cloned() {
            self.recenter_follow(&c);
            self.follow_cell = Some((fsite, c, Instant::now()));
        } else {
            self.follow_notice = Some((format!("Lost {} — follow ended", last.id), Instant::now()));
            // follow_cell already taken → stays None.
        }
    }

    /// Snap the active pane's camera onto a followed cell, keeping the current zoom.
    fn recenter_follow(&mut self, c: &Cell) {
        self.views[self.active].camera.center =
            crate::render::mercator::lonlat_to_world(c.lon, c.lat);
    }

    /// Top-right badge for the storm-follow camera: a tap-to-stop pill while following, or a
    /// transient "follow ended" note for ~5 s after the tracked cell is lost. Same slot on
    /// desktop + Android (just below the top bar).
    pub(super) fn follow_badge(&mut self, ctx: &egui::Context) {
        if self
            .follow_notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 5)
        {
            self.follow_notice = None;
        }
        let following = self.follow_cell.is_some();
        let text = if let Some((_, c, _)) = &self.follow_cell {
            format!("⌖ Following {}  ✕", c.id)
        } else if let Some((msg, _)) = &self.follow_notice {
            msg.clone()
        } else {
            return;
        };
        // Desktop: just under the menu bar. Android: below the top glass bar + chrome-hide EYE
        // button (which sits at inset_top + 66; see app/mobile.rs), so nothing stacks.
        let y = if cfg!(target_os = "android") {
            let inset_top = (ctx.content_rect().top() - ctx.viewport_rect().top()).max(0.0);
            inset_top + 116.0
        } else {
            // Below the whole control column, in the badge lane.
            crate::ui::style::lane_right_badge_y(CONTROL_BUTTONS)
        };
        egui::Area::new("follow_badge".into())
            .anchor(
                egui::Align2::RIGHT_TOP,
                egui::vec2(crate::ui::style::LANE_RIGHT_BADGE_X, y),
            )
            // Only the following state carries a button; the notice is a read-only badge and must
            // not occlude the map's pinch test.
            .interactable(following)
            .show(ctx, |ui| {
                let fill = if following {
                    egui::Color32::from_rgba_unmultiplied(40, 90, 150, 220)
                } else {
                    egui::Color32::from_black_alpha(160)
                };
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        if following {
                            let btn = egui::Button::new(
                                egui::RichText::new(&text).color(egui::Color32::WHITE),
                            )
                            .frame(false);
                            if ui
                                .add(btn)
                                .on_hover_text("Stop following this storm")
                                .clicked()
                            {
                                self.follow_cell = None;
                            }
                        } else {
                            ui.colored_label(egui::Color32::from_white_alpha(210), &text);
                        }
                    });
            });
        // Keep the notice's expiry ticking without input.
        if self.follow_notice.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Put `style` under the active pane and remember it.
    ///
    /// Remembering is the point: the basemap used to live only on the view, so a style picked
    /// during a chase was gone at the next launch, which read `settings.basemap` and found
    /// whatever the first-run card wrote months earlier.
    pub(crate) fn set_basemap(&mut self, style: crate::tiles::BasemapStyle) {
        self.views[self.active].basemap = style;
        if self.settings.basemap != style.slug() {
            self.settings.basemap = style.slug().to_string();
            self.request_settings_save();
        }
    }

    /// Deep-link the active pane to a site + camera, and (for archive) seek the timeline to
    /// `time`. Passing `time = None` leaves the pane live at the head.
    pub(crate) fn goto_view(
        &mut self,
        site: &str,
        lon: f64,
        lat: f64,
        zoom: f64,
        time: Option<chrono::DateTime<chrono::Utc>>,
    ) {
        use crate::render::mercator::lonlat_to_world;
        let v = &mut self.views[self.active];
        // An empty site means "fly there, keep the radar" — the Android alert notification uses it,
        // since the service knows a latitude and longitude but nothing about radar coverage.
        if !site.is_empty() {
            v.site = Some(site.to_ascii_uppercase());
        }
        v.camera = crate::render::mercator::Camera {
            center: lonlat_to_world(lon, lat),
            zoom,
            globe: v.camera.globe,
            pitch_deg: v.camera.pitch_deg,
            bearing_deg: v.camera.bearing_deg,
            north_america: v.camera.north_america,
        };
        v.camera_placed = true;
        if let Some(t) = time {
            v.timeline.date = t.date_naive();
            v.timeline.following = false;
            v.timeline.playing = false;
            v.timeline.seek_target = Some(t);
        } else {
            v.timeline.go_head();
            v.pin_low_cut();
        }
    }

    /// Save the active pane's current view as a named bookmark (archive time captured if scrubbed).
    pub(crate) fn add_bookmark(&mut self, name: String, span_min: u16) {
        let v = &self.views[self.active];
        let Some(site) = v.site.clone() else { return };
        let time_secs = v
            .timeline
            .current()
            .and_then(|id| id.date_time())
            .map(|t| t.timestamp());
        self.settings.bookmarks.push(crate::settings::Bookmark {
            name,
            site,
            x: v.camera.center.0,
            y: v.camera.center.1,
            zoom: v.camera.zoom,
            time_secs,
            span_min,
        });
    }
}
