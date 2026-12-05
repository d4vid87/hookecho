//! Resolve all outlook products at the clicked point, from one SPC issuance.
use crate::rt::Spawner;
use crate::ui::{
    outlook_window::{self, OutlookDetail, Value},
    popover::Popovers,
};
use std::sync::{mpsc, Arc};
use wxdata::{
    spc::{self, OutlookIssuance, OutlookKind, OutlookLayer, OutlookPoint},
    spc_discussion::{self, Discussion},
};

pub(crate) fn map_kinds(day: u8) -> &'static [OutlookKind] {
    use OutlookKind::*;
    match day {
        3 => &[Categorical, Severe],
        4..=8 => &[Severe],
        _ => &OutlookKind::ALL,
    }
}

pub(crate) fn map_kind(day: u8, preference: OutlookKind) -> OutlookKind {
    let kinds = map_kinds(day);
    if kinds.contains(&preference) {
        preference
    } else {
        kinds[0]
    }
}

pub(crate) struct Selection {
    lon: f64,
    lat: f64,
    color: [u8; 4],
    revision: Option<u64>,
    category: Value<String>,
    hazards: Vec<(&'static str, Value<OutlookPoint>)>,
}

impl Selection {
    pub(super) fn new(lon: f64, lat: f64, color: [u8; 4]) -> Self {
        Self {
            lon,
            lat,
            color,
            revision: None,
            category: Value::Loading,
            hazards: Vec::new(),
        }
    }
}

enum Reply {
    Layer(OutlookKind, Option<OutlookLayer>),
    Discussion(Option<Discussion>),
}

/// A single issue is shared by all clicks. Changing issue drops its receiver, including late replies.
pub(super) struct Context {
    day: u8,
    primary_kind: OutlookKind,
    issuance: Option<OutlookIssuance>,
    layers: Vec<(OutlookKind, Value<Arc<OutlookLayer>>)>,
    discussion: Value<Discussion>,
    latest_url: Option<String>,
    revision: u64,
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
}

impl<T> Value<T> {
    fn map_ref<'a, R>(&'a self, f: impl FnOnce(&'a T) -> R) -> Value<R> {
        match self {
            Self::Ready(value) => Value::Ready(f(value)),
            Self::Loading => Value::Loading,
            Self::Unavailable => Value::Unavailable,
        }
    }
}

impl Context {
    pub(super) fn for_layer(
        cache: &mut Option<Self>,
        day: u8,
        kind: OutlookKind,
        primary: Arc<OutlookLayer>,
    ) -> &mut Self {
        let same = cache
            .as_ref()
            .is_some_and(|c| c.day == day && c.matches(&primary));
        if !same {
            let (tx, rx) = mpsc::channel();
            *cache = Some(Self {
                day,
                primary_kind: kind,
                issuance: primary.issuance.clone(),
                layers: map_kinds(day)
                    .iter()
                    .map(|&k| (k, Value::Unavailable))
                    .collect(),
                discussion: Value::Unavailable,
                latest_url: spc_discussion::latest_url(day),
                revision: 0,
                tx,
                rx,
            });
        }
        let cache = cache.as_mut().unwrap();
        cache.drain();
        cache.primary_kind = kind;
        if let Some((_, slot)) = cache.layers.iter_mut().find(|(k, _)| *k == kind) {
            *slot = Value::Ready(primary);
            cache.revision += 1;
        }
        cache
    }

    pub(super) fn still_displayed(
        &self,
        day: u8,
        kind: OutlookKind,
        layer: &Arc<OutlookLayer>,
    ) -> bool {
        self.day == day
            && self.primary_kind == kind
            && (self.matches(layer)
                || self.layers.iter().any(|(k, state)| {
                    *k == kind
                        && matches!(state, Value::Ready(current) if Arc::ptr_eq(current, layer))
                }))
    }

    fn matches(&self, layer: &OutlookLayer) -> bool {
        self.issuance
            .as_ref()
            .zip(layer.issuance.as_ref())
            .is_some_and(|(a, b)| a.same_cycle(b))
    }

    /// Fetch only absent products. A new click retries any previously failed sibling.
    pub(super) fn load(&mut self, http: &reqwest::Client, spawner: &Spawner, ctx: &egui::Context) {
        let Some(issue) = &self.issuance else { return };
        let day = self.day;
        for (kind, state) in &mut self.layers {
            if !matches!(state, Value::Unavailable) {
                continue;
            }
            *state = Value::Loading;
            let (kind, http, tx, ctx) = (*kind, http.clone(), self.tx.clone(), ctx.clone());
            spawner.spawn(async move {
                let result = spc::fetch_outlook_layer(&http, day, kind).await.ok();
                let _ = tx.send(Reply::Layer(kind, result));
                ctx.request_repaint();
            });
        }
        if matches!(self.discussion, Value::Unavailable) {
            self.discussion = Value::Loading;
            let (issued, http, tx, ctx) =
                (issue.issued, http.clone(), self.tx.clone(), ctx.clone());
            spawner.spawn(async move {
                let result = spc_discussion::fetch(&http, day, issued).await.ok();
                let _ = tx.send(Reply::Discussion(result));
                ctx.request_repaint();
            });
        }
    }

    fn drain(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
            match result {
                Reply::Layer(kind, layer) => {
                    let matching = layer.filter(|layer| self.matches(layer));
                    if let Some((_, state)) = self
                        .layers
                        .iter_mut()
                        .find(|(k, state)| *k == kind && matches!(state, Value::Loading))
                    {
                        *state = matching.map_or(Value::Unavailable, |l| Value::Ready(Arc::new(l)));
                        self.revision += 1;
                    }
                }
                Reply::Discussion(value) => {
                    self.discussion = value.map_or(Value::Unavailable, Value::Ready)
                }
            }
        }
    }

    fn sample(&self, point: &mut Selection) {
        if point.revision == Some(self.revision) {
            return;
        }
        point.revision = Some(self.revision);
        point.hazards.clear();
        for (kind, state) in &self.layers {
            let sample = state.map_ref(|layer| {
                let sample = layer.at(point.lon, point.lat);
                if *kind == self.primary_kind {
                    if let Some(index) = sample.feature_index {
                        point.color = layer.features[index].stroke;
                    }
                }
                sample
            });
            if *kind == OutlookKind::Categorical {
                point.category = sample.map_ref(|p| {
                    p.category
                        .unwrap_or("Outside categorical contours")
                        .to_owned()
                });
            } else {
                if self.day >= 4 {
                    point.category = Value::Ready("Severe thunderstorm outlook".into());
                }
                let label = match kind {
                    OutlookKind::Wind => "Damaging wind",
                    OutlookKind::Hail => "Large hail",
                    _ => kind.label(),
                };
                point.hazards.push((label, sample));
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        popovers: &mut Popovers,
        point: &mut Selection,
    ) -> bool {
        self.drain();
        self.sample(point);
        outlook_window::show(
            ctx,
            popovers,
            &OutlookDetail {
                day: self.day,
                lon: point.lon,
                lat: point.lat,
                color: point.color,
                category: point.category.map_ref(String::as_str),
                issuance: self.issuance.as_ref(),
                hazards: &point.hazards,
                discussion: self.discussion.map_ref(|d| d),
                source_url: self.latest_url.as_deref(),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(kind: OutlookKind, label: &str, issued: &str) -> OutlookLayer {
        let data = serde_json::json!({"type":"FeatureCollection","features":[{
            "type":"Feature","properties":{"LABEL":label,"ISSUE":issued,
                "VALID":"202612051200","EXPIRE":"202612061200"},
            "geometry":{"type":"Polygon","coordinates":[[[0,0],[2,0],[2,2],[0,2],[0,0]]]}
        }]});
        spc::parse_outlook_layer(&data.to_string(), 2, kind).unwrap()
    }

    #[test]
    fn clicks_share_matching_hazards_and_reject_other_issuances() {
        use OutlookKind::*;
        let issued = "202612041730";
        let cat = Arc::new(layer(Categorical, "ENH", issued));
        let mut slot = None;
        let cache = Context::for_layer(&mut slot, 2, Categorical, cat.clone());
        for (kind, state) in &mut cache.layers {
            if *kind != Categorical {
                *state = Value::Loading;
            }
        }
        let tx = cache.tx.clone();
        tx.send(Reply::Layer(Wind, Some(layer(Wind, "0.30", issued))))
            .unwrap();
        tx.send(Reply::Layer(
            Hail,
            Some(layer(Hail, "0.60", "202612040600")),
        ))
        .unwrap();
        let cache = Context::for_layer(&mut slot, 2, Categorical, cat);
        let mut point = Selection::new(1., 1., [0; 4]);
        cache.sample(&mut point);
        assert!(matches!(point.category, Value::Ready(ref s) if s == "Enhanced risk"));
        assert!(matches!(&point.hazards[1].1, Value::Ready(p) if p.percent == Some(30)));
        assert!(matches!(point.hazards[2].1, Value::Unavailable));
        let mut outside = Selection::new(3., 3., [0; 4]);
        cache.sample(&mut outside);
        assert!(matches!(&outside.hazards[1].1, Value::Ready(p) if p.percent.is_none()));

        let next = Arc::new(layer(Categorical, "SLGT", "202612041900"));
        Context::for_layer(&mut slot, 2, Categorical, next);
        assert!(tx.send(Reply::Layer(Tornado, None)).is_err());
    }
}
