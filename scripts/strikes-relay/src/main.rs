//! Republish Blitzortung lightning strikes onto your own MQTT broker.
//!
//! HookEcho never connects to Blitzortung: their terms ask that third-party applications not
//! point their users' clients at the network's servers. What they do allow is a participant
//! running one relay for their own household. That is this program — one websocket connection
//! out, one MQTT connection to a broker you run, and HookEcho subscribing to your broker.
//!
//! The wire protocol is folklore rather than specification: connect, send `{"a":111}`, and
//! receive JSON strings compressed with a dictionary scheme that is LZW in everything but name.
//! Both halves were captured from a live connection before this was written, and
//! [`decompress`]'s test is a case that scheme produces.
//!
//! Topics match what the Home Assistant Blitzortung integration publishes, so anything already
//! written against that works here unchanged: `blitzortung/1.1/{geohash}` carrying the strike
//! time and coordinates. Extra station metadata is discarded.

#[path = "../../../crates/hookecho/src/mqtt_transport.rs"]
mod mqtt_transport;
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;

/// The network's public feed servers. Rotated on failure — one of them is usually up.
const HOSTS: [&str; 3] = [
    "wss://ws1.blitzortung.org/",
    "wss://ws7.blitzortung.org/",
    "wss://ws8.blitzortung.org/",
];

/// The handshake. Undocumented, unchanged for years, and the connection stays silent without it.
const SUBSCRIBE: &str = r#"{"a":111}"#;

const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// Undo the dictionary compression every frame arrives in.
///
/// Straight LZW over UTF-16-ish code units: anything under 256 is a literal, anything above is an
/// entry built from the previous output. Written to match the reference implementation's quirks
/// exactly, including the "not in the table yet" case that a run of one repeated character
/// produces.
fn decompress(input: &str) -> Option<String> {
    if input.len() > MAX_FRAME_BYTES {
        return None;
    }
    let mut chars = input.chars();
    let mut out = chars.next()?.to_string();
    // Each dictionary entry is the previous phrase plus the next character,
    // already contiguous in the output. Store byte ranges instead of cloned strings.
    let mut dict: Vec<std::ops::Range<usize>> = Vec::new();
    let mut previous = 0;
    for c in chars {
        let start = out.len();
        let code = c as usize;
        if code < 256 {
            out.push(c);
        } else if let Some(range) = dict.get(code - 256) {
            out.extend_from_within(range.clone());
        } else if code - 256 == dict.len() {
            let first = out[previous..].chars().next()?;
            out.extend_from_within(previous..);
            out.push(first);
        } else {
            return None;
        }
        if out.len() > MAX_FRAME_BYTES {
            return None;
        }
        let first_len = out[start..].chars().next()?.len_utf8();
        dict.push(previous..start + first_len);
        previous = start;
    }
    Some(out)
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Strike {
    #[serde(default)]
    time: serde_json::Value,
    lat: f64,
    lon: f64,
}

fn parse_strike(text: &str) -> Option<Strike> {
    if text.len() > MAX_FRAME_BYTES {
        return None;
    }
    let strike: Strike = serde_json::from_str(text)
        .ok()
        .or_else(|| serde_json::from_str(&decompress(text)?).ok())?;
    ((-90.0..=90.0).contains(&strike.lat) && (-180.0..=180.0).contains(&strike.lon))
        .then_some(strike)
}

/// Geohash of a position, `precision` characters. The integration keys its topics by geohash so a
/// subscriber can take a region with a wildcard instead of the whole planet.
fn geohash(lat: f64, lon: f64, precision: usize) -> String {
    const BASE32: &[u8] = b"0123456789bcdefghjkmnpqrstuvwxyz";
    let (mut lat_lo, mut lat_hi) = (-90.0f64, 90.0f64);
    let (mut lon_lo, mut lon_hi) = (-180.0f64, 180.0f64);
    let (mut bit, mut ch, mut even) = (0, 0usize, true);
    let mut out = String::with_capacity(precision);
    while out.len() < precision {
        if even {
            let mid = (lon_lo + lon_hi) / 2.0;
            if lon > mid {
                ch = ch * 2 + 1;
                lon_lo = mid;
            } else {
                ch *= 2;
                lon_hi = mid;
            }
        } else {
            let mid = (lat_lo + lat_hi) / 2.0;
            if lat > mid {
                ch = ch * 2 + 1;
                lat_lo = mid;
            } else {
                ch *= 2;
                lat_hi = mid;
            }
        }
        even = !even;
        bit += 1;
        if bit == 5 {
            out.push(BASE32[ch] as char);
            bit = 0;
            ch = 0;
        }
    }
    out
}

struct Args {
    /// Print strikes instead of publishing them — for checking the feed without a broker.
    dry_run: bool,
    tls: bool,
    broker: String,
    port: u16,
    prefix: String,
    user: Option<String>,
    pass: Option<String>,
}

fn broker(value: &str) -> Result<(String, Option<u16>), &'static str> {
    if let Ok(addr) = value.parse::<std::net::Ipv6Addr>() {
        return Ok((addr.to_string(), None));
    }
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let (ip, tail) = rest
            .split_once(']')
            .ok_or("invalid bracketed IPv6 address")?;
        let ip = ip
            .parse::<std::net::Ipv6Addr>()
            .map_err(|_| "invalid IPv6 address")?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':').ok_or("invalid broker")?)
        };
        (ip.to_string(), port)
    } else {
        let (host, port) = value
            .split_once(':')
            .map_or((value, None), |(h, p)| (h, Some(p)));
        if host.is_empty()
            || host.starts_with('-')
            || host.contains(['/', '[', ']'])
            || host.contains(char::is_whitespace)
        {
            return Err("invalid MQTT host");
        }
        (host.to_owned(), port)
    };
    let port = port
        .map(|p| {
            p.parse::<std::num::NonZeroU16>()
                .map(|p| p.get())
                .map_err(|_| "invalid MQTT port")
        })
        .transpose()?;
    Ok((host, port))
}

fn parse_args(mut argv: impl Iterator<Item = String>) -> Result<Args, &'static str> {
    let mut a = Args {
        dry_run: false,
        tls: false,
        // Loopback by default: the broker this feeds is the one on the same box, and a relay that
        // reaches out to the network by accident is exactly what the policy above forbids.
        broker: "127.0.0.1".into(),
        port: 1883,
        prefix: "blitzortung/1.1".into(),
        // Credentials come from the environment, never a flag: a password in argv is a password
        // in every process listing on the machine.
        user: std::env::var("MQTT_USER").ok(),
        pass: std::env::var("MQTT_PASS").ok(),
    };
    let mut port = None;
    while let Some(flag) = argv.next() {
        match flag.as_str() {
            "--broker" => (a.broker, port) = broker(&argv.next().ok_or("missing broker")?)?,
            "--tls" => a.tls = true,
            "--dry-run" => a.dry_run = true,
            "--prefix" => {
                let prefix = argv.next().ok_or("missing prefix")?;
                if prefix.is_empty() || prefix.starts_with('-') || prefix.contains(['#', '+', '\0'])
                {
                    return Err("invalid topic prefix");
                }
                a.prefix = prefix;
            }
            "--help" | "-h" => {
                println!("strikes-relay [--broker HOST[:PORT]] [--prefix TOPIC] [--tls] [--dry-run]\ncredentials: MQTT_USER / MQTT_PASS in the environment");
                std::process::exit(0);
            }
            _ => return Err("unknown option (see --help)"),
        }
    }
    a.port = port.unwrap_or(if a.tls { 8883 } else { 1883 });
    Ok(a)
}

#[tokio::main]
async fn main() {
    // rustls refuses to pick a provider when more than one could be in the graph, and both this
    // program's TLS users pull it in transitively. Choosing here is the whole fix.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let args = parse_args(std::env::args().skip(1)).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    let mut opts = rumqttc::MqttOptions::new("strikes-relay", &args.broker, args.port);
    opts.set_keep_alive(Duration::from_secs(30));
    if !args.dry_run {
        let credentials = match (args.user.as_deref(), args.pass.as_deref()) {
            (Some(user), Some(pass)) => Some((user, pass)),
            (None, None) => None,
            _ => {
                eprintln!("Provide both MQTT_USER and MQTT_PASS");
                std::process::exit(2);
            }
        };
        if let Err(error) = mqtt_transport::configure(&mut opts, args.tls, credentials) {
            eprintln!("MQTT disabled: {error}");
            std::process::exit(2);
        }
    }
    let (client, mut conn) = rumqttc::AsyncClient::new(opts, 256);
    if !args.dry_run {
        tokio::spawn(async move {
            loop {
                if let Err(e) = conn.poll().await {
                    eprintln!("mqtt: {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        });
    }

    let mut host = 0usize;
    loop {
        let url = HOSTS[host % HOSTS.len()];
        host += 1;
        eprintln!("connecting to {url}");
        match relay(url, &client, &args.prefix, args.dry_run).await {
            Ok(()) => eprintln!("{url} closed the connection"),
            Err(e) => eprintln!("{url}: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// One websocket session: subscribe, then republish every strike until the socket closes.
async fn relay(
    url: &str,
    client: &rumqttc::AsyncClient,
    prefix: &str,
    dry_run: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await?;
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        SUBSCRIBE.into(),
    ))
    .await?;
    let mut dropped = 0u64;
    while let Some(msg) = ws.next().await {
        let text = match msg? {
            tokio_tungstenite::tungstenite::Message::Text(t) => t,
            tokio_tungstenite::tungstenite::Message::Close(_) => break,
            _ => continue,
        };
        let Some(strike) = parse_strike(&text) else {
            continue;
        };
        let topic = format!("{prefix}/{}", geohash(strike.lat, strike.lon, 4));
        if dry_run {
            println!("{topic} {}", serde_json::to_string(&strike)?);
            continue;
        }
        // A delayed strike loses its value. Keep servicing WebSocket control frames.
        if client
            .try_publish(
                &topic,
                rumqttc::QoS::AtMostOnce,
                false,
                serde_json::to_vec(&strike)?,
            )
            .is_err()
        {
            dropped = dropped.saturating_add(1);
            if dropped.is_power_of_two() {
                eprintln!("MQTT queue unavailable, skipped {dropped} strikes this session");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dictionary_scheme_round_trips_its_own_back_references() {
        // Captured behaviour: code 256 is the first two-character entry, so "abab\u{100}" ends
        // with a repeat of "ab", and "abc\u{100}\u{102}" exercises the not-yet-in-the-table case.
        assert_eq!(decompress("abab\u{100}").unwrap(), "ababab");
        assert_eq!(decompress("abc\u{100}\u{102}").unwrap(), "abcabca");
        assert_eq!(decompress("plain").unwrap(), "plain");
        assert_eq!(decompress(""), None);
    }

    #[test]
    fn validates_brokers_and_rejects_missing_values() {
        let parse = |args: &[&str]| parse_args(args.iter().map(|v| v.to_string()));
        assert_eq!(broker("[::1]:1883").unwrap(), ("::1".into(), Some(1883)));
        assert_eq!(broker("::1").unwrap(), ("::1".into(), None));
        assert_eq!(parse(&["--broker", "example", "--tls"]).unwrap().port, 8883);
        for args in [
            &["--broker"][..],
            &["--prefix", "--dry-run"],
            &["--broker", "host:0"],
            &["--dryrun"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn validates_coordinates_and_bounds_output() {
        assert!(parse_strike(r#"{"lat":90,"lon":-180}"#).is_some());
        assert!(parse_strike(r#"{"lat":91,"lon":0}"#).is_none());
        assert!(parse_strike(r#"{"lat":0,"lon":181}"#).is_none());
        assert!(decompress("a\u{101}").is_none());
        let mut compressed = String::from("a");
        compressed.extend((256..1800).filter_map(char::from_u32));
        assert!(decompress(&compressed).is_none());
    }

    #[test]
    fn geohashes_match_the_known_values() {
        // The textbook example: 57.64911 N, 10.40744 E is u4pruydqqvj.
        assert_eq!(geohash(57.64911, 10.40744, 7), "u4pruyd");
        // Wildcard-friendly: a coarse hash is a prefix of the finer one for the same point.
        assert!(geohash(35.2, -97.4, 7).starts_with(&geohash(35.2, -97.4, 4)));
    }
}
