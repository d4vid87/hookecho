//! Validate incoming commands and bound the work drained by each UI frame.

use std::sync::{Mutex, OnceLock};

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

pub(super) fn enqueue(cmd: Cmd) {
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

pub(super) fn init() {
    INBOX.get_or_init(Mutex::default);
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn strike_bursts_do_not_displace_controls_or_exceed_frame_budget() {
        let mut inbox = Inbox::default();
        inbox.push(Cmd::Mute(true));
        let start = chrono::Utc::now();
        inbox.push(Cmd::Site("KDMX".into()));
        inbox.push(Cmd::Product("VEL".into()));
        for i in 0..=MAX_PENDING_STRIKES {
            inbox.push(Cmd::Strike { lon: 1.0, lat: 2.0, time: start + chrono::Duration::milliseconds(i as i64) });
        }
        inbox.push(Cmd::Mute(false));
        inbox.push(Cmd::Site("KTLX".into()));
        let frame = inbox.take_frame();
        assert_eq!(&frame[..3], &[Cmd::Product("VEL".into()), Cmd::Mute(false), Cmd::Site("KTLX".into())]);
        assert_eq!(frame.len(), STRIKES_PER_FRAME + 3);
        assert_eq!(inbox.dropped, 1);
        let mut received = frame[3..].to_vec();
        for _ in 1..MAX_PENDING_STRIKES.div_ceil(STRIKES_PER_FRAME) {
            let more = inbox.take_frame();
            assert!(more.len() <= STRIKES_PER_FRAME);
            received.extend(more);
        }
        assert_eq!(received.len(), MAX_PENDING_STRIKES);
        for (i, cmd) in received.iter().enumerate() {
            let Cmd::Strike { time, .. } = cmd else { panic!("control repeated") };
            assert_eq!(*time, start + chrono::Duration::milliseconds(i as i64 + 1));
        }
        assert!(inbox.take_frame().is_empty());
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
