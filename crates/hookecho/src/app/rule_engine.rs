use super::*;

impl HookEchoApp {
    /// Run the user's scan rules over one volume's detections.
    ///
    /// Once per volume, not per frame: the same reason `check_rain_arrival` keys on the volume.
    /// Called with every scan detector's hits already computed — including detectors whose layer
    /// is off, which is what makes a rule independent of what happens to be drawn.
    pub(super) fn evaluate_scan_rules(
        &mut self,
        idx: usize,
        tds: &[wxdata::tds::TdsHit],
        tbss: &[wxdata::dualpol::TbssHit],
        zdr: &[wxdata::dualpol::ZdrColumnHit],
        couplets: &[wxdata::rotation::CoupletHit],
    ) {
        use crate::rules::Detection;
        use crate::settings::RuleTrigger as T;
        if !self.views[idx].timeline.following
            || self.settings.alert_rules.iter().all(|r| !r.enabled)
        {
            return;
        }
        let key = self.volume_key(idx);
        if self.rules_key.as_ref() == Some(&key) {
            return;
        }
        self.rules_key = Some(key);
        // Strengths in the units the rule is written in: knots for rotation, and nothing for the
        // signatures that are their own answer.
        let hits = |t: &T| -> Vec<Detection> {
            match t {
                T::Tds => tds.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
                T::Tbss => tbss.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
                T::ZdrColumn => zdr.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
                T::Rotation => couplets
                    .iter()
                    .map(|h| Detection::with_strength(h.lon, h.lat, h.vrot_ms as f64 * 1.943_844))
                    .collect(),
                _ => Vec::new(),
            }
        };
        // Every scan detector's hits are remembered, not only the armed ones: a compound rule
        // asks about a trigger no rule is armed on all the time ("rotation and also a TDS").
        for t in [T::Tds, T::Tbss, T::ZdrColumn, T::Rotation] {
            let h = hits(&t);
            self.note_hits(&t, &h);
        }
        let recent = self.recent_for_rules();
        for rule in self.settings.alert_rules.clone() {
            if !rule.enabled || !rule.trigger.is_scan() {
                continue;
            }
            // The closest qualifying detection is the one worth naming.
            let hit = hits(&rule.trigger)
                .into_iter()
                .filter(|h| crate::rules::matches(&rule, h, &self.settings))
                .min_by(|a, b| {
                    let d = |h: &Detection| self.distance_from_radar_km(idx, h.lon, h.lat);
                    d(a).total_cmp(&d(b))
                });
            let Some(hit) = hit else { continue };
            if !crate::rules::compound_ok(&rule, &hit, &recent) {
                continue;
            }
            self.fire_rule(&rule, &hit);
        }
    }

    /// Run the rules on `trigger` over a freshly built lightning grid (density, or its rate of
    /// rise).
    ///
    /// The grid's own cell is the detection: a cell whose flash count clears the rule's threshold
    /// is somewhere worth knowing about. Cooldowns are per rule and place, as everywhere else.
    pub(super) fn evaluate_grid_rules(
        &mut self,
        trigger: crate::settings::RuleTrigger,
        field: &wxdata::mrms::MrmsField,
    ) {
        use crate::rules::Detection;
        let rules: Vec<crate::settings::AlertRule> = self
            .settings
            .alert_rules
            .iter()
            .filter(|r| r.enabled && r.trigger == trigger)
            .cloned()
            .collect();
        if rules.is_empty() || field.nx == 0 || field.ny == 0 {
            return;
        }
        let (dx, dy) = (
            (field.lon_east - field.lon_west) / field.nx as f64,
            (field.lat_north - field.lat_south) / field.ny as f64,
        );
        for rule in rules {
            // The busiest qualifying cell — a rule about lightning wants the worst of it.
            let best = field
                .values
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_finite() && **v > 0.0)
                .map(|(i, v)| {
                    let (x, y) = (i % field.nx, i / field.nx);
                    Detection::with_strength(
                        field.lon_west + (x as f64 + 0.5) * dx,
                        field.lat_north - (y as f64 + 0.5) * dy,
                        *v as f64,
                    )
                })
                .filter(|h| crate::rules::matches(&rule, h, &self.settings))
                .max_by(|a, b| {
                    a.strength
                        .unwrap_or(0.0)
                        .total_cmp(&b.strength.unwrap_or(0.0))
                });
            if let Some(hit) = best {
                self.note_hits(&trigger, &[hit]);
                if crate::rules::compound_ok(&rule, &hit, &self.recent_for_rules()) {
                    self.fire_rule(&rule, &hit);
                }
            }
        }
    }

    /// Run the ProbSevere rules over the freshly fetched storm probabilities.
    pub(super) fn evaluate_probsevere_rules(&mut self, feats: &[GeoFeature]) {
        use crate::rules::Detection;
        let rules: Vec<crate::settings::AlertRule> = self
            .settings
            .alert_rules
            .iter()
            .filter(|r| r.enabled && r.trigger == crate::settings::RuleTrigger::ProbSevere)
            .cloned()
            .collect();
        if rules.is_empty() {
            return;
        }
        // One detection per storm: its centroid, carrying the Severe percentage.
        let storms: Vec<Detection> = feats
            .iter()
            .filter_map(|f| {
                let pct = crate::rules::probsevere_percent(&f.detail)?;
                let ring = f.rings.first()?;
                let n = ring.len().max(1) as f64;
                let (lon, lat) = ring
                    .iter()
                    .fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
                Some(Detection::with_strength(lon / n, lat / n, pct))
            })
            .collect();
        for rule in rules {
            let worst = storms
                .iter()
                .filter(|h| crate::rules::matches(&rule, h, &self.settings))
                .max_by(|a, b| {
                    a.strength
                        .unwrap_or(0.0)
                        .total_cmp(&b.strength.unwrap_or(0.0))
                })
                .copied();
            if let Some(hit) = worst {
                self.note_hits(&crate::settings::RuleTrigger::ProbSevere, &[hit]);
                if crate::rules::compound_ok(&rule, &hit, &self.recent_for_rules()) {
                    self.fire_rule(&rule, &hit);
                }
            }
        }
    }

    /// Kilometres from the pane's radar to a point — how "closest detection" is judged.
    fn distance_from_radar_km(&self, idx: usize, lon: f64, lat: f64) -> f64 {
        let Some(site) = self.views[idx]
            .site
            .as_deref()
            .and_then(wxdata::sites::site_by_id)
        else {
            return 0.0;
        };
        crate::geo::great_circle([site.longitude as f64, site.latitude as f64], [lon, lat]).0
    }

    /// Kick off a backtest of one rule against an archive day, on the shared runtime.
    ///
    /// The site is whichever radar the active pane is on: a rule about a place is only replayable
    /// against a radar that can see it, and the pane the user is looking at is the best guess
    /// anyone can make without asking.
    pub(super) fn start_backtest(&mut self, rule_idx: usize, day: chrono::NaiveDate, wfo: String) {
        let Some(rule) = self.settings.alert_rules.get(rule_idx).cloned() else {
            return;
        };
        let Some(site) = self.views[self.active].site.clone() else {
            return;
        };
        let shared: crate::backtest::Shared = Default::default();
        self.rules_window.backtest = Some(shared.clone());
        let settings = self.settings.clone();
        self.spawner
            .spawn(crate::backtest::run(site, day, wfo, rule, settings, shared));
    }

    /// Remember detections so a compound rule can ask about them next pass, and forget anything
    /// older than the compound window.
    fn note_hits(
        &mut self,
        trigger: &crate::settings::RuleTrigger,
        hits: &[crate::rules::Detection],
    ) {
        let window = std::time::Duration::from_secs_f64(crate::rules::COMPOUND_WINDOW_MIN * 60.0);
        self.recent_hits.retain(|(_, _, t)| t.elapsed() < window);
        for h in hits {
            self.recent_hits.push((trigger.clone(), *h, Instant::now()));
        }
    }

    /// The recent detections in the shape `rules::compound_ok` wants.
    pub(super) fn recent_for_rules(&self) -> Vec<crate::rules::RecentHit> {
        self.recent_hits
            .iter()
            .map(|(trigger, hit, t)| crate::rules::RecentHit {
                trigger: trigger.clone(),
                hit: *hit,
                age_min: t.elapsed().as_secs_f64() / 60.0,
            })
            .collect()
    }

    /// Deliver a rule's alert, unless its cooldown for this place is still running.
    ///
    /// Keyed by rule *and* place, so a rule watching two zones can speak about each of them.
    fn fire_rule(&mut self, rule: &crate::settings::AlertRule, hit: &crate::rules::Detection) {
        self.fire_rule_named(rule, hit, None);
    }

    /// [`Self::fire_rule`], with the body spelled out. Warning rules name the event they matched,
    /// which the trigger label alone does not carry.
    pub(super) fn fire_rule_named(
        &mut self,
        rule: &crate::settings::AlertRule,
        hit: &crate::rules::Detection,
        detail: Option<String>,
    ) {
        let place = crate::rules::place_label(&rule.place, &self.settings);
        let key = format!("{}:{place}", rule.id);
        let cooldown = std::time::Duration::from_secs(u64::from(rule.cooldown_min) * 60);
        if self
            .rules_fired
            .get(&key)
            .is_some_and(|t| t.elapsed() < cooldown)
        {
            return;
        }
        self.rules_fired.insert(key, Instant::now());
        let title = format!("\u{25c9} {}", rule.title());
        let body = match (detail, hit.strength) {
            (Some(d), _) => format!("{d} at {place}"),
            (None, Some(v)) => format!("{} \u{2014} {v:.0} at {place}", rule.trigger.label()),
            (None, None) => format!("{} at {place}", rule.trigger.label()),
        };
        if rule.snapshot {
            // Same one-picture-per-pass rule the warning snapshot follows: newest wins.
            self.snapshot_push = Some(format!("{title} — {place}"));
        }
        self.notify_alert(&title, &body, rule.urgent);
        if let Some(sound) = rule.sound.clone() {
            if self.settings.alert_sound && !self.settings.mute_alerts {
                self.play_alert(&sound);
            }
        }
        self.banner(title, body);
    }

    /// Chime + push when cloud-to-ground lightning density exceeds a small threshold within ~15 km
    /// of any saved location. Debounced per location (re-alerts only after ≥10 min of quiet) so a
    /// persistent storm doesn't spam. No-op unless the opt-in alarm is enabled and locations exist.
    pub(super) fn check_lightning_proximity(&mut self, field: &wxdata::mrms::MrmsField) {
        if !self.settings.lightning_alarm || self.settings.markers.is_empty() {
            return;
        }
        const RADIUS_KM: f64 = 15.0;
        const DENSITY_MIN: f32 = 0.05; // strikes/km²/min — any recent CG activity nearby
        const COOLDOWN: std::time::Duration = std::time::Duration::from_secs(600);
        let mut fired = false;
        // Collected first: the alert calls below need `&mut self`.
        let near: Vec<(String, String)> = self
            .watched_points()
            .into_iter()
            .filter(|p| field.max_within_km(p.lon, p.lat, RADIUS_KM) >= DENSITY_MIN)
            .map(|p| (p.id, p.name))
            .collect();
        for (id, name) in near {
            let recent = self
                .lightning_alerted
                .get(&id)
                .is_some_and(|t| t.elapsed() < COOLDOWN);
            if recent {
                continue;
            }
            self.lightning_alerted.insert(id, Instant::now());
            self.notify_alert(
                &format!("⚡ Lightning near {name}"),
                &format!("Cloud-to-ground strikes within {RADIUS_KM:.0} km of {name}"),
                false,
            );
            self.banner(
                format!("⚡ Lightning near {name}"),
                format!("within {RADIUS_KM:.0} km"),
            );
            fired = true;
        }
        if fired && self.settings.alert_sound {
            self.play_alert(&self.settings.lightning_sound.clone());
        }
    }
}
