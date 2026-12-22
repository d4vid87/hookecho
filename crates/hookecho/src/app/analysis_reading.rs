//! Linked Analysis readings share the displayed sweep and the legend's units.
use super::velocity_pins::{velocity_motion, velocity_value};
use super::{display_units, lean_modes::analysis_field, HookEchoApp};
use crate::render::{field_ramps, FieldLayer};
use crate::settings::Settings;
use wxdata::level2::{GateSample, Moment};

impl HookEchoApp {
    pub(super) fn analysis_reading(&self, idx: usize, [lon, lat]: [f64; 2]) -> String {
        if let Some(reading) = self.model_probe(idx, [lon, lat]) {
            return reading;
        }
        let view = &self.views[idx];
        if let Some((layer, _, _)) = analysis_field(view) {
            // A missing value in a hail or accumulation grid must never leak
            // through as an unrelated reading from the underlying sweep.
            let Some((_, state)) = self
                .top_measurement_field(idx)
                .filter(|(top, _)| *top == layer)
            else {
                return "No data".into();
            };
            let Some(frame) =
                state.frame.as_ref().filter(|frame| {
                    state.measurement_status().is_none()
                        && self.field_time_status(idx, layer).is_some_and(
                            |(valid, _, _, aligned)| aligned && valid == frame.stamp.valid_time,
                        )
                })
            else {
                return "No sample".into();
            };
            let Some(value) = frame.sample(lon, lat).value.filter(|v| v.is_finite()) else {
                return "No data".into();
            };
            return field_reading(layer, value, &self.settings);
        }
        if view.custom_product.is_some()
            || view.product_unavailable()
            || view.displayed_station() != view.site.as_deref()
            || !self.station_measurement_is_painted(idx)
        {
            return "No sample".into();
        }
        // The acknowledged key fixes the tilt, dealiasing, cut and precision.
        // Never trigger a new binning pass for pointer movement.
        let Some(shown) = self.pane_shown.get(&idx) else {
            return "No sample".into();
        };
        let Some(sweep) = view
            .volume
            .as_ref()
            .and_then(|v| v.cached_display_sweep((shown.1, shown.2, shown.6, shown.8, shown.10)))
        else {
            return "No sample".into();
        };
        let sample = sweep.sample_at(lon, lat);
        if !self.settings.full_coverage_radar
            && view.displayed_station().is_some_and(wxdata::sites::is_nexrad)
            && sample.is_some_and(|g| super::uploads::outside_display_range(sweep, g.gate))
        {
            return "Range clipped".into();
        }
        if matches!(shown.1, Moment::CorrelationCoefficient | Moment::DifferentialReflectivity) {
            if let (Some(code @ 2..), Some(gate)) = (shown.7, sample) {
                // Match passes_ref in radar.wgsl, including different gate origins.
                let Some(rain) = view.volume.as_ref().and_then(|v|
                    v.cached_display_sweep((Moment::Reflectivity, shown.2, false, shown.8, false)))
                else { return "No sample".into() };
                let km = sweep.first_gate_km + (gate.gate as f32 + 0.5) * sweep.gate_interval_km;
                let x = ((km - rain.first_gate_km) / rain.gate_interval_km).floor();
                let y = (gate.azimuth_deg / 360. * rain.az_bins as f32) as usize % rain.az_bins;
                if x < 0. || x >= rain.gate_count as f32
                    || u32::from(rain.data[y * rain.gate_count + x as usize]) < code {
                    return "REF masked".into();
                }
            }
        }
        gate_reading(
            shown.1,
            sample,
            velocity_motion(shown),
            (super::uploads::encoded_floor(sweep, shown.3), view.appearance.upper_bounds[shown.1.index()]),
            &self.settings,
        )
    }
}

fn field_reading(layer: FieldLayer, value: f32, settings: &Settings) -> String {
    if let Some(field_ramps::FieldScale::Categorical(entries)) =
        field_ramps::ramp_for(layer).map(|r| r.scale)
    {
        return entries
            .iter()
            .find(|(code, _, _)| f32::from(*code) == value)
            .map_or("No data", |(_, _, label)| *label)
            .into();
    }
    let Some(descriptor) = layer.descriptor() else {
        return "No data".into();
    };
    let display = settings.field_display_value(descriptor, value);
    let (v, units) = (display.value, display.units);
    match layer {
        FieldLayer::StormRelativeVelocity => format!("{v:+.1} {units}"),
        FieldLayer::Rotation => format!("{v:.1}{units}"),
        _ if units == "in" => format!("{v:.2} {units}"),
        _ => format!("{v:.1} {units}"),
    }
}

fn gate_reading(
    moment: Moment,
    sample: Option<GateSample>,
    motion: Option<(f32, f32)>,
    (floor, ceiling): (Option<f32>, Option<f32>),
    settings: &Settings,
) -> String {
    let Some(gate) = sample else {
        return "Out of range".into();
    };
    if gate.folded {
        return "Folded".into();
    }
    let value = if moment == Moment::Velocity {
        velocity_value(Some(gate), motion)
    } else {
        gate.value.filter(|v| v.is_finite())
    };
    let Some(value) = value else {
        return "No data".into();
    };
    if floor.is_some_and(|low| value < low) || ceiling.is_some_and(|high| value > high) {
        return "Filtered".into();
    }
    let (factor, units) = display_units(moment, settings);
    let v = value * factor;
    match moment {
        Moment::CorrelationCoefficient => format!("{v:.2}"),
        Moment::DifferentialReflectivity => format!("{v:.2} {units}"),
        Moment::Velocity if v.abs() >= 0.05 => format!("{v:+.1} {units}"),
        Moment::Velocity => format!("0.0 {units}"),
        _ => format!("{v:.1} {units}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::VelocityUnit;

    fn gate(value: f32) -> GateSample {
        GateSample {
            value: Some(value),
            folded: false,
            azimuth_deg: 90.0,
            range_km: 22.0,
            gate: 87,
        }
    }

    #[test]
    fn linked_values_use_legend_units_and_project_storm_motion() {
        let mut settings = Settings {
            velocity_unit: VelocityUnit::Knots,
            ..Settings::default()
        };
        let read =
            |moment, value| gate_reading(moment, Some(gate(value)), None, (None, None), &settings);
        assert_eq!(read(Moment::Velocity, 10.0), "+19.4 kt");
        assert_eq!(read(Moment::CorrelationCoefficient, 0.957), "0.96");
        assert_eq!(read(Moment::DifferentialReflectivity, 1.25), "1.25 dB");
        settings.velocity_unit = VelocityUnit::MetersPerSecond;
        assert_eq!(
            gate_reading(
                Moment::Velocity,
                Some(gate(10.0)),
                Some((14.0, 1.0)),
                (None, None),
                &settings
            ),
            "-4.0 m/s"
        );
        assert_eq!(
            field_reading(FieldLayer::StormRelativeVelocity, 19.43844, &settings),
            "+10.0 m/s"
        );
    }

    #[test]
    fn masked_folded_missing_and_classified_are_distinct() {
        let settings = Settings::default();
        let read = |sample| {
            gate_reading(
                Moment::Reflectivity,
                sample,
                None,
                (Some(16.0), None),
                &settings,
            )
        };
        assert_eq!(read(None), "Out of range");
        assert_eq!(read(Some(gate(11.0))), "Filtered");
        assert_eq!(read(Some(gate(16.0))), "16.0 dBZ");
        assert_eq!(
            read(Some(GateSample {
                value: None,
                ..gate(0.0)
            })),
            "No data"
        );
        assert_eq!(
            read(Some(GateSample {
                folded: true,
                ..gate(0.0)
            })),
            "Folded"
        );
        assert_eq!(field_reading(FieldLayer::Hca, 50.0, &settings), "Wet snow");
        assert_eq!(field_reading(FieldLayer::Hca, 0.0, &settings), "No data");
    }
}
