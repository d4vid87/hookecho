use wxdata::level2::{self, Moment};

fn main() {
    let mut out = Vec::new();
    const STEP: f64 = 1.06 / 252.;
    let center_y = 35.355f64.to_radians().tan().asinh();
    for time in ["202511", "203346", "203800"] {
        let file = format!("KTLX20130520_{time}_V06");
        let scan = level2::decode_volume(std::fs::read(&file).unwrap()).unwrap();
        for moment in [Moment::Reflectivity, Moment::Velocity] {
            if moment == Moment::Velocity && time != "203800" {
                continue;
            }
            let sample = level2::native_gate_sampler(&scan, moment, 0, None).unwrap();
            for j in 0..96 {
                let y = center_y + ((47.5 - j as f64) * STEP).to_radians();
                let lat = y.sinh().atan().to_degrees();
                for i in 0..252 {
                    let lon = -98.08 + (i as f64 + 0.5) * STEP;
                    let value = sample(lon, lat).and_then(|v| v.value);
                    let byte = if moment == Moment::Reflectivity {
                        value.filter(|v| *v >= 10.).map_or(0, |v| v.round() as u8)
                    } else {
                        value.map_or(128, |v| {
                            (v * 1.943844).round().clamp(-127., 127.) as i8 as u8
                        })
                    };
                    out.push(byte);
                }
            }
        }
    }
    assert_eq!(out.len(), 252 * 96 * 4);
    std::fs::write("ktlx.bin", out).unwrap();
}
