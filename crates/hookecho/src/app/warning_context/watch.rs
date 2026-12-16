//! One verified watch at a time. The issuance graphic is intentionally immutable.
//! Live membership, expiry and saved places still come from the local NWS feed.
use super::*;
use crate::{
    image_load,
    ui::warning_window::watch::{Product, Watch},
};
use chrono::Datelike;

#[derive(Clone, Copy, PartialEq)]
struct Identity {
    tornado: bool,
    number: u16,
    ends: DateTime<Utc>,
    year: i32,
}

impl Identity {
    fn of(info: &AlertInfo) -> Option<Self> {
        let (kind, number) = watch_number(info)?;
        let ends = info
            .timing
            .as_ref()
            .and_then(|timing| timing.ends)
            .or(info.expires)?;
        let year = info
            .vtec
            .as_deref()
            .and_then(wxdata::vtec::Vtec::parse)
            .map_or_else(
                || info.sent_at.unwrap_or(ends).year(),
                |v| i32::from(v.year),
            );
        (1..=9999).contains(&number).then_some(Self {
            tornado: kind == "TO",
            number,
            ends,
            year,
        })
    }

    fn source(self) -> String {
        format!(
            "https://www.spc.noaa.gov/products/watch/{}/ww{:04}",
            self.year, self.number
        )
    }

    fn product(self, page: &str) -> Option<Product> {
        // Require the full SAW identifier and valid-until time before using
        // either the numerical guidance or the graphic. Watch numbers repeat.
        let kind = if self.tornado {
            "TORNADO"
        } else {
            "SEVERE TSTM"
        };
        let header = format!("WW {} {kind} ", self.number);
        let end = format!(" - {}", self.ends.format("%d%H%MZ"));
        if !page
            .lines()
            .any(|line| line.trim().starts_with(&header) && line.trim().ends_with(&end))
        {
            return None;
        }
        let probabilities = [
            "2 or more tornadoes",
            "10 or more severe wind events",
            "10 or more severe hail events",
        ]
        .map(|hazard| {
            // Read just the first column of its table. The next cell measures
            // significant events and has a different denominator.
            let table = page
                .split_once(&format!("title='Probability of {hazard}'"))?
                .1
                .split_once("</table>")?
                .0;
            let cell = table.split_once("</tr>")?.1.split_once("wwprb-")?.1;
            let value = cell
                .split_once("</td>")?
                .0
                .split_once("title='")?
                .1
                .split_once("% probability'")?
                .0;
            let pct = value.parse::<u8>().ok()?;
            (pct <= 100).then_some(pct)
        });
        Some(Product {
            pds: page.contains("PARTICULARLY DANGEROUS SITUATION"),
            probabilities,
            graphic: None,
        })
    }
}

pub(super) struct Lookup {
    key: Identity,
    requested: Instant,
    pending: Option<mpsc::Receiver<Option<Arc<Product>>>>,
    product: Option<Arc<Product>>,
    abort: futures_util::future::AbortHandle,
}

impl Drop for Lookup {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

async fn fetch(http: &reqwest::Client, id: Identity, ctx: &egui::Context) -> Option<Arc<Product>> {
    let source = id.source();
    let data = image_load::fetch(http, &wxdata::net::fetch_url(&format!("{source}.html")))
        .await
        .ok()?;
    let mut product = id.product(std::str::from_utf8(&data).ok()?)?;
    let url = wxdata::net::fetch_url(&format!("{source}_radar_init.gif"));
    if let Ok(bytes) = image_load::fetch(http, &url).await {
        if let Some(image) = bytes
            .starts_with(b"GIF")
            .then(|| image_load::decode_tile(&bytes).ok())
            .flatten()
        {
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            );
            product.graphic = Some((
                ctx.load_texture("watch-issuance", color, egui::TextureOptions::LINEAR),
                bytes,
            ));
        }
    }
    Some(Arc::new(product))
}

impl HookEchoApp {
    pub(super) fn watch_summary(&mut self, info: &AlertInfo, ctx: &egui::Context) -> Option<Watch> {
        let key = Identity::of(info)?;
        let lookup = &mut self.warning_context.watch;
        let retry = Duration::from_secs(120);
        if lookup.as_ref().is_none_or(|prior| {
            prior.key != key
                || (prior.pending.is_none()
                    && prior.product.as_ref().is_none_or(|p| p.graphic.is_none())
                    && prior.requested.elapsed() >= retry)
        }) {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            let http = self.http.clone();
            let abort = self.spawner.spawn_abortable(async move {
                let _ = tx.send(fetch(&http, key, &ctx).await);
                ctx.request_repaint();
            });
            *lookup = Some(Lookup {
                key,
                requested: Instant::now(),
                pending: Some(rx),
                product: None,
                abort,
            });
        }
        let lookup = lookup.as_mut()?;
        if let Some(rx) = &lookup.pending {
            match rx.try_recv() {
                Ok(product) => {
                    lookup.product = product;
                    lookup.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => lookup.pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        Some(Watch {
            number: key.number,
            url: format!("{}.html", key.source()),
            loading: lookup.pending.is_some(),
            product: lookup.product.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_watch_checks_identity_and_uses_only_named_probabilities() {
        let key = Identity {
            year: 2026,
            number: 255,
            tornado: false,
            ends: "2026-05-31T04:00:00Z".parse().unwrap(),
        };
        let page = "  WW 255 SEVERE TSTM OK TX 302250Z - 310400Z\n\
          <table><tr><td title='Probability of 2 or more tornadoes'></td></tr>\
          <tr><td class='wwprb-low' title='10% probability'></td><td title='5% probability'></td></tr></table>\
          <table><tr><td title='Probability of 10 or more severe hail events'></td></tr>\
          <tr><td class='wwprb-high' title='150% probability'></td></tr></table>";
        assert_eq!(
            key.product(page).unwrap().probabilities,
            [Some(10), None, None]
        );
        assert!(key.product(&page.replace("310400Z", "310600Z")).is_none());
        assert!(key.product(&page.replace("255", "25")).is_none());
        assert!(Identity {
            tornado: true,
            ..key
        }
        .product(page)
        .is_none());
        assert!(
            key.product(&format!("{page}\nPARTICULARLY DANGEROUS SITUATION"))
                .unwrap()
                .pds
        );
        assert_eq!(
            key.source(),
            "https://www.spc.noaa.gov/products/watch/2026/ww0255"
        );
    }
}
