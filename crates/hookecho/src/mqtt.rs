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

mod discovery;
mod inbox;
mod local_warnings;
#[path = "mqtt_transport.rs"]
pub(crate) mod transport;

pub use inbox::{Cmd, drain, parse_cmd, parse_strike};
pub use local_warnings::publish_local_warnings;

use self::discovery::discovery;
use self::inbox::enqueue;
use crate::settings::Settings;
use crate::status::Spot;
use rumqttc::{Client, MqttOptions, QoS};
use std::sync::OnceLock;
use std::time::Duration;

/// How often the retained status/nearest topics are refreshed. A volume is ~5 minutes wide and
/// the observation feeds update slower than that, so anything quicker only spends network.
const POLL: Duration = Duration::from_secs(300);

/// The connected client, once [`spawn`] has one. `None` until then, and permanently absent when
/// no broker is configured — [`publish_alert`] is a no-op in both cases.
static CLIENT: OnceLock<Client> = OnceLock::new();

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
        local_warnings::init(&prefix);
    }
    if subscribe {
        inbox::init();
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
                    local_warnings::connected(&sub_client);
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
                    local_warnings::disconnected();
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
