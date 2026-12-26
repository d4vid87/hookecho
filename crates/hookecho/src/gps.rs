//! Optional GPS position source, streaming the latest fix `(lon, lat)` to the app over a channel
//! for chase-mode follow-me. Two implementations behind one `spawn`: `gpsd` on localhost:2947 for
//! desktop, and the browser's Geolocation API on the web. Startup failures return `None` or
//! disconnect the channel if the browser reports them asynchronously.
//!
//! (Android is neither: it polls the system LocationManager over JNI in `platform.rs`, and feeds
//! the same channel shape.)

#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{self, Receiver};

/// Expire fixes from the measurement time, even across thread and frame delays.
#[derive(Debug)]
pub struct Fix {
    pub point: (f64, f64),
    pub expires: wxdata::clock::Instant,
}

impl Fix {
    pub(crate) fn new(lon: f64, lat: f64, timestamp_ms: i64) -> Option<Self> {
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return None;
        }
        let age = chrono::Utc::now()
            .timestamp_millis()
            .saturating_sub(timestamp_ms);
        if !(-5000..=FIX_MAX_AGE.as_millis() as i64).contains(&age) {
            return None;
        }
        // Browser time starts at navigation. A fresh cached fix can predate this
        // page, so compute a future deadline instead of subtracting from zero.
        let remaining = FIX_MAX_AGE - std::time::Duration::from_millis(age.max(0) as u64);
        let expires = wxdata::clock::Instant::now() + remaining;
        Some(Self {
            point: (lon, lat),
            expires,
        })
    }
}

/// Stop the provider even if no more readings arrive after disconnect.
pub struct Stream {
    rx: Receiver<Fix>,
    stop: Box<dyn Fn()>,
}

impl Stream {
    pub(crate) fn new(rx: Receiver<Fix>, stop: impl Fn() + 'static) -> Self {
        Self {
            rx,
            stop: Box::new(stop),
        }
    }
    pub fn try_recv(&self) -> Result<Fix, mpsc::TryRecvError> {
        loop {
            let fix = self.rx.try_recv()?;
            if wxdata::clock::Instant::now() <= fix.expires {
                return Ok(fix);
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        (self.stop)();
    }
}

pub(crate) const FIX_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(120);
pub(crate) const FIX_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Parse a gpsd JSON line, returning `(lon, lat)` for a TPV report with a 2D+ fix.
#[cfg(not(target_arch = "wasm32"))]
fn parse_tpv(line: &str) -> Option<Fix> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v.get("class")?.as_str()? != "TPV" {
        return None;
    }
    // mode 2 = 2D fix, 3 = 3D fix; 0/1 have no usable position.
    if v.get("mode").and_then(|m| m.as_i64()).unwrap_or(0) < 2 {
        return None;
    }
    let lat = v.get("lat")?.as_f64()?;
    let lon = v.get("lon")?.as_f64()?;
    let at = match v.get("time") {
        Some(t) => chrono::DateTime::parse_from_rfc3339(t.as_str()?)
            .ok()?
            .timestamp_millis(),
        None => chrono::Utc::now().timestamp_millis(),
    };
    Fix::new(lon, lat, at)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn() -> Option<Stream> {
    gpsd(std::net::TcpStream::connect(("127.0.0.1", 2947)).ok()?)
}

#[cfg(not(target_arch = "wasm32"))]
fn gpsd(stream: std::net::TcpStream) -> Option<Stream> {
    let cancel = stream.try_clone().ok()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut stream = stream;
        // Enable JSON streaming.
        if stream
            .write_all(b"?WATCH={\"enable\":true,\"json\":true}\n")
            .is_err()
        {
            return;
        }
        let Ok(cloned) = stream.try_clone() else {
            log::warn!("gpsd: cannot clone stream");
            return;
        };
        let reader = BufReader::new(cloned);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if let Some(pos) = parse_tpv(&line) {
                if tx.send(pos).is_err() {
                    break; // app dropped the receiver
                }
            }
        }
    });
    Some(Stream::new(rx, move || {
        let _ = cancel.shutdown(std::net::Shutdown::Both);
    }))
}

/// Disconnect on a failed first fix so the location dialog can offer a retry. Once tracking,
/// keep the watch alive through temporary signal loss during a chase.
#[cfg(target_arch = "wasm32")]
pub fn spawn() -> Option<Stream> {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    struct Watch {
        geo: web_sys::Geolocation,
        id: Cell<Option<i32>>,
        sender: RefCell<Option<mpsc::Sender<Fix>>>,
        received_fix: Cell<bool>,
    }
    impl Watch {
        fn stop(&self) {
            self.sender.borrow_mut().take();
            if let Some(id) = self.id.take() {
                self.geo.clear_watch(id);
            }
        }
    }

    let geo = web_sys::window()?.navigator().geolocation().ok()?;
    let (tx, rx) = mpsc::channel();
    let watch = Rc::new(Watch {
        geo,
        id: Cell::new(None),
        sender: RefCell::new(Some(tx)),
        received_fix: Cell::new(false),
    });

    let fixes = Rc::clone(&watch);
    let on_fix = Closure::wrap(Box::new(move |pos: JsValue| {
        // `unchecked_into`, not `dyn_into`: web-sys still calls this interface `Position`, while
        // every current browser exposes it as `GeolocationPosition`, so an `instanceof Position`
        // check fails against a perfectly good fix. The getters underneath are plain property
        // reads and do not care what the constructor is called.
        let pos: web_sys::Position = pos.unchecked_into();
        let c = pos.coords();
        let Some(fix) = Fix::new(c.longitude(), c.latitude(), pos.timestamp() as i64) else {
            return;
        };
        let delivered = fixes
            .sender
            .borrow()
            .as_ref()
            .is_some_and(|tx| tx.send(fix).is_ok());
        if delivered {
            fixes.received_fix.set(true);
        } else {
            fixes.stop(); // The app disconnected GPS.
        }
    }) as Box<dyn FnMut(JsValue)>)
    .into_js_value();

    let errors = Rc::clone(&watch);
    let on_err = Closure::wrap(Box::new(move |e: JsValue| {
        // Same renaming story as the fix callback (`GeolocationPositionError` now).
        let msg: web_sys::PositionError = e.unchecked_into();
        log::warn!("geolocation: {}", msg.message());
        if !errors.received_fix.get() || msg.code() == web_sys::PositionError::PERMISSION_DENIED {
            errors.stop();
        }
    }) as Box<dyn FnMut(JsValue)>)
    .into_js_value();

    // High accuracy: this is chase follow-me, where the difference between a cell-tower fix and a
    // GPS fix is the difference between the right side of a storm and the wrong one.
    let opts = web_sys::PositionOptions::new();
    opts.set_enable_high_accuracy(true);
    opts.set_timeout(15_000);
    // The browser owns both callbacks until clearWatch releases them.
    let started = watch.geo.watch_position_with_error_callback_and_options(
        on_fix.unchecked_ref(),
        Some(on_err.unchecked_ref()),
        &opts,
    );
    let id = started
        .inspect_err(|e| log::warn!("geolocation unavailable: {e:?}"))
        .ok()?;
    if watch.sender.borrow().is_some() {
        watch.id.set(Some(id));
    } else {
        watch.geo.clear_watch(id); // A synchronous error preceded registration.
    }
    Some(Stream::new(rx, move || watch.stop()))
}

/// A stationary device may not trigger another watch callback. Ask for a fresh
/// reading without replacing the chase watch or starting a second one.
#[cfg(target_arch = "wasm32")]
pub(crate) fn refresh() -> Option<Receiver<Fix>> {
    use wasm_bindgen::{prelude::*, JsCast};
    let geo = web_sys::window()?.navigator().geolocation().ok()?;
    let (tx, rx) = mpsc::channel();
    let on_fix = Closure::once(move |pos: JsValue| {
        let pos = pos.unchecked_into::<web_sys::Position>();
        let c = pos.coords();
        if let Some(fix) = Fix::new(c.longitude(), c.latitude(), pos.timestamp() as i64) {
            let _ = tx.send(fix);
        }
    })
    .into_js_value();
    let opts = web_sys::PositionOptions::new();
    opts.set_timeout(15_000);
    opts.set_enable_high_accuracy(true);
    geo.get_current_position_with_error_callback_and_options(on_fix.unchecked_ref(), None, &opts)
        .ok()?;
    Some(rx)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn parses_tpv_fix() {
        let line = r#"{"class":"TPV","mode":3,"lat":35.47,"lon":-97.5,"alt":300.0}"#;
        assert_eq!(parse_tpv(line).map(|fix| fix.point), Some((-97.5, 35.47)));
    }

    #[test]
    fn rejects_no_fix_and_other_classes() {
        assert!(parse_tpv(
            r#"{"class":"TPV","mode":3,"time":"2001-04-01T14:00:00Z","lat":35.0,"lon":-97.0}"#
        )
        .is_none());
        assert!(parse_tpv(r#"{"class":"TPV","mode":1,"lat":35.0,"lon":-97.0}"#).is_none());
        assert!(parse_tpv(r#"{"class":"SKY","satellites":[]}"#).is_none());
        assert!(parse_tpv("not json").is_none());
    }

    #[test]
    fn gpsd_disconnect_stops_a_silent_stream() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = std::net::TcpStream::connect(server.local_addr().unwrap()).unwrap();
        let stream = gpsd(client).unwrap();
        let (mut peer, _) = server.accept().unwrap();
        peer.set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(peer.try_clone().unwrap());
        let mut watch = String::new();
        reader.read_line(&mut watch).unwrap();
        assert!(watch.starts_with("?WATCH="));
        for lat in [95., 35., 36.] {
            writeln!(peer, r#"{{"class":"TPV","mode":3,"lat":{lat},"lon":-97}}"#).unwrap();
        }
        for lat in [35., 36.] {
            assert_eq!(
                stream
                    .rx
                    .recv_timeout(std::time::Duration::from_secs(3))
                    .unwrap()
                    .point,
                (-97., lat)
            );
        }
        drop(stream);
        assert_eq!(reader.read_line(&mut watch).unwrap(), 0);
    }

    #[test]
    fn fixes_expire_from_observation_time() {
        let now = chrono::Utc::now().timestamp_millis();
        assert!(Fix::new(0., 0., now - 121000).is_none());
        assert!(Fix::new(0., 0., now + 60000).is_none());
        assert!(Fix::new(f64::NAN, 0., now).is_none());
        let expires = Fix::new(0., 0., now - 90000).unwrap().expires;
        let left = expires.saturating_duration_since(wxdata::clock::Instant::now());
        assert!((28..=30).contains(&left.as_secs()));
    }
}
