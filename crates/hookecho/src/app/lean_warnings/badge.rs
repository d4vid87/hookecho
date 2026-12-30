use super::*;
use crate::settings::Marker;
use egui::{Align2, Color32, FontId, vec2};
use egui_phosphor::regular as ph;

type Bounds = (f64, f64, f64, f64);

pub(super) struct Index {
    marker_key: u64,
    feature_count: usize,
    warnings: Vec<Warning>,
}

struct Warning {
    expires: Option<DateTime<Utc>>,
    at_place: bool,
    parts: Vec<Bounds>,
}

// Match the directory's ID, saved-radius and map rules. A pan only needs
// rectangle comparisons, even for warnings spanning many county polygons.
impl Index {
    fn new(features: &[GeoFeature], markers: &[Marker], marker_key: u64) -> Self {
        let mut by_id = std::collections::HashMap::new();
        for feature in features.iter().filter(|f| f.kind == FeatureKind::Warning) {
            let Some(alert) = &feature.alert else {
                continue;
            };
            let Some(bounds) = feature.bbox() else {
                continue;
            };
            let warning = by_id.entry(&alert.id).or_insert_with(|| Warning {
                expires: alert.expires,
                at_place: false,
                parts: Vec::new(),
            });
            warning.parts.push(bounds);
            warning.at_place = warning.at_place || markers.iter().any(|m| {
                crate::app::warning_tones::warning_in_bounds(feature, bounds, m)
            });
        }
        Self {
            marker_key,
            feature_count: features.len(),
            warnings: by_id.into_values().collect(),
        }
    }

    // The badge counts each bulletin once, even when both scopes match.
    fn counts(&self, (west, south, east, north): Bounds, now: DateTime<Utc>) -> (usize, usize, usize) {
        let (mut total, mut map, mut saved) = (0, 0, 0);
        for warning in &self.warnings {
            if warning.expires.is_some_and(|end| end <= now) { continue; }
            let visible = warning.parts.iter().any(|&(w, s, e, n)|
                n >= south && s <= north && overlay::longitude_ranges_overlap(w, e, west, east));
            map += usize::from(visible);
            saved += usize::from(warning.at_place);
            total += usize::from(visible || warning.at_place);
        }
        (total, map, saved)
    }

}

// Only the live index has counts. Keep received warnings visible even
// during a partial update, but never infer zero from missing data.
fn displayed_count(live: bool, limited: bool, received: usize) -> Option<usize> {
    (live && (received > 0 || !limited)).then_some(received)
}

impl HookEchoApp {
    fn lean_warning_counts(&mut self) -> (usize, usize, usize) {
        if self.archive_warning_frame() != DisplayedOverlayFrame::Live {
            return (0, 0, 0);
        }
        let bounds = self.view_bounds();
        let key = local_alerts::marker_key(&self.settings.markers);
        let badge = &mut self.lean_warnings.badge;
        // A feed replacement clears the index. Optional alert preferences
        // can also remove features between two refreshes.
        if badge
            .as_ref()
            .is_some_and(|i| i.marker_key != key || i.feature_count != self.alert_features.len())
        {
            *badge = None;
        }
        let index = badge
            .get_or_insert_with(|| Index::new(&self.alert_features, &self.settings.markers, key));
        index.counts(bounds, Utc::now())
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn dock_warning(&mut self) -> (Option<usize>, &'static str, String) {
        let (count,map,saved)=self.lean_warning_counts();
        let (live,status)=self.warning_feed_status(true);
        Self::warning_label(live,status,count,map,saved)
    }

    fn warning_feed_status(&self,desktop:bool) -> (bool, Option<(&'static str,&'static str)>) {
        let live = self.archive_warning_frame() == DisplayedOverlayFrame::Live;
        let status = if live {
            let feed = self.request_health(RequestLane::Feed("Weather alerts"));
            if feed.fetching && (feed.last_success.is_none() || feed.last_update_failed()) {
                Some(("Loading…", "Checking for warnings, watches and advisories"))
            } else if feed.last_update_failed()
                || feed.last_success.is_some_and(|age| age > feed.freshness_window)
            {
                Some(("Delayed", "Alert update delayed. Retrying automatically."))
            } else if desktop && feed.last_success.is_none() {
                Some(("Waiting", "Waiting for the first alert update"))
            } else if self.alert_coverage.nws_backup {
                Some(("Backup", "NOAA map backup. Coverage may be incomplete. Retrying the NWS feed."))
            } else if feed.last_success.is_some() && !self.directory_covered() {
                Some(("Partial", "Alert coverage is limited for this area or a saved place."))
            } else {
                None
            }
        } else {
            None
        };
        (live,status)
    }

    fn warning_label(live:bool,status:Option<(&'static str,&'static str)>,count:usize,map:usize,saved:usize) -> (Option<usize>, &'static str, String) {
        let (label, hint) = if !live {
            ("Archive", "View alerts for the selected scan")
        } else {
            status.unwrap_or((
                if count == 0 { "None listed" } else { "Active" },
                "Warnings on the map and at saved places",
            ))
        };
        let detail = match label {
            "Partial" => "Partial feed",
            "Backup" => "Backup feed",
            other => other,
        };
        let hint = if count > 0 {
            format!("{hint} · On map {map} · Saved places {saved}")
        } else {
            hint.to_owned()
        };
        (displayed_count(live, status.is_some(), count), detail, hint)
    }

    pub(in crate::app) fn lean_warning_button(
        &mut self,
        ui: &mut egui::Ui,
        compact: bool,
    ) -> egui::Response {
        let (count, map, saved) = self.lean_warning_counts();
        let narrow = self.analysis_grid() && ui.max_rect().width() < 310.;
        let desktop = !self.phone_active && !self.embed;
        let (live,status) = self.warning_feed_status(desktop);
        if desktop {
            let (count,detail,hint) = Self::warning_label(live,status,count,map,saved);
            return super::super::lean_chrome::signal_glass::warnings(
                ui, self.studio_ink(), compact || narrow, self.map_margin_open(),
                count, detail, &hint,
            );
        }
        if let Some((status, hint)) = status {
            let color = if count > 0 {
                Color32::from_rgb(255, 148, 129)
            } else if status == "Loading…" {
                Color32::from_rgb(158, 207, 255)
            } else {
                Color32::from_rgb(255, 200, 122)
            };
            let title = if count > 0 { format!("Warnings {count}") } else { "Warnings".into() };
            let label = egui::RichText::new(format!("{title}\n{status}")).size(12.).color(color);
            return ui.add_sized([if narrow { 80. } else { 88. }, 44.], egui::Button::new(label))
                .named_hint("Open weather alerts", hint);
        }
        if count == 0 {
            if self.analysis_grid() {
                let ink = Color32::from_rgb(223, 235, 250);
                let label = egui::RichText::new("Warnings")
                    .size(if compact { 12. } else { 14. })
                    .color(ink);
                let (width, button) = if narrow {
                    (80., egui::Button::new(label))
                } else {
                    let icon = egui::RichText::new(ph::BELL).size(17.).color(ink);
                    (
                        if compact { 88. } else { 108. },
                        egui::Button::new((icon, label)),
                    )
                };
                return ui
                    .add_sized(
                        [width, 44.],
                        button.frame_when_inactive(false).corner_radius(9),
                    )
                    .named("Open weather alerts");
            }
            return ui
                .add(egui::Button::new((ph::BELL, "Warnings")).min_size(vec2(88.0, 44.0)))
                .named("Open weather alerts");
        }
        let coral = Color32::from_rgb(255, 148, 129);
        let fill = Color32::from_rgb(77, 33, 38);
        let button = egui::Button::new("")
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, coral))
            .corner_radius(8)
            .min_size(vec2(
                if narrow {
                    80.
                } else if compact {
                    88.
                } else {
                    136.
                },
                44.,
            ));
        let response = ui.add(button).named_hint(
            "Open weather alerts",
            &format!("On map  {map}  ·  Saved places  {saved}"),
        );
        let label = if count == 1 {
            "1 active warning".into()
        } else {
            format!("{count} active warnings")
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), &label)
        });
        let p = ui.painter_at(response.rect);
        let center = response.rect.center();
        let (bell, title, badge) = if compact {
            (vec2(-16., -9.), vec2(0., 10.), vec2(9., -9.))
        } else {
            (vec2(-50., 0.), vec2(-6., 0.), vec2(46., 0.))
        };
        p.text(
            center + bell,
            Align2::CENTER_CENTER,
            ph::BELL_RINGING,
            FontId::proportional(17.),
            coral,
        );
        p.text(
            center + title,
            Align2::CENTER_CENTER,
            "Warnings",
            FontId::proportional(if compact { 12. } else { 14. }),
            Color32::WHITE,
        );
        let size = vec2(
            if count < 10 {
                18.
            } else if count < 100 {
                23.
            } else {
                30.
            },
            18.,
        );
        p.rect_filled(egui::Rect::from_center_size(center + badge, size), 9, coral);
        let number = if count > 999 {
            "999+".into()
        } else {
            count.to_string()
        };
        p.text(
            center + badge,
            Align2::CENTER_CENTER,
            number,
            FontId::proportional(12.),
            Color32::BLACK,
        );
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_distinguishes_no_warnings_from_unavailable_counts() {
        assert_eq!(displayed_count(true, false, 0), Some(0));
        assert_eq!(displayed_count(true, true, 0), None);
        assert_eq!(displayed_count(true, true, 4), Some(4));
        assert_eq!(displayed_count(false, false, 4), None);
    }

    #[test]
    fn counts_live_warning_ids_once_across_parts_map_and_saved_places() {
        let now = Utc::now();
        let feature = |id: &str, west: f64, event: &str| {
            let json = serde_json::json!({"type":"Feature","properties":{
                "id": id, "event": event, "areaDesc": id,
            },"geometry":{"type":"Polygon","coordinates":[
                [[west,0.],[west+1.,0.],[west+1.,1.],[west,1.],[west,0.]]
            ]}});
            alerts::parse_alerts(&json.to_string()).unwrap().remove(0)
        };
        let warning = |id, west| feature(id, west, "Tornado Warning");
        let mut expired = warning("ended", 0.);
        expired.alert.as_mut().unwrap().expires = Some(now);
        let features = [
            warning("split", 1.),
            warning("split", 6.),
            warning("map", 0.),
            feature("watch", 0., "Tornado Watch"),
            expired,
        ];
        let home: Marker = serde_json::from_value(serde_json::json!({
            "id":"home", "name":"Home", "lon":6.5, "lat":0.5, "home":true,
        }))
        .unwrap();
        let mut markers = [home];
        let index = Index::new(&features, &markers, 0);
        assert_eq!(index.counts((-1., -1., 8., 2.), now), (2, 2, 1));
        assert_eq!(index.counts((0., 0., 0.5, 0.5), now), (2, 1, 1));
        assert_eq!(index.counts((10., 0., 11., 1.), now), (1, 0, 1));
        assert_eq!(
            Index::new(&features, &[], 0).counts((10., 0., 11., 1.), now),
            (0, 0, 0)
        );

        // A saved place seven miles from the second part counts even off screen.
        markers[0].lon = 7.1;
        markers[0].alert_radius_mi = 10.;
        let key = local_alerts::marker_key(&markers);
        assert_eq!(Index::new(&features, &markers, key).counts((10., 0., 11., 1.), now), (1, 0, 1));
        markers[0].alert_radius_mi = 5.;
        let smaller = local_alerts::marker_key(&markers);
        assert_ne!(key, smaller);
        assert_eq!(Index::new(&features, &markers, smaller).counts((10., 0., 11., 1.), now), (0, 0, 0));
    }
}
