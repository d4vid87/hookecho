//! MQTT publishing: what this app knows, pushed onto the broker the rest of the house listens to.
//!
//! `--serve` answers questions; nothing there pushes. Home Assistant, Node-RED and a shelf of
//! ESPHome things are all already subscribed to a broker, and an automation that waits for a
//! tornado warning cannot poll for it. Topics under a prefix the user picks:
//!
//! - `<prefix>/status` — the whole [`crate::status`] report as JSON, retained.
//! - `<prefix>/nearest` — the closest tracked storm cell to the home spot, retained.
//! - `<prefix>/alerts` — one message per delivered alert, not retained (an alert is an event; a
//!   subscriber that connects tomorrow must not be handed yesterday's tornado).
//! - `<prefix>/local_warnings` — opt-in verified desktop warnings covering Home, retained with
//!   the time of the successful check and each warning's expiration.
//!
//! Native only: a browser has no TCP socket, and the Android alert path is its own service.
//!
//! Credentials are a user secret — settings.json only, never the shots template, never logged.
//
// ponytail: one broker, one thread each way. Commands are three verbs (site, product, mute), not
// a remote-control protocol — anything richer belongs behind the HTTP server, which already
// answers questions.

use crate::settings::{Marker, Settings};
use crate::status::Spot;
use chrono::{DateTime, Utc};
use rumqttc::{Client, MqttOptions, QoS};
#[path = "mqtt_transport.rs"]
pub(crate) mod transport;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use wxdata::overlay::GeoFeature;

/// A command that arrived from the broker. The app drains these once a frame and applies them,
/// so a house automation can point the window at the storm it just noticed.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// Show this radar site in the active pane.
    Site(String),
    /// Switch the active pane to this product code (`REF`, `VEL`, …).
    Product(String),
    /// Mute or unmute alert sound.
    Mute(bool),
    /// One lightning strike, republished by the user's own relay.
    Strike {
        lon: f64,
        lat: f64,
        time: chrono::DateTime<chrono::Utc>,
    },
}

/// Parse a strike off the strikes topic.
///
/// The payload shape is the one the Home Assistant Blitzortung component republishes — JSON with
/// `lat`, `lon` and a nanosecond-epoch `time` — but leniently: a relay that sends seconds,
/// milliseconds, or no time at all still produces a usable strike, because a strike with a
/// plausible position and a slightly wrong age is worth more than a dropped one.
pub fn parse_strike(payload: &str) -> Option<Cmd> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    let lon = v["lon"].as_f64()?;
    let lat = v["lat"].as_f64()?;
    if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return None;
    }
    let now = chrono::Utc::now();
    let time = match v["time"].as_i64() {
        // Nanoseconds is what the component publishes; the other two are what a hand-rolled
        // relay usually sends. They are orders of magnitude apart, so the magnitude tells them
        // apart without the relay having to say.
        Some(t) if t > 1_000_000_000_000_000 => chrono::DateTime::from_timestamp_nanos(t),
        Some(t) if t > 1_000_000_000_000 => chrono::DateTime::from_timestamp_millis(t)?,
        Some(t) if t > 1_000_000_000 => chrono::DateTime::from_timestamp(t, 0)?,
        _ => now,
    };
    // A strike from the future, or from last week, is a clock problem somewhere upstream. Treat
    // it as "now" rather than dropping it: the position is still real.
    let time = if (time - now).num_seconds().abs() > 3600 {
        now
    } else {
        time
    };
    Some(Cmd::Strike { lon, lat, time })
}

/// Parse one command from its topic suffix and payload.
///
/// Everything arriving here came off a broker, which is a trust boundary even when the broker is
/// on the same machine: a payload is whatever anyone with publish rights felt like sending. Site
/// ids are validated to the shape a site id has, products go through `Moment::from_code`, and
/// anything else is `None` rather than a guess.
pub fn parse_cmd(suffix: &str, payload: &str) -> Option<Cmd> {
    let payload = payload.trim();
    match suffix {
        "site" => {
            let id = payload.to_ascii_uppercase();
            let ok = (3..=5).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric());
            ok.then_some(Cmd::Site(id))
        }
        "product" => {
            let code = payload.to_ascii_uppercase();
            wxdata::level2::Moment::from_code(&code).map(|_| Cmd::Product(code))
        }
        "mute" => match payload.to_ascii_lowercase().as_str() {
            "on" | "1" | "true" | "mute" => Some(Cmd::Mute(true)),
            "off" | "0" | "false" | "unmute" => Some(Cmd::Mute(false)),
            _ => None,
        },
        _ => None,
    }
}

const MAX_PENDING_STRIKES: usize = 2048;
const STRIKES_PER_FRAME: usize = 128;

#[derive(Default)]
struct Inbox {
    controls: Vec<Cmd>,
    strikes: std::collections::VecDeque<Cmd>,
    dropped: usize,
}

impl Inbox {
    fn push(&mut self, cmd: Cmd) {
        if matches!(cmd, Cmd::Strike { .. }) {
            if self.strikes.len() == MAX_PENDING_STRIKES {
                self.strikes.pop_front();
                self.dropped = self.dropped.saturating_add(1);
            }
            self.strikes.push_back(cmd);
        } else {
            // Each control sets an absolute value. Keep the latest of each in arrival order.
            self.controls.retain(|old| std::mem::discriminant(old) != std::mem::discriminant(&cmd));
            self.controls.push(cmd);
        }
    }

    fn take_frame(&mut self) -> Vec<Cmd> {
        let mut frame = std::mem::take(&mut self.controls);
        let count = self.strikes.len().min(STRIKES_PER_FRAME);
        frame.extend(self.strikes.drain(..count));
        frame
    }
}

static INBOX: OnceLock<Mutex<Inbox>> = OnceLock::new();

fn enqueue(cmd: Cmd) {
    if let Some(inbox) = INBOX.get() {
        inbox.lock().unwrap_or_else(|e| e.into_inner()).push(cmd);
    }
}

pub fn drain() -> Vec<Cmd> {
    let Some(inbox) = INBOX.get() else { return Vec::new() };
    let mut inbox = inbox.lock().unwrap_or_else(|e| e.into_inner());
    let dropped = std::mem::take(&mut inbox.dropped);
    let frame = inbox.take_frame();
    drop(inbox);
    if dropped > 0 {
        log::debug!("mqtt: dropped {dropped} oldest pending strikes");
    }
    frame
}

/// The Home Assistant discovery configs, as `(topic, payload)` pairs.
///
/// Published retained so Home Assistant finds the device whenever it restarts, and republished on
/// every reconnect — which is idempotent, since a retained config is overwritten rather than
/// appended.
fn discovery(prefix: &str) -> Vec<(String, String)> {
    discovery_for_identity(prefix, crate::paths::application_id(), crate::paths::application_name())
}

fn discovery_for_identity(prefix: &str, app_id: &str, app_name: &str) -> Vec<(String, String)> {
    let device = serde_json::json!({
        "identifiers": [app_id],
        "name": app_name,
        "manufacturer": "HookEcho",
        "model": "radar",
    });
    vec![
        (
            format!("homeassistant/sensor/{app_id}_status/config"),
            serde_json::json!({
                "name": format!("{app_name} status"),
                "unique_id": format!("{app_id}_status"),
                "state_topic": format!("{prefix}/status"),
                "availability_topic": format!("{prefix}/availability"),
                "expire_after": POLL.as_secs() * 2,
                "value_template": "{{ value_json | length }}",
                "json_attributes_topic": format!("{prefix}/nearest"),
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/sensor/{app_id}_nearest/config"),
            serde_json::json!({
                "name": format!("{app_name} nearest cell"),
                "unique_id": format!("{app_id}_nearest"),
                "state_topic": format!("{prefix}/nearest"),
                "availability_topic": format!("{prefix}/availability"),
                "expire_after": POLL.as_secs() * 2,
                // A cell that is not there is `null`, which has no distance — the sensor goes
                // unavailable rather than reporting a made-up zero.
                "value_template": "{{ value_json.distance_km | default('unavailable') }}",
                "unit_of_measurement": "km",
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/sensor/{app_id}_alerts/config"),
            serde_json::json!({
                "name": format!("{app_name} last alert"),
                "unique_id": format!("{app_id}_alerts"),
                "state_topic": format!("{prefix}/alerts"),
                "value_template": "{{ value_json.title }}",
                "device": device,
            })
            .to_string(),
        ),
        (
            format!("homeassistant/switch/{app_id}_mute/config"),
            serde_json::json!({
                "name": format!("{app_name} mute"),
                "unique_id": format!("{app_id}_mute"),
                "command_topic": format!("{prefix}/cmd/mute"),
                "payload_on": "on",
                "payload_off": "off",
                "optimistic": true,
                "device": device,
            })
            .to_string(),
        ),
    ]
}

/// How often the retained status/nearest topics are refreshed. A volume is ~5 minutes wide and
/// the observation feeds update slower than that, so anything quicker only spends network.
const POLL: Duration = Duration::from_secs(300);

/// The connected client, once [`spawn`] has one. `None` until then, and permanently absent when
/// no broker is configured — [`publish_alert`] is a no-op in both cases.
static CLIENT: OnceLock<Client> = OnceLock::new();

static LOCAL_WARNINGS: OnceLock<Mutex<LocalWarningPublisher>> = OnceLock::new();

struct LocalWarningPublisher {
    topic: String,
    connected: bool,
    latest: Option<(DateTime<Utc>, String)>,
}

impl LocalWarningPublisher {
    fn publish_latest(&self, client: &Client) {
        if let Some((_, payload)) = &self.latest {
            if let Err(error) =
                client.try_publish(&self.topic, QoS::AtLeastOnce, true, payload.as_bytes())
            {
                log::debug!("mqtt: publish to {} failed: {error}", self.topic);
            }
        }
    }
}

/// A topic prefix the user typed, made safe to concatenate onto.
///
/// **Trust boundary**: `#` and `+` are MQTT wildcards and are illegal in a topic being published
/// to; a broker drops the whole publish (or the connection) rather than guessing. Empty segments
/// from a stray `/` are legal but publish to a topic nobody can type back, so they go too.
fn clean_prefix(raw: &str) -> String {
    let cleaned: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains(['#', '+']))
        .collect();
    if cleaned.is_empty() {
        crate::paths::application_id().to_string()
    } else {
        cleaned.join("/")
    }
}

/// The JSON one alert is published as. A subscriber wants the fields apart, not a sentence to
/// parse back out — `title` is the warning, `body` is where and until when.
fn alert_payload(title: &str, body: &str, urgent: bool) -> String {
    serde_json::json!({
        "title": title,
        "body": body,
        "urgent": urgent,
        "time": chrono::Utc::now().to_rfc3339(),
    })
    .to_string()
}

/// Start publishing, if a broker is configured and one is not running already.
///
/// Separate workers: rumqttc's event loop must be driven by someone, and the status poll blocks on
/// feeds for seconds at a time, so it cannot be the same one.
pub fn spawn(settings: &Settings, subscribe: bool) {
    let host = settings.mqtt_host.trim().to_string();
    if host.is_empty() || CLIENT.get().is_some() {
        return;
    }
    let prefix = clean_prefix(&settings.mqtt_prefix);
    // Containers on different hosts commonly share the same process ID.
    let nonce = crate::settings::new_marker_id();
    let mut opts = MqttOptions::new(
        format!("he-{:x}-{nonce}", std::process::id()),
        host,
        settings.mqtt_port,
    );
    opts.set_last_will(rumqttc::LastWill::new(
        format!("{prefix}/availability"), "offline", QoS::AtLeastOnce, true,
    ));
    opts.set_keep_alive(Duration::from_secs(30));
    let user = settings.mqtt_user.trim();
    let credentials = (!user.is_empty()).then_some((user, settings.mqtt_pass.as_str()));
    if let Err(error) = transport::configure(&mut opts, settings.mqtt_tls, credentials) {
        log::error!("MQTT disabled: {error}");
        return;
    }
    // Capacity is the publish queue, not a message history: an outbreak is a few dozen alerts.
    let (client, mut conn) = Client::new(opts, 64);
    if CLIENT.set(client.clone()).is_err() {
        return;
    }
    log::info!("mqtt: publishing under {prefix}/");

    let discovery_on = settings.mqtt_discovery;
    if subscribe && settings.mqtt_local_warnings {
        let _ = LOCAL_WARNINGS.set(Mutex::new(LocalWarningPublisher {
            topic: format!("{prefix}/local_warnings"),
            connected: false,
            latest: None,
        }));
    }
    if subscribe {
        INBOX.get_or_init(Mutex::default);
    }
    let cmd_prefix = format!("{prefix}/cmd/");
    // Empty means off, and it stays off in a `--serve` process for the same reason commands do:
    // nothing there drains the channel.
    let strikes_topic = if subscribe {
        settings.strikes_topic.trim().to_string()
    } else {
        String::new()
    };
    // Blocking control sends must never run on the sole connection consumer.
    // Coalesce repeated reconnects while the control worker is still busy.
    let (reconnect, connections) = std::sync::mpsc::sync_channel(1);
    let receive_strikes = !strikes_topic.is_empty();
    let control = client.clone();
    let sub_client = client.clone();
    let sub_prefix = prefix.clone();
    std::thread::spawn(move || {
        while connections.recv().is_ok() {
            if subscribe {
                let topic = format!("{sub_prefix}/cmd/#");
                if let Err(e) = control.subscribe(&topic, QoS::AtLeastOnce) {
                    log::warn!("mqtt: subscribing to {topic} failed: {e}");
                }
            }
            if !strikes_topic.is_empty() {
                // At most once: a strike that arrives late is worth less than the
                // bandwidth of redelivering it, and there are thousands an hour.
                if let Err(e) = control.subscribe(&strikes_topic, QoS::AtMostOnce) {
                    log::warn!("mqtt: subscribing to {strikes_topic} failed: {e}");
                }
            }
            if discovery_on {
                for (topic, payload) in discovery(&sub_prefix) {
                    publish(&control, &topic, payload, true);
                }
            }
        }
    });
    std::thread::spawn(move || {
        // Iterating the connection *is* the reconnect loop — rumqttc yields the error and then
        // tries again, so this only ends when the process does.
        for event in conn.iter() {
            match event {
                // A fresh connection is where subscriptions and retained configs go: this fires
                // again after every reconnect, and both are idempotent.
                Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => {
                    if let Some(mut warnings) =
                        LOCAL_WARNINGS.get().and_then(|state| state.lock().ok())
                    {
                        warnings.connected = true;
                        warnings.publish_latest(&sub_client);
                    }
                    let _ = reconnect.try_send(());
                }
                Ok(rumqttc::Event::Incoming(rumqttc::Packet::Publish(p))) => {
                    let payload = String::from_utf8_lossy(&p.payload);
                    let Some(suffix) = p.topic.strip_prefix(&cmd_prefix) else {
                        // Anything else on this connection is a strike, since the strikes topic
                        // is the only other thing subscribed. Unparseable ones are silent: a
                        // wildcard topic carries the network's own housekeeping messages too,
                        // and warning per message would be thousands of lines an hour.
                        if receive_strikes {
                            if let Some(cmd) = parse_strike(&payload) {
                                enqueue(cmd);
                            }
                        }
                        continue;
                    };
                    match parse_cmd(suffix, &payload) {
                        Some(cmd) => {
                            enqueue(cmd);
                        }
                        None => log::warn!("mqtt: ignoring {} = {payload:?}", p.topic),
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    if let Some(mut warnings) =
                        LOCAL_WARNINGS.get().and_then(|state| state.lock().ok())
                    {
                        warnings.connected = false;
                    }
                    log::debug!("mqtt: {e}");
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        }
    });

    let spots = crate::status::spots(settings, None);
    std::thread::spawn(move || status_loop(client, prefix, spots));
}

/// Publish the retained topics forever. Builds its own runtime: the callers are the GUI (whose
/// runtime is busy drawing) and `--serve` (whose runtime answers requests).
fn status_loop(client: Client, prefix: String, spots: Vec<Spot>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        log::warn!("mqtt: no runtime for the status poll");
        return;
    };
    let http = reqwest::Client::new();
    loop {
        match rt.block_on(crate::status::collect(&http, &spots)) {
            Ok(report) => {
                if let Ok(json) = serde_json::to_string(&report) {
                    publish(&client, &format!("{prefix}/status"), json, true);
                }
                // The home spot's cell is the one an automation acts on ("is anything coming
                // here"); the rest of the report is in `/status` for whoever wants it.
                let home = report.iter().find(|s| s.home).or_else(|| report.first());
                let nearest = home.and_then(|s| s.nearest_cell.as_ref());
                let payload = match nearest {
                    Some(c) => serde_json::to_string(c).unwrap_or_else(|_| "null".to_string()),
                    // Explicitly null, not silence: "nothing is being tracked" is an answer, and a
                    // retained topic that stops updating looks the same as a dead app otherwise.
                    None => "null".to_string(),
                };
                publish(&client, &format!("{prefix}/nearest"), payload, true);
                publish(&client, &format!("{prefix}/availability"), "online".into(), true);
            }
            Err(e) => {
                log::warn!("mqtt: status collect failed: {e}");
                publish(&client, &format!("{prefix}/availability"), "offline".into(), true);
            }
        }
        std::thread::sleep(POLL);
    }
}

/// One publish, with the failure logged and swallowed — a broker being down is not a reason for
/// the app to stop drawing radar.
fn publish(client: &Client, topic: &str, payload: String, retain: bool) {
    if let Err(e) = client.publish(topic, QoS::AtLeastOnce, retain, payload) {
        log::debug!("mqtt: publish to {topic} failed: {e}");
    }
}

/// Push one alert, if a broker is connected. Called from the same place the webhooks are, so
/// quiet hours and outbreak rollup have already had their say.
pub fn publish_alert(settings: &Settings, title: &str, body: &str, urgent: bool) {
    let Some(client) = CLIENT.get() else {
        return;
    };
    let topic = format!("{}/alerts", clean_prefix(&settings.mqtt_prefix));
    if let Err(error) = client.try_publish(&topic, QoS::AtLeastOnce, false, alert_payload(title, body, urgent)) {
        log::warn!("mqtt: could not queue alert for {topic}: {error}");
    }
}

fn local_warnings_payload(
    home: Option<&Marker>,
    features: &[GeoFeature],
    checked_at: DateTime<Utc>,
) -> serde_json::Value {
    let mut local = Vec::new();
    if let Some(home) = home {
        for feature in features {
            let Some(alert) = feature.alert.as_ref() else {
                continue;
            };
            let Some(expires) = alert.expires else {
                continue;
            };
            if !alert.nws_inline
                || !matches!(
                    alert.event.as_str(),
                    "Tornado Warning" | "Severe Thunderstorm Warning"
                )
                || expires <= checked_at
                || alert.sent_at.is_some_and(|sent| sent > checked_at)
                || !feature.contains(home.lon, home.lat)
            {
                continue;
            }
            if alert
                .vtec
                .as_deref()
                .and_then(wxdata::vtec::Vtec::parse)
                .is_some_and(|vtec| {
                    matches!(
                        vtec.action,
                        wxdata::vtec::Action::Ended | wxdata::vtec::Action::Upgraded
                    )
                })
            {
                continue;
            }
            local.push((alert, expires));
        }
    }
    local.sort_by_key(|(alert, _)| {
        (
            alert.event != "Tornado Warning",
            std::cmp::Reverse(alert.sent_at),
        )
    });
    let mut seen = std::collections::HashSet::new();
    let warnings: Vec<_> = local
        .into_iter()
        .filter(|(alert, _)| seen.insert(alert.event_key()))
        .map(|(alert, expires)| {
            serde_json::json!({
                "id": alert.id,
                "event": alert.event,
                "area": alert.area,
                "expires_at": expires,
            })
        })
        .collect();
    serde_json::json!({
        "place": home.map(|marker| if marker.name.trim().is_empty() { "Home" } else { &marker.name }),
        "checked_at": checked_at,
        "warnings": warnings,
    })
}

/// Replace the retained desktop state after a successful live alert check. Remember only the
/// latest check while disconnected and preserve its original timestamp when reconnecting.
pub fn publish_local_warnings(
    home: Option<&Marker>,
    features: &[GeoFeature],
    checked_at: DateTime<Utc>,
) {
    let (Some(client), Some(mut publisher)) = (
        CLIENT.get(),
        LOCAL_WARNINGS.get().and_then(|state| state.lock().ok()),
    ) else {
        return;
    };
    if publisher
        .latest
        .as_ref()
        .is_some_and(|(previous, _)| checked_at <= *previous)
    {
        return;
    }
    publisher.latest = Some((
        checked_at,
        local_warnings_payload(home, features, checked_at).to_string(),
    ));
    if publisher.connected {
        publisher.publish_latest(client);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_warnings_require_an_active_actual_polygon_covering_home() {
        let home: crate::settings::Marker = serde_json::from_value(serde_json::json!({
            "id": "home", "name": "Home", "lon": -97.5, "lat": 35.5, "home": true
        }))
        .unwrap();
        let polygon = serde_json::json!({
            "type": "Polygon", "coordinates": [[[-98, 35], [-97, 35], [-97, 36], [-98, 36], [-98, 35]]]
        });
        let nearby = serde_json::json!({
            "type": "Polygon", "coordinates": [[[-97, 35], [-96, 35], [-96, 36], [-97, 36], [-97, 35]]]
        });
        let feature = |id: &str,
                       event: &str,
                       status: &str,
                       expires: &str,
                       geometry: &serde_json::Value| {
            serde_json::json!({
                "type": "Feature", "geometry": geometry, "properties": {
                    "id": id, "event": event, "status": status, "expires": expires, "areaDesc": "Cleveland County"
                }
            })
        };
        let until = "2026-12-04T21:00:00Z";
        let tornado = feature("live", "Tornado Warning", "Actual", until, &polygon);
        let body = serde_json::json!({ "type": "FeatureCollection", "features": [
            feature("nearby", "Tornado Warning", "Actual", until, &nearby),
            feature("exercise", "Tornado Warning", "Exercise", until, &polygon),
            feature("county", "Tornado Warning", "Actual", until, &serde_json::Value::Null),
            feature("expired", "Tornado Warning", "Actual", "2026-12-04T20:00:00Z", &polygon),
            feature("other", "Tornado Watch", "Actual", until, &polygon),
            feature("severe", "Severe Thunderstorm Warning", "Actual", until, &polygon),
            tornado.clone(), tornado
        ]});
        let features = wxdata::alerts::parse_alerts(&body.to_string()).unwrap();
        let checked_at = "2026-12-04T20:00:00Z".parse().unwrap();
        let payload = local_warnings_payload(Some(&home), &features, checked_at);
        assert_eq!(payload["checked_at"], "2026-12-04T20:00:00Z");
        assert_eq!(payload["place"], "Home");
        assert_eq!(
            payload["warnings"],
            serde_json::json!([
                {"id": "live", "event": "Tornado Warning", "area": "Cleveland County", "expires_at": until},
                {"id": "severe", "event": "Severe Thunderstorm Warning", "area": "Cleveland County", "expires_at": until}
            ])
        );

        let payload = local_warnings_payload(None, &features, checked_at);
        assert_eq!(payload["place"], serde_json::Value::Null);
        assert_eq!(payload["warnings"], serde_json::json!([]));
    }

    /// A payload off a broker is whatever anyone with publish rights sent, so the parser is a
    /// trust boundary and not a convenience.
    #[test]
    fn commands_are_validated_before_they_are_believed() {
        assert_eq!(parse_cmd("site", "ktlx"), Some(Cmd::Site("KTLX".into())));
        assert_eq!(
            parse_cmd("site", " kfws \n"),
            Some(Cmd::Site("KFWS".into()))
        );
        assert_eq!(parse_cmd("site", "../../etc"), None);
        assert_eq!(parse_cmd("site", "K"), None);
        assert_eq!(parse_cmd("site", "KTLX; DROP"), None);

        assert_eq!(
            parse_cmd("product", "vel"),
            Some(Cmd::Product("VEL".into()))
        );
        assert_eq!(parse_cmd("product", "nope"), None);

        assert_eq!(parse_cmd("mute", "ON"), Some(Cmd::Mute(true)));
        assert_eq!(parse_cmd("mute", "0"), Some(Cmd::Mute(false)));
        assert_eq!(parse_cmd("mute", "maybe"), None);

        // An unknown verb is silence, not a guess.
        assert_eq!(parse_cmd("reboot", "on"), None);
    }

    /// Home Assistant keys entities by `unique_id` and the configs are retained, so a collision
    /// or a stray topic is a mess in somebody's house that outlives the app.
    #[test]
    fn standalone_discovery_identity_is_distinct_without_rewriting_user_prefixes() {
        let ordinary = discovery_for_identity("my/selected/topic", "hookecho", "HookEcho");
        let standalone = discovery_for_identity("my/selected/topic", "hookecho-radar-workspace", "HookEcho Radar Workspace");
        for (index, ((normal_topic, normal), (workspace_topic, workspace))) in ordinary.iter().zip(&standalone).enumerate() {
            let kind = ["status", "nearest", "alerts", "mute"][index];
            let component = if kind == "mute" { "switch" } else { "sensor" };
            assert_eq!(normal_topic, &format!("homeassistant/{component}/hookecho_{kind}/config"));
            assert_ne!(normal_topic, workspace_topic);
            let normal: serde_json::Value = serde_json::from_str(normal).unwrap();
            let workspace: serde_json::Value = serde_json::from_str(workspace).unwrap();
            assert_eq!(normal["unique_id"], format!("hookecho_{kind}"));
            assert_eq!(workspace["unique_id"], format!("hookecho-radar-workspace_{kind}"));
            assert_eq!(normal["device"]["identifiers"][0], "hookecho");
            assert_eq!(workspace["device"]["identifiers"][0], "hookecho-radar-workspace");
            assert_eq!(workspace["device"]["name"], "HookEcho Radar Workspace");
            for key in ["state_topic", "command_topic", "json_attributes_topic"] {
                assert_eq!(normal.get(key), workspace.get(key));
                if let Some(topic) = workspace.get(key).and_then(|v| v.as_str()) {
                    assert!(topic.starts_with("my/selected/topic/"));
                }
            }
        }
    }

    #[test]
    fn strike_bursts_do_not_displace_controls_or_exceed_frame_budget() {
        let mut inbox = Inbox::default();
        inbox.push(Cmd::Mute(true));
        for _ in 0..=MAX_PENDING_STRIKES {
            inbox.push(Cmd::Strike { lon: 1.0, lat: 2.0, time: Utc::now() });
        }
        inbox.push(Cmd::Mute(false));
        let frame = inbox.take_frame();
        assert_eq!(frame[0], Cmd::Mute(false));
        assert_eq!(frame.len(), STRIKES_PER_FRAME + 1);
        assert_eq!(inbox.dropped, 1);
        assert_eq!(inbox.strikes.len(), MAX_PENDING_STRIKES - STRIKES_PER_FRAME);
    }

    #[test]
    fn discovery_configs_are_distinct_and_point_at_our_prefix() {
        let configs = discovery("home/weather");
        assert_eq!(configs.len(), 4);
        let mut ids: Vec<String> = Vec::new();
        for (topic, payload) in &configs {
            assert!(topic.starts_with("homeassistant/"), "{topic}");
            let v: serde_json::Value = serde_json::from_str(payload).expect("config is JSON");
            let id = v["unique_id"].as_str().expect("unique_id").to_string();
            assert!(!ids.contains(&id), "duplicate unique_id {id}");
            ids.push(id);
            let points_at_us = v["state_topic"]
                .as_str()
                .or_else(|| v["command_topic"].as_str())
                .expect("a topic");
            assert!(points_at_us.starts_with("home/weather/"), "{points_at_us}");
            assert_eq!(v["device"]["identifiers"][0], "hookecho");
        }
        // The switch commands the topic the subscribe loop actually listens on.
        let (_, mute) = configs.last().unwrap();
        assert!(mute.contains("home/weather/cmd/mute"));
    }

    #[test]
    fn a_prefix_cannot_carry_a_wildcard_into_a_publish() {
        assert_eq!(clean_prefix("home/weather"), "home/weather");
        assert_eq!(clean_prefix("/home//weather/"), "home/weather");
        assert_eq!(clean_prefix("  spaced  "), "spaced");
        // Wildcards are illegal in a published topic; a broker drops the publish rather than
        // interpreting it, so the segment goes instead of the whole message.
        assert_eq!(clean_prefix("home/#"), "home");
        assert_eq!(clean_prefix("home/+/x"), "home/x");
        // Nothing usable left means the default, not a publish to "".
        assert_eq!(clean_prefix(""), "hookecho");
        assert_eq!(clean_prefix("#"), "hookecho");
    }

    #[test]
    fn an_alert_publishes_its_fields_apart() {
        let v: serde_json::Value = serde_json::from_str(&alert_payload(
            "Tornado Warning",
            "Norman until 21:15",
            true,
        ))
        .unwrap();
        assert_eq!(v["title"], "Tornado Warning");
        assert_eq!(v["body"], "Norman until 21:15");
        assert_eq!(v["urgent"], true);
        assert!(v["time"].as_str().unwrap().contains('T'));
    }

    #[test]
    fn strikes_parse_the_shape_the_blitzortung_relay_publishes() {
        // Captured payload shape: nanosecond epoch, degrees.
        let cmd = parse_strike(r#"{"time":1756500000000000000,"lat":35.2,"lon":-97.4}"#);
        let Some(Cmd::Strike { lon, lat, time }) = cmd else {
            panic!("expected a strike, got {cmd:?}");
        };
        assert!((lon + 97.4).abs() < 1e-9 && (lat - 35.2).abs() < 1e-9);
        // Well outside the hour window, so it is clamped to now rather than dropped.
        assert!((chrono::Utc::now() - time).num_seconds().abs() < 5);
    }

    #[test]
    fn a_recent_second_epoch_keeps_its_own_time() {
        let then = chrono::Utc::now() - chrono::Duration::seconds(120);
        let json = format!(
            r#"{{"time":{},"lat":51.5,"lon":-0.1}}"#,
            then.timestamp_millis()
        );
        let Some(Cmd::Strike { time, .. }) = parse_strike(&json) else {
            panic!("expected a strike");
        };
        assert!((time - then).num_seconds().abs() <= 1);
    }

    #[test]
    fn junk_on_the_strikes_topic_is_dropped() {
        // Housekeeping messages and out-of-range positions both share the wildcard topic.
        assert_eq!(parse_strike("hello"), None);
        assert_eq!(parse_strike(r#"{"lat":35.2}"#), None);
        assert_eq!(parse_strike(r#"{"lat":935.2,"lon":-97.4}"#), None);
    }
}
