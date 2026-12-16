//! One native reflectivity gate per acquired elevation at the map crosshair.
//! The 3D map's visual relief never enters the height calculation.
use super::HookEchoApp;
use crate::colormap::ColorTable;
use crate::render::mercator::world_to_lonlat;
use crate::settings::RadarDataLevel;
use crate::timefmt::fmt_clock;
use crate::ui::{a11y::record_target, forecast_style as style};
use egui::{pos2, vec2, Color32, Rect, RichText, Ui};
use std::sync::{Arc, Weak};
use wxdata::level2::{self, Moment, NativeGateSample, Scan};

const RAIN: Moment = Moment::Reflectivity;

struct Profile {
    scan: Weak<Scan>,
    center: (f64, f64),
    cut: Option<i64>,
    rows: Vec<(f32, Option<NativeGateSample>)>,
}

impl Profile {
    fn sample(scan: &Arc<Scan>, elevations: &[f32], center: (f64, f64), cut: Option<i64>) -> Self {
        let rows = elevations
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(tilt, &angle)| {
                // Skip velocity-only and future cuts. Keep a blank row for a real
                // reflectivity sweep that missed this location.
                let gate = level2::native_gate_sampler(scan, RAIN, tilt, cut)?;
                Some((angle, gate(center.0, center.1)))
            })
            .collect();
        Self {
            scan: Arc::downgrade(scan),
            center,
            cut,
            rows,
        }
    }

    fn matches(&self, scan: &Arc<Scan>, center: (f64, f64), cut: Option<i64>) -> bool {
        self.center == center && self.cut == cut && self.scan.as_ptr() == Arc::as_ptr(scan)
    }
}

impl HookEchoApp {
    pub(super) fn storm_profile(&self, ui: &mut Ui) {
        let idx = self.active;
        let view = &self.views[idx];
        let (x, y) = view.camera.center;
        let center = world_to_lonlat(x.rem_euclid(1.), y);
        let label = ui.label(
            RichText::new(format!("Center   {:.3}°, {:.3}°", center.1, center.0))
                .size(13.)
                .color(style::ACCENT),
        );
        record_target(&label, "Storm profile at map center");
        if !view.site.as_deref().is_some_and(wxdata::sites::is_nexrad) {
            return style::caption(
                ui,
                "Choose Rain at a NEXRAD station to sample the radar beam at each tilt.",
            );
        }
        let Some(volume) = view.volume.as_ref().filter(|_| {
            view.displayed_station() == view.site.as_deref()
                && !view.product_unavailable()
                && !self.lightweight_waiting_for_fresh_radar(idx)
                && self.station_measurement_is_painted(idx)
        }) else {
            return style::caption(ui, "Waiting for a matching radar scan.");
        };
        if view.painted_nexrad_level() != Some(RadarDataLevel::LevelII) {
            return style::caption(ui, "Choose Source → Level II to see reflectivity at multiple heights. Level III shows a single tilt.");
        }

        // Only retain one column. A new partial scan can have the same file name.
        let id = ui.id().with("storm_profile");
        let cut = view.selected_cut_ms();
        let cached = ui
            .data(|data| data.get_temp::<Arc<Profile>>(id))
            .filter(|p| p.matches(&volume.scan, center, cut));
        let profile = match cached {
            Some(p) => p,
            None if self.gesture_live => {
                return style::caption(ui, "Release the map to sample this point.")
            }
            None => {
                let p = Arc::new(Profile::sample(
                    &volume.scan,
                    &volume.elevations,
                    center,
                    cut,
                ));
                ui.data_mut(|data| data.insert_temp(id, p.clone()));
                p
            }
        };
        let samples = profile.rows.iter().filter_map(|(_, gate)| gate.as_ref());
        let Some(first) = samples.clone().map(|s| s.collected_at).min() else {
            return style::caption(
                ui,
                "No radar samples here. Move the crosshair closer to the selected station.",
            );
        };
        let last = samples
            .clone()
            .map(|s| s.collected_at)
            .max()
            .unwrap_or(first);
        let tz = self.settings.tz_for(view.site.as_deref());
        let mut time = fmt_clock(first, tz, false);
        let end = fmt_clock(last, tz, false);
        if time != end {
            time.push_str(&format!(" – {end}"));
        }
        style::caption(
            ui,
            format!("{}  ·  {time}", view.site.as_deref().unwrap_or_default()),
        );
        let meters = self.settings.beam_height_meters;
        if let Some((value, height)) = samples
            .filter_map(|s| Some((reading(s)?, s.beam_height_ft)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
        {
            ui.label(
                RichText::new(format!(
                    "Peak  {value:.1} dBZ  ·  {}",
                    altitude(height, meters)
                ))
                .strong()
                .size(15.)
                .color(style::INK),
            );
        } else {
            style::caption(ui, "No measured reflectivity at this point.");
        }
        if profile.rows.len() == 1 {
            style::caption(ui, "Only one tilt is available in this scan.");
        }
        style::caption(ui, "Estimated heights above the radar");
        let table = view
            .appearance
            .table(&self.palettes, RAIN, self.settings.theme);
        chart(ui, &profile, &table, meters);
        style::caption(ui, "Move the map under the crosshair to sample another spot. Readings include weak echoes hidden on the map.");
    }
}

fn reading(sample: &NativeGateSample) -> Option<f32> {
    sample
        .value
        .filter(|v| v.is_finite() && !sample.folded && !sample.below_threshold)
}

fn altitude(feet: f64, meters: bool) -> String {
    if meters {
        format!("{:.0} m", feet * 0.3048)
    } else {
        format!("{feet:.0} ft")
    }
}

fn chart(ui: &mut Ui, profile: &Profile, table: &ColorTable, meters: bool) {
    style::card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.;
        let width = (ui.available_width() - 151.).max(33.);
        egui::Grid::new("beam_heights")
            .min_col_width(0.)
            .min_row_height(17.)
            .spacing(vec2(5., 4.))
            .show(ui, |ui| {
                for heading in ["Tilt", "Height", "Echo", "dBZ"] {
                    ui.label(RichText::new(heading).size(12.).color(style::MUTED));
                }
                ui.end_row();
                for &(angle, gate) in &profile.rows {
                    let value = gate.as_ref().and_then(reading);
                    let height =
                        gate.map_or_else(|| "—".into(), |s| altitude(s.beam_height_ft, meters));
                    let text = match (value, gate) {
                        (Some(dbz), _) => format!("{dbz:.1}"),
                        (_, None) => "Gap".into(),
                        (_, Some(s)) if s.folded => "Folded".into(),
                        _ => "Below".into(),
                    };
                    ui.label(
                        RichText::new(format!("{angle:.1}°"))
                            .size(12.)
                            .color(style::MUTED),
                    );
                    ui.label(RichText::new(height).size(13.).color(style::INK));
                    let (track, _) = ui.allocate_exact_size(vec2(width, 7.), egui::Sense::hover());
                    ui.painter().rect_filled(track, 3., style::BASE);
                    if let Some(dbz) = value {
                        let (min, max) = RAIN.value_range();
                        let fill = egui::remap_clamp(dbz, min..=max, 0.04..=1.);
                        let color = table
                            .sample(dbz)
                            .map_or(style::MUTED, |[r, g, b, _]| Color32::from_rgb(r, g, b));
                        let bar = Rect::from_min_size(
                            track.min,
                            vec2(track.width() * fill, track.height()),
                        );
                        ui.painter().rect_filled(bar, 3., color);
                        ui.painter().circle_filled(
                            pos2(bar.right(), bar.center().y),
                            2.,
                            style::INK,
                        );
                    }
                    let reading =
                        ui.label(RichText::new(text).size(13.).color(if value.is_some() {
                            style::INK
                        } else {
                            style::MUTED
                        }));
                    if value.is_some() {
                        record_target(&reading, "Profile reflectivity");
                    }
                    ui.end_row();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_only_acquired_sweeps_and_preserve_coverage_gaps() {
        let scan = Arc::new(
            level2::decode_volume(
                include_bytes!("../../../../wxdata/tests/data/kdmx-one-sweep.bin").to_vec(),
            )
            .unwrap(),
        );
        let elevations = level2::elevation_angles(&scan);
        let site = scan.site().unwrap();
        let origin = [f64::from(site.longitude()), f64::from(site.latitude())];
        let radial = &scan.sweeps()[0].radials()[100];
        let [lon, lat] =
            crate::geo::destination_point(origin, f64::from(radial.azimuth_angle_degrees()), 20.);
        let center = (lon, lat);
        let profile = Profile::sample(&scan, &elevations, center, None);
        assert_eq!(profile.rows.len(), 1);
        let gate = profile.rows[0].1.unwrap();
        assert!(gate.beam_height_ft > 0.);
        assert_eq!(Some(gate), level2::sample_native(&scan, RAIN, 0, lon, lat));
        assert!(profile.matches(&scan, center, None));
        assert!(!profile.matches(&scan, center, Some(0)));
        assert!(!profile.matches(&scan, (lon + 0.1, lat), None));
        assert!(Profile::sample(&scan, &elevations, center, Some(0))
            .rows
            .is_empty());
        let distant = Profile::sample(&scan, &elevations, (0., 0.), None);
        assert_eq!(distant.rows.len(), 1);
        assert!(distant.rows[0].1.is_none());
    }

    #[test]
    fn beam_height_units_are_explicit() {
        assert_eq!(altitude(10_000., false), "10000 ft");
        assert_eq!(altitude(10_000., true), "3048 m");
    }
}
