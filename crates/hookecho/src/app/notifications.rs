use super::*;

/// Consume a live volume once per site and start time. Changing stations establishes a new
/// baseline without sounding an alert for the scan that the user explicitly requested.
pub(super) fn advance_scan_chime(
    last: &mut Option<(String, chrono::DateTime<Utc>)>,
    site: &str,
    time: chrono::DateTime<Utc>,
) -> bool {
    let sound = matches!(last, Some((previous_site, previous_time))
        if previous_site == site && time > *previous_time);
    if last.as_ref().is_none_or(|(previous_site, previous_time)|
        previous_site != site || time > *previous_time)
    {
        *last = Some((site.to_owned(), time));
    }
    sound
}

/// How many held-back pushes the quiet-hours queue keeps. A long quiet window over a big outbreak
/// can queue hundreds; the summary only names a handful anyway.
const QUIET_QUEUE_MAX: usize = 50;

/// Fold the pushes quiet hours held back into one catch-up notification: `(title, body)`.
///
/// Named headlines are capped so the body stays inside what a phone push will show; the rest are
/// counted.
pub(super) fn quiet_summary(held: &[(String, String)]) -> (String, String) {
    const NAMED: usize = 4;
    let title = if held.len() == 1 {
        "1 alert while you were away".to_string()
    } else {
        format!("{} alerts while you were away", held.len())
    };
    let mut body: String = held
        .iter()
        .take(NAMED)
        .map(|(t, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if held.len() > NAMED {
        body.push_str(&format!("\n(+{} more)", held.len() - NAMED));
    }
    (title, body)
}

impl HookEchoApp {
    /// Chime when a new volume lands on the live pane you are watching — the "look up" cue for
    /// someone doing something else while a storm is on.
    ///
    /// Only the active pane, only while following the head, and only for a volume newer than the
    /// last one chimed for: a scrub, a backfilled frame, or the same volume growing another chunk
    /// is not a new scan. The first volume after a site switch or a cold start is swallowed, since
    /// that one is the user's own doing.
    pub(super) fn scan_chime(&mut self, view: usize, time: chrono::DateTime<Utc>) {
        if !self.settings.scan_chime || view != self.active || !self.views[view].timeline.following
        {
            return;
        }
        let Some(site) = self.views[view].site.as_deref() else { return; };
        if advance_scan_chime(&mut self.last_chime, site, time) {
            self.play_alert(&self.settings.scan_sound.clone());
        }
    }

    /// Scans, rules and detections are separate from saved-place warning audio.
    pub(super) fn play_alert(&self, sound: &crate::settings::AlertSound) {
        if self.settings.mute_alerts || self.in_quiet_hours() {
            return;
        }
        crate::audio::play(sound.non_warning(), self.settings.alert_volume);
        crate::platform::haptic(crate::platform::Haptic::Alert);
    }

    /// Urgent detections skip quiet hours but respect the mute switch.
    pub(super) fn play_alert_urgent(&self, sound: &crate::settings::AlertSound) {
        if self.settings.mute_alerts {
            return;
        }
        crate::audio::play(sound.non_warning(), self.settings.alert_volume);
        crate::platform::haptic(crate::platform::Haptic::Alert);
    }

    /// Everywhere the proximity alerts watch: the saved markers, plus your own live position when
    /// "alert where I am" is on and there is a fix. Returns `(name, lon, lat, radius_mi)`.
    ///
    /// The GPS entry is deliberately not a real marker — a marker that moves would drag its way
    /// through the saved list, and it must vanish the moment the fix or the setting does.
    pub(super) fn watched_points(&self) -> Vec<WatchedPoint> {
        let mut out: Vec<WatchedPoint> = self
            .settings
            .markers
            .iter()
            .map(|m| WatchedPoint {
                id: m.id.clone(),
                name: m.name.clone(),
                lon: m.lon,
                lat: m.lat,
                radius_mi: m.alert_radius_mi,
            })
            .collect();
        if self.settings.alert_follow_gps {
            if let Some((lon, lat)) = self.chase_pos {
                out.push(WatchedPoint {
                    id: GPS_POINT_ID.to_string(),
                    name: "my location".to_string(),
                    lon,
                    lat,
                    radius_mi: crate::settings::default_alert_radius_mi(),
                });
            }
        }
        out
    }

    /// Is the local clock inside the user's quiet-hours window?
    pub(super) fn in_quiet_hours(&self) -> bool {
        use chrono::Timelike;
        self.settings.in_quiet_hours(chrono::Local::now().hour())
    }

    /// Surface auxiliary-feed failures queued by [`note_feed_error`], at most once per feed per
    /// half hour.
    ///
    /// Rate-limited rather than silenced: a feed that is down stays down, and a toast every
    /// refresh would be the nag this app does not do — but told-once-forever also swallowed a
    /// genuine second outage hours after the feed had recovered. The log keeps every occurrence.
    pub(super) fn drain_feed_errors(&mut self) {
        let queued: Vec<(String, String)> = match FEED_ERRORS.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(_) => return,
        };
        for (feed, err) in queued {
            let due = self
                .feed_errors_told
                .get(&feed)
                .is_none_or(|t| t.elapsed().as_secs() >= 1800);
            if due {
                self.toast(ToastKind::Error, format!("{feed} unavailable — {err}"));
                self.feed_errors_told.insert(feed, Instant::now());
            }
        }
    }

    pub(super) fn speak_visible_warnings(&mut self) {
        #[cfg(target_os = "android")]
        if self.settings.android_vibration_only { return; }
        if self.spoken_check.is_some_and(|at| at.elapsed().as_secs_f32() < 1.0) {
            return;
        }
        self.spoken_check = Some(Instant::now());
        if !self.settings.speak_warnings || self.settings.mute_alerts
            || self.archive_bucket().is_some()
            || !crate::speech::automatic_ready()
        {
            return;
        }
        let now = chrono::Utc::now();
        let Some(home) = self.settings.markers.iter().find(|marker| marker.home) else {
            return;
        };
        let min_tier = self.settings.alert_min_escalation.max(if self.in_quiet_hours() { 2 } else { 0 });
        let alerts = self.alert_features.iter()
            .filter(|feature| feature.kind == overlay::FeatureKind::Warning
                && warning_is_near_home(feature, home.lon, home.lat))
            .filter_map(|feature| feature.alert.as_ref());
        let announcements = self.spoken_alerts.new_warnings(alerts, now, min_tier);
        let tz = self.settings.tz_for(self.views[self.active].site.as_deref());
        crate::speech::set_volume(self.settings.alert_volume);
        for (escalation, alert) in announcements {
            let until = alert.expires.map(|at| crate::timefmt::fmt_clock(at, tz, false)).unwrap_or_default();
            let script = wxdata::spoken::warning_script(alert, "", &until);
            crate::speech::announce(if escalation >= 2 {
                crate::speech::Priority::Emergency
            } else { crate::speech::Priority::Warning }, None, vec![script]);
        }
    }

    /// Notify on new warning events or increased impact tiers. The first fetch only seeds state.
    pub(super) fn detect_new_warnings(&mut self, feats: &[GeoFeature]) {
        let metric = self.metric();
        // Only banner warnings within the selected radar's coverage — a warning covering a saved
        // location still banners + pushes regardless (that's a watched place, not the viewed site).
        let site_box = self.active_site_bounds(250.0);
        for (a, parts) in warning_events(feats) {
            // County parts share an event, and a CON bulletin can raise its impact tier.
            let esc = wxdata::alerts::escalation(a);
            if !self.warnings_seeded || self.known_warning_tiers.get(&a.event_key())
                .is_none_or(|known| esc > *known)
            {
                let urgent = esc >= 2;
                // Severity floor: below the tier the user set, the warning still banners and
                // still joins the alert list — it just doesn't push, speak or make noise.
                let notify_ok = esc >= self.settings.alert_min_escalation;
                // A watched location always alerts + pushes: inside the polygon, or within that
                // marker's radius of it. Home first, then the closest — a warning that clips two
                // saved places should name the one you sleep in.
                // Owned, not borrowed: the rule pass below needs `&mut self` while this is
                // still in hand.
                let hit: Option<(String, f64, Option<f32>)> = self
                    .settings
                    .markers
                    .iter()
                    .filter_map(|m| {
                        let (part, km) = nearest_warning_part(&parts, m.lon, m.lat)?;
                        (km <= m.alert_radius_mi * crate::geo::KM_PER_MILE).then(|| {
                            // Distance to the nearest edge, bearing to the middle: the edge is
                            // what "how far" means for a polygon, and the middle is what "which
                            // way" means. Mixing them is fine at the scale of one sentence.
                            let bearing = warning_centroid(part)
                                .map(|c| crate::geo::great_circle([m.lon, m.lat], c).1 as f32);
                            (m.name.clone(), m.home, km, bearing)
                        })
                    })
                    .min_by(|(_, ha, ka, _), (_, hb, kb, _)| {
                        hb.cmp(ha)
                            .then(ka.partial_cmp(kb).unwrap_or(std::cmp::Ordering::Equal))
                    })
                    .map(|(name, _, km, bearing)| (name, km, bearing));
                // A drawn watch zone the warning polygon touches. Independent of the markers: a
                // zone is an area you care about, not a point with a radius around it.
                let zone: Option<String> = self
                    .settings
                    .alert_polygons
                    .iter()
                    .find(|z| {
                        warning_zone_part(&parts, &z.ring).is_some()
                    })
                    .map(|z| z.name.clone());
                // User rules reuse the same event and impact-tier dedupe.
                let mut rule_hits = Vec::new();
                for rule in self.settings.alert_rules.clone() {
                    if !rule.enabled || !crate::rules::warning_matches(&rule, &a.event) {
                        continue;
                    }
                    // Anywhere: the warning polygon is somewhere on this radar. A place: the
                    // polygon has to reach it, using the same distance the built-in alert uses.
                    let part = match &rule.place {
                        crate::settings::RulePlace::Anywhere => parts.first().copied(),
                        crate::settings::RulePlace::Marker { id } => self
                            .settings
                            .markers
                            .iter()
                            .find(|m| &m.id == id)
                            .and_then(|m| {
                                nearest_warning_part(&parts, m.lon, m.lat)
                                    .filter(|(_, km)| *km <= m.alert_radius_mi * crate::geo::KM_PER_MILE)
                                    .map(|(part, _)| part)
                            }),
                        crate::settings::RulePlace::Zone { name } => self
                            .settings
                            .alert_polygons
                            .iter()
                            .find(|z| &z.name == name)
                            .and_then(|z| warning_zone_part(&parts, &z.ring)),
                    };
                    if let Some(part) = part {
                        // The warning's own centroid stands in for a detection, so a warning rule
                        // can carry extra conditions like every other rule ("a tornado warning,
                        // and also rotation within 20 km").
                        let hit = warning_centroid(part)
                            .map(|c| crate::rules::Detection::at(c[0], c[1]))
                            .unwrap_or(crate::rules::Detection::at(0.0, 0.0));
                        if crate::rules::compound_ok(&rule, &hit, &self.recent_for_rules()) {
                            rule_hits.push((rule, hit));
                        }
                    }
                }
                let near_site = site_box.is_some_and(|bx| parts.iter().any(|part| feature_in_box(part, bx)));
                let relevant = hit.is_some() || zone.is_some() || near_site || !rule_hits.is_empty();
                #[cfg(target_os = "android")]
                let escalated = self.known_warning_tiers.contains_key(&a.event_key());
                if !take_warning_notification(&mut self.known_warning_tiers, a, self.warnings_seeded, relevant) {
                    continue;
                }
                #[cfg(target_os = "android")]
                if self.settings.android_vibration_only && notify_ok
                    && (urgent || !self.in_quiet_hours())
                {
                    if let Some([lon, lat]) = parts.first().and_then(|part| warning_centroid(part)) {
                        let label = hit.as_ref().map(|(name, _, _)| name.as_str())
                            .or(zone.as_deref()).unwrap_or(&a.area);
                        crate::platform::post_tactile_warning(a, label, lon, lat, escalated);
                    }
                }
                if let (Some(z), true) = (zone.as_deref(), notify_ok) {
                    self.notify_alert(
                        &format!("⚠ {} — {z}", a.event),
                        if a.headline.is_empty() { &a.area } else { &a.headline },
                        urgent,
                    );
                }
                for (rule, hit) in rule_hits {
                    self.fire_rule_named(&rule, &hit, Some(a.event.clone()));
                }
                let zone_name = zone;
                // `area` is banner text and `relation` is speech: "5 mi from Home" reads as
                // "five em eye", and "covers Home" reads as a verb the sentence already had.
                let (label, area, relation) = match hit {
                    Some((name, km, bearing)) => {
                        // Watched location covered → push to the phone (opt-in ntfy topic).
                        if notify_ok {
                            self.notify_alert(
                                &format!("⚠ {} — {}", a.event, name),
                                if a.headline.is_empty() {
                                    &a.area
                                } else {
                                    &a.headline
                                },
                                urgent,
                            );
                        }
                        let where_ = if km <= 0.05 {
                            format!("covers {name}")
                        } else {
                            format!("{} from {name}", crate::geo::fmt_distance(km, metric, 0))
                        };
                        (
                            format!("⚠ {}", a.event),
                            where_,
                            wxdata::spoken::relation(&name, km, bearing, metric),
                        )
                    }
                    // A zone hit banners on its own terms, wherever the radar happens to be
                    // pointed — that is the whole point of drawing one.
                    None if zone_name.is_some() => {
                        let zone = zone_name.expect("checked Some");
                        (
                            format!("⚠ {}", a.event),
                            format!("touches {zone}"),
                            format!("touching {zone}"),
                        )
                    }
                    None => {
                        // No watched location: banner only if it's near the selected radar.
                        if !near_site {
                            continue;
                        }
                        // Nowhere of the user's own to relate it to; the counties carry it.
                        (a.event.clone(), a.area.clone(), String::new())
                    }
                };
                let _ = relation; // Push/banner location selection does not scope map speech.
                if notify_ok && self.settings.ntfy_snapshot {
                    // Newest wins: one picture per pass, of whatever last warned.
                    self.snapshot_push = Some(format!("{label} — {area}"));
                }
                let local_strip = matches!(a.event.as_str(), "Tornado Warning" | "Severe Thunderstorm Warning")
                    && parts.iter().any(|part| part.alert.as_ref().is_some_and(|alert| alert.nws_inline)
                        && self.settings.markers.iter().any(|marker| part.contains(marker.lon, marker.lat)));
                if !local_strip || self.obs_mode || self.embed {
                    self.banner(label, area);
                }
            }
        }
        self.warnings_seeded = true;
    }

    /// Deliver an alert to every configured channel: ntfy.sh push plus Discord / Slack / Matrix
    /// webhooks. Each is a no-op when its settings field is blank.
    /// Best-effort on the shared tokio runtime; failures are logged, never fatal.
    pub(super) fn notify_alert(&self, title: &str, body: &str, urgent: bool) {
        // Quiet hours hold everything back except the escalated tier, which is the one worth
        // waking up for. Banners and the alert list are untouched — this gates what leaves the
        // machine and what makes noise, not what the app knows.
        if !urgent && self.in_quiet_hours() {
            log::debug!("quiet hours: holding push {title:?}");
            if let Ok(mut q) = self.quiet_queue.lock() {
                if q.len() < QUIET_QUEUE_MAX {
                    q.push((title.to_string(), body.to_string()));
                }
            }
            return;
        }
        let http = self.http.clone();
        let (mut title, mut body) = (title.to_string(), body.to_string());

        // Outbreak mode: past the threshold, one rolling summary goes out instead of one push per
        // warning. Escalated alerts are exempt — those are the ones worth a buzz each.
        let mut summary = false;
        if !urgent && self.settings.alert_rollup_threshold > 0 {
            let window =
                std::time::Duration::from_secs(self.settings.alert_rollup_window_min.max(1) * 60);
            let decision = self.rollup.lock().map(|mut r| {
                r.offer(
                    Instant::now(),
                    &title,
                    self.settings.alert_rollup_threshold,
                    window,
                )
            });
            match decision {
                Ok(crate::alert_rollup::Decision::Hold) => return,
                Ok(crate::alert_rollup::Decision::Rollup(text)) => {
                    summary = true;
                    title = "Multiple alerts".to_string();
                    body = text;
                }
                _ => {}
            }
        }
        let (title, body) = (title, body);

        if self.settings.desktop_notify {
            if summary {
                crate::notify::desktop_summary(&title, &body);
            } else {
                crate::notify::desktop(&title, &body);
            }
        }

        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        crate::mqtt::publish_alert(&self.settings, &title, &body, urgent);

        let topic = self.settings.ntfy_topic.trim().to_string();
        if !topic.is_empty() {
            let (http, title, body) = (http.clone(), title.clone(), body.clone());
            let priority = if urgent { "urgent" } else { "high" };
            self.spawner.spawn(async move {
                crate::notify::send_retrying("ntfy push", || {
                    http.post(format!("https://ntfy.sh/{topic}"))
                        .header("Title", title.clone())
                        .header("Priority", priority)
                        .header("Tags", "warning,cloud_with_lightning")
                        .body(body.clone())
                })
                .await;
            });
        }

        // Chat webhooks: same shape (POST JSON), so one closure covers Discord and Slack.
        let mut posts: Vec<(&'static str, String, String, Option<String>)> = Vec::new();
        let discord = self.settings.discord_webhook.trim();
        if !discord.is_empty() {
            posts.push((
                "discord",
                discord.to_string(),
                crate::notify::discord_body(&title, &body),
                None,
            ));
        }
        let slack = self.settings.slack_webhook.trim();
        if !slack.is_empty() {
            posts.push((
                "slack",
                slack.to_string(),
                crate::notify::slack_body(&title, &body),
                None,
            ));
        }
        for (what, url, payload, _) in posts {
            let http = http.clone();
            self.spawner.spawn(async move {
                crate::notify::send_retrying(&format!("{what} webhook"), || {
                    http.post(url.clone())
                        .header("Content-Type", "application/json")
                        .body(payload.clone())
                })
                .await;
            });
        }

        // Matrix wants an authenticated PUT with a transaction id.
        let (hs, room, token) = (
            self.settings.matrix_homeserver.trim().to_string(),
            self.settings.matrix_room.trim().to_string(),
            self.settings.matrix_token.trim().to_string(),
        );
        if !hs.is_empty() && !room.is_empty() && !token.is_empty() {
            let txn = crate::notify::matrix_transaction_id();
            let url = crate::notify::matrix_url(&hs, &room, txn);
            let payload = crate::notify::matrix_body(&title, &body);
            self.spawner.spawn(async move {
                crate::notify::send_retrying("matrix webhook", || {
                    http.put(url.clone())
                        .bearer_auth(token.clone())
                        .header("Content-Type", "application/json")
                        .body(payload.clone())
                })
                .await;
            });
        }
    }

    /// Fetch the Piper voice model into the data directory.
    ///
    /// The model and the `.onnx.json` beside it are both required — Piper reads its sample rate
    /// and phoneme table from the JSON — so a download that gets one and not the other is a
    /// failure, not a half-success. Written to a `.part` file and renamed, so an interrupted
    /// download cannot leave a truncated model that Piper would then crash on.
    ///
    // ponytail: no pinned hash. The download is https from Piper's own voice repository and both
    // files are validated (the JSON parses, the model is the size of a model); pinning a digest
    // means pinning a version, and I could not verify one offline to pin.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn download_voice(&self, id: String) {
        let Some(path) = crate::speech::voice_path(&id) else {
            crate::speech::set_voice_status(false, "no data directory to download into");
            return;
        };
        let Some(url) = crate::speech::voice_url(&id) else {
            crate::speech::set_voice_status(false, "that is not a Piper voice id");
            return;
        };
        let http = self.http.clone();
        self.spawner.spawn(async move {
            let cfg_url = format!("{url}.json");
            let cfg_path = path.with_extension("onnx.json");
            if let Some(dir) = path.parent() {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    crate::speech::set_voice_status(
                        false,
                        format!("could not create {dir:?}: {e}"),
                    );
                    return;
                }
            }
            crate::speech::set_voice_status(true, "downloading voice (~60 MB)…");
            let get = |url: String| {
                let http = http.clone();
                async move {
                    http.get(url)
                        .send()
                        .await?
                        .error_for_status()?
                        .bytes()
                        .await
                }
            };
            let cfg = match get(cfg_url).await {
                Ok(b) => b,
                Err(e) => {
                    crate::speech::set_voice_status(false, format!("voice config failed: {e}"));
                    return;
                }
            };
            if serde_json::from_slice::<serde_json::Value>(&cfg).is_err() {
                crate::speech::set_voice_status(false, "voice config was not JSON; refusing it");
                return;
            }
            let model = match get(url).await {
                Ok(b) => b,
                Err(e) => {
                    crate::speech::set_voice_status(false, format!("voice download failed: {e}"));
                    return;
                }
            };
            // A medium-quality Piper voice is tens of megabytes; anything tiny is an error page
            // that happened to arrive with a 200.
            if model.len() < 1_000_000 {
                crate::speech::set_voice_status(false, "download was too small to be a voice");
                return;
            }
            if id == crate::speech::DEFAULT_VOICE {
                use sha2::Digest;
                let digest = format!("{:x}", sha2::Sha256::digest(&model));
                if digest != crate::speech::AMY_SHA256 {
                    crate::speech::set_voice_status(false, "Amy checksum failed; speech unavailable");
                    return;
                }
            }
            let part = path.with_extension("part");
            let wrote = std::fs::write(&part, &model)
                .and_then(|()| std::fs::rename(&part, &path))
                .and_then(|()| std::fs::write(&cfg_path, &cfg));
            match wrote {
                Ok(()) => crate::speech::set_voice_status(false, "voice ready"),
                Err(e) => {
                    crate::speech::set_voice_status(false, format!("writing the voice failed: {e}"))
                }
            }
        });
    }
}
