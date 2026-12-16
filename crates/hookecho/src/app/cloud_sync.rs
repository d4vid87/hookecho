use super::*;

impl HookEchoApp {
    /// Start sign-in with a fresh inbox; results from any prior account are discarded.
    pub(super) fn sync_sign_in(&mut self) {
        let id = self.settings.sync_client_id.trim().to_string();
        if id.is_empty() {
            self.sync_status = "Add your OAuth client id first (see docs/sync.md)".into();
            return;
        }
        self.sync_session.cancel();
        self.sync_login = None;
        match crate::cloud::start_login(&id) {
            Ok(pending) => {
                self.sync_status = match crate::platform::open_url(&pending.url) {
                    Ok(()) => "Finish in the browser window that just opened…".into(),
                    Err(e) => format!("Open the sign-in link below ({e})"),
                };
                self.sync_login = Some(pending);
            }
            Err(e) => self.sync_status = format!("Sign-in failed: {e}"),
        }
    }

    fn poll_login(&mut self) {
        let Some(code) = self.sync_login.as_ref().and_then(|p| p.rx.try_recv().ok()) else { return };
        let Some(pending) = self.sync_login.take() else { return };
        let code = match code {
            Ok(c) => c,
            Err(e) => { self.sync_status = format!("Sign-in failed: {e}"); return; }
        };
        let (id, secret) = (
            self.settings.sync_client_id.trim().to_string(),
            self.settings.sync_client_secret.trim().to_string(),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_status = "Finishing sign-in…".into();
        let abort = self.spawner.spawn_abortable(async move {
            let msg = match crate::cloud::exchange(&id, &secret, &code, &pending.verifier, &pending.redirect).await {
                Ok(t) => SyncMsg::Signed(t),
                Err(e) => SyncMsg::Error(e),
            };
            let _ = tx.send(msg);
        });
        self.sync_session.start(rx, abort);
    }

    pub(super) fn sync_sign_out(&mut self) {
        self.sync_session.cancel();
        self.sync_login = None;
        crate::cloud::Tokens::forget();
        self.sync_tokens = None;
        self.sync_checked = None;
        self.sync_state = crate::cloud::SyncState::default();
        self.sync_state.save();
        self.sync_status = "Signed out".into();
    }

    pub(super) fn sync_now(&mut self) { self.sync_start(false); }

    /// Forced push is only the explicit "Keep this device" conflict choice. Capture the current
    /// settings here, including any edits made while the conflict dialog was open.
    pub(super) fn sync_start(&mut self, keep_device: bool) {
        if self.sync_session.busy() || self.sync_login.is_some()
            || (self.sync_session.conflict.is_some() && !keep_device) { return; }
        let Some(tokens) = self.sync_tokens.clone() else {
            self.sync_status = "Not signed in".into(); return;
        };
        self.sync_checked = Some(wxdata::clock::Instant::now());
        let started_revision = match crate::cloud::settings_revision(&self.settings) {
            Ok(revision) => revision,
            Err(e) => { self.sync_status = format!("Sync failed: {e}"); return; }
        };
        let settings = self.settings.clone();
        let st = self.sync_state.clone();
        let (id, secret) = (
            self.settings.sync_client_id.trim().to_string(),
            self.settings.sync_client_secret.trim().to_string(),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_checked = Some(wxdata::clock::Instant::now());
        self.sync_status = "Syncing…".into();
        let abort = self.spawner.spawn_abortable(async move {
            let (body, hash) = match crate::cloud::settings_snapshot(&settings) {
                Ok(prepared) => prepared,
                Err(e) => { let _ = tx.send(SyncMsg::Error(e)); return; }
            };
            let mut tokens = tokens;
            let access = match crate::cloud::access_token(&id, &secret, &mut tokens).await {
                Ok(a) => a,
                Err(e) => { let _ = tx.send(SyncMsg::Error(e)); return; }
            };
            if tx.send(SyncMsg::Signed(tokens)).is_err() { return; }
            let remote = match crate::cloud::fetch(&access).await {
                Ok(r) => r,
                Err(e) => { let _ = tx.send(SyncMsg::Error(e)); return; }
            };
            let remote_changed = remote.as_ref().is_some_and(|r| r.modified != st.remote_modified);
            let action = if keep_device { crate::cloud::Action::Push }
                else { crate::cloud::decide(hash != st.local_hash, remote_changed, remote.is_some()) };
            let msg = match (action, remote) {
                (crate::cloud::Action::Push, remote) => {
                    match crate::cloud::push(&access, remote.as_ref().map(|r| r.id.as_str()), body).await {
                        Ok(modified) => SyncMsg::Pushed { modified, hash },
                        Err(e) => SyncMsg::Error(e),
                    }
                }
                (crate::cloud::Action::Pull | crate::cloud::Action::Conflict, Some(remote)) => {
                    match crate::cloud::pulled_hash(&settings, &remote.body) {
                        Ok(hash) => SyncMsg::Pulled {
                            remote, started_revision, conflict: action == crate::cloud::Action::Conflict,
                            hash, resolve_conflict: false,
                        },
                        Err(e) => SyncMsg::Error(e),
                    }
                },
                _ => SyncMsg::UpToDate,
            };
            let _ = tx.send(msg);
        });
        self.sync_session.start(rx, abort);
    }

    const SYNC_SECS: u64 = 300;

    pub(super) fn poll_sync(&mut self, ctx: &egui::Context) {
        self.poll_login();
        while let Some(msg) = self.sync_session.next_message() {
            match msg {
                SyncMsg::Signed(t) => {
                    let first = self.sync_tokens.is_none();
                    // Only this active inbox can persist credentials. Sign-out drops it first.
                    t.save();
                    self.sync_tokens = Some(t);
                    if first {
                        self.settings.sync_enabled = true;
                        self.sync_checked = None;
                        self.sync_status = "Signed in".into();
                    }
                }
                SyncMsg::Pulled { remote, started_revision, conflict, hash, resolve_conflict } => {
                    let current = crate::cloud::settings_revision(&self.settings);
                    match current {
                        Ok(current) => {
                            if resolve_conflict && current == started_revision && !conflict {
                                self.sync_apply_remote(&remote, hash, ctx);
                            } else if let Some(remote) = self.sync_session.receive_pull(remote, started_revision, current, conflict) {
                                self.sync_apply_remote(&remote, hash, ctx);
                            } else {
                                self.sync_status = "Settings changed on both sides. Choose which copy to keep.".into();
                            }
                        }
                        Err(e) => self.sync_status = format!("Sync failed: {e}"),
                    }
                }
                SyncMsg::Pushed { modified, hash } => {
                    self.sync_state = crate::cloud::SyncState {
                        remote_modified: modified, local_hash: hash, last_sync: crate::share::now(),
                    };
                    self.sync_state.save();
                    self.sync_session.conflict = None;
                    self.sync_status = "Settings pushed to Drive".into();
                }
                SyncMsg::UpToDate => {
                    self.sync_state.last_sync = crate::share::now();
                    self.sync_state.save();
                    self.sync_status = "Up to date".into();
                }
                SyncMsg::Error(e) => self.sync_status = format!("Sync failed: {e}"),
            }
        }
        if self.settings.sync_enabled && self.sync_tokens.is_some()
            && self.sync_checked.is_none_or(|t| t.elapsed().as_secs() >= Self::SYNC_SECS) {
            self.sync_now();
        }
    }

    pub(super) fn sync_use_drive(&mut self) {
        if self.sync_session.busy() || self.sync_tokens.is_none() { return; }
        let Some(remote) = self.sync_session.conflict.clone() else { return };
        let started_revision = match crate::cloud::settings_revision(&self.settings) {
            Ok(revision) => revision,
            Err(e) => { self.sync_status = format!("Sync failed: {e}"); return; }
        };
        let settings = self.settings.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_status = "Preparing Drive settings…".into();
        let abort = self.spawner.spawn_abortable(async move {
            let msg = match crate::cloud::pulled_hash(&settings, &remote.body) {
                Ok(hash) => SyncMsg::Pulled { remote, started_revision, conflict: false, hash, resolve_conflict: true },
                Err(e) => SyncMsg::Error(e),
            };
            let _ = tx.send(msg);
        });
        self.sync_session.start(rx, abort);
    }

    fn sync_apply_remote(&mut self, remote: &crate::cloud::Remote, hash: u64, ctx: &egui::Context) {
        match self.apply_synced(&remote.body, ctx) {
            Ok(()) => {
                self.sync_state = crate::cloud::SyncState {
                    remote_modified: remote.modified.clone(), local_hash: hash, last_sync: crate::share::now(),
                };
                self.sync_state.save();
                self.sync_session.conflict = None;
                self.sync_status = "Settings pulled from Drive".into();
            }
            Err(e) => self.sync_status = format!("Sync failed: {e}"),
        }
    }

    fn apply_synced(&mut self, body: &str, ctx: &egui::Context) -> Result<(), String> {
        let local = serde_json::to_value(&self.settings).map_err(|e| e.to_string())?;
        let merged = crate::cloud::merge_in(&local, body)?;
        let settings: crate::settings::Settings = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.persistence.flush();
            self.drain_persistence();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            settings.save_checked()?;
            self.saved = settings.clone();
        }
        self.settings = settings;
        self.invalidate_placefiles();
        self.settings_save_error = None;
        self.restore_overlay_settings();
        self.palettes.reload(&self.settings.palette_paths());
        self.sync_placefiles(ctx);
        crate::platform::set_battery_saver(self.settings.battery_saver);
        self.settings_checked = None;
        Ok(())
    }

    /// How often our own fix goes out on both transports. Fast enough to follow a chase vehicle,
    /// slow enough to be free on a metered connection.
    const SHARE_SECS: u64 = 10;

    /// Push our position out and pull everyone else's in. Sharing runs whenever the setting is on
    /// — receiving works even with no fix of our own, which is the desktop-at-home half of it.
    pub(super) fn sync_share(&mut self, ctx: &egui::Context) {
        if !self.settings.share_position {
            if self.share.is_some() {
                self.share = None;
                self.peers.clear();
            }
            return;
        }
        let share = self.share.get_or_insert_with(crate::share::Share::start);
        if share.drain(&mut self.peers) {
            ctx.request_repaint();
        }
        let due = self
            .share_sent
            .is_none_or(|t| t.elapsed().as_secs() >= Self::SHARE_SECS);
        let Some((lon, lat)) = self.chase_pos.filter(|_| due) else {
            return;
        };
        self.share_sent = Some(wxdata::clock::Instant::now());
        let name = if self.settings.share_name.is_empty() {
            "me"
        } else {
            &self.settings.share_name
        };
        let me = share.me(name, lon, lat, &self.settings.share_video_url);
        share.broadcast(&me);
        let relay = self.settings.share_relay.clone();
        if relay.is_empty() {
            return;
        }
        // Relay round trip: hand it our fix, take back the list. One request pair per tick, and
        // failures are logged rather than surfaced — a dead relay must not break chase mode.
        let tx = share.sender();
        let id = share.id.clone();
        let client = self.http.clone();
        self.spawner.spawn(async move {
            let timeout = std::time::Duration::from_secs(Self::SHARE_SECS - 2);
            let body = match serde_json::to_string(&me) {
                Ok(b) => b,
                Err(e) => {
                    log::warn!("share encode failed: {e}");
                    return;
                }
            };
            if let Err(e) = client
                .post(&relay)
                .header("content-type", "application/json")
                .body(body)
                .timeout(timeout)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
            {
                log::warn!("share relay post failed: {e}");
                return;
            }
            let response = match client
                .get(&relay)
                .timeout(timeout)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
            {
                Ok(r) => r,
                Err(e) => {
                    log::warn!("share relay get failed: {e}");
                    return;
                }
            };
            match response.text().await.map_err(|e| e.to_string()).and_then(|t| {
                serde_json::from_str::<Vec<crate::share::Peer>>(&t).map_err(|e| e.to_string())
            }) {
                Ok(list) => {
                    for p in list.into_iter().filter(|p| p.id != id) {
                        let _ = tx.send(p);
                    }
                }
                Err(e) => log::warn!("share relay list unreadable: {e}"),
            }
        });
    }
}
