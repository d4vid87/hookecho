//! A single local director can publish. Losing the lease always returns a slate.
use super::{json_reply, plain, reply, Reply};
use hyper::body::Bytes;
use serde_json::json;
use std::time::{Duration, Instant};

const LEASE: Duration = Duration::from_secs(5);
pub(super) const MAX_FRAME: usize = 4_000_000;

#[derive(Default)]
pub(super) struct Feed {
    owner: String,
    until: Option<Instant>,
    last_seen: Option<Instant>,
    frame: Option<Bytes>,
    revision: u64,
    lease_start: u64,
}

impl Feed {
    pub(super) fn handle(
        &mut self,
        path: &str,
        director: &str,
        id: &str,
        bytes: Bytes,
        now: Instant,
    ) -> Reply {
        if self.until.is_some_and(|end| now >= end) {
            self.clear();
        }
        match path {
            "/frame" => {
                let Some(frame) = &self.frame else {
                    return plain(204, "");
                };
                let revision = self.revision.to_string();
                let mut response = if revision == id {
                    plain(304, "")
                } else {
                    reply(200, "image/jpeg", frame.clone())
                };
                response
                    .headers_mut()
                    .insert("x-revision", self.revision.into());
                response
            }
            "/seen" => {
                // A newer camera frame may arrive before the previous JPEG is decoded.
                if self.frame.is_some()
                    && id.parse::<u64>().is_ok_and(|n| {
                        n > self.lease_start && n <= self.revision && self.revision - n < 30
                    })
                {
                    self.last_seen = Some(now);
                }
                json_reply(json!({}))
            }
            "/arm" if self.until.is_none() => {
                let mut secret = [0u8; 16];
                if getrandom::fill(&mut secret).is_err() {
                    return plain(500, "Unable to start output");
                }
                self.lease_start = self.revision;
                self.owner = format!("{:032x}", u128::from_le_bytes(secret));
                self.until = Some(now + LEASE);
                json_reply(json!({"owner":self.owner}))
            }
            _ if self.until.is_none() || self.owner != director => {
                plain(409, "Output locked or timed out")
            }
            "/stop" => {
                self.clear();
                json_reply(json!({}))
            }
            "/publish"
                if bytes.starts_with(&[255, 216])
                    && bytes.ends_with(&[255, 217])
                    && bytes.len() <= MAX_FRAME =>
            {
                self.frame = Some(bytes);
                self.revision += 1;
                self.until = Some(now + LEASE);
                let connected = self
                    .last_seen
                    .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3));
                json_reply(json!({"connected":connected}))
            }
            _ => plain(400, "Invalid request"),
        }
    }
    fn clear(&mut self) {
        self.owner.clear();
        self.frame = None;
        self.until = None;
        self.last_seen = None;
    }
}
