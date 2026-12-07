//! Portable camera stills authorized by the owner. Replay never substitutes a live camera.
use base64::Engine as _;
use chrono::{DateTime, Duration, Utc};
use crate::ui::a11y::Named as _;

const MAX_STILLS: usize = 48;
const MAX_SIDE: u32 = 640;
const SYNC_TOLERANCE: Duration = Duration::minutes(5);
const DEMO: &[u8] = include_bytes!("../../../web/camera-replay-demo.hookecho-camera.json");

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    version: u8,
    camera: String,
    provider: String,
    permission: String,
    radar_site: String,
    point: [f64; 2],
    bearing: Option<f32>,
    horizontal_fov: Option<f32>,
    stills: Vec<Still>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Still {
    captured_at: DateTime<Utc>,
    image_base64: String,
    #[serde(default)]
    vehicle_readings: Vec<VehicleReading>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct VehicleReading {
    instrument: String,
    value: f64,
    unit: String,
    observed_at: DateTime<Utc>,
}

impl Sequence {
    pub(crate) fn parse(bytes: &[u8]) -> anyhow::Result<Self> {
        let mut sequence: Self = serde_json::from_slice(bytes)?;
        anyhow::ensure!(sequence.version == 1, "Unsupported camera replay version");
        let valid_label = |label: &str, max: usize| {
            !label.trim().is_empty() && label.len() <= max && !label.chars().any(char::is_control)
        };
        anyhow::ensure!(valid_label(&sequence.camera, 100) && valid_label(&sequence.provider, 100)
            && valid_label(&sequence.permission, 250), "Camera, provider and reuse permission are required");
        anyhow::ensure!(wxdata::sites::site_by_id(&sequence.radar_site).is_some(), "Unknown radar station");
        anyhow::ensure!((-180.0..=180.0).contains(&sequence.point[0])
            && (-85.0..=85.0).contains(&sequence.point[1]), "Invalid camera location");
        anyhow::ensure!(sequence.bearing.is_none_or(|angle| (0.0..360.0).contains(&angle))
            && sequence.horizontal_fov.is_none_or(|angle| sequence.bearing.is_some() && (1.0..=179.0).contains(&angle)),
            "Invalid camera bearing or horizontal field of view");
        anyhow::ensure!((1..=MAX_STILLS).contains(&sequence.stills.len()), "Use one to 48 stills");
        sequence.stills.sort_unstable_by_key(|still| still.captured_at);
        anyhow::ensure!(sequence.stills.windows(2).all(|pair| pair[0].captured_at != pair[1].captured_at),
            "Each still must have a distinct capture time");
        for still in &sequence.stills {
            let bytes = still.bytes()?;
            let format = image::guess_format(&bytes)?;
            anyhow::ensure!(matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg), "Use PNG or JPEG stills");
            let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
            let (width, height) = reader.into_dimensions()?;
            anyhow::ensure!(width > 0 && height > 0 && width <= MAX_SIDE && height <= MAX_SIDE,
                "Camera stills must fit within 640 × 640 pixels");
            anyhow::ensure!(still.vehicle_readings.len() <= 8, "Use at most eight readings per still");
            for reading in &still.vehicle_readings {
                anyhow::ensure!(reading.value.is_finite() && valid_label(&reading.instrument, 80)
                    && valid_label(&reading.unit, 16)
                    && (reading.observed_at - still.captured_at).abs() <= Duration::minutes(2),
                    "Vehicle readings require an instrument, a finite value, a unit and an observation within two minutes of the image");
            }
        }
        Ok(sequence)
    }

    fn selection(&self, scan: DateTime<Utc>) -> Option<usize> {
        let insertion = self.stills.partition_point(|still| still.captured_at <= scan);
        [insertion.checked_sub(1), (insertion < self.stills.len()).then_some(insertion)]
            .into_iter().flatten()
            .filter(|index| (self.stills[*index].captured_at - scan).abs() <= SYNC_TOLERANCE)
            .min_by_key(|index| ((self.stills[*index].captured_at - scan).abs(), *index))
    }
}

impl Still {
    fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(self.image_base64.len() <= 1024 * 1024, "Camera still exceeds the encoded size limit");
        Ok(base64::engine::general_purpose::STANDARD.decode(&self.image_base64)?)
    }

    fn texture(&self, ctx: &egui::Context) -> anyhow::Result<egui::TextureHandle> {
        let image = crate::image_load::decode_tile(&self.bytes()?)?;
        let color = crate::image_load::color(image, MAX_SIDE as usize, false)?;
        Ok(ctx.load_texture("archived camera still", color, egui::TextureOptions::LINEAR))
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    sequence: Option<Sequence>,
    selected: Option<usize>,
    texture: Option<egui::TextureHandle>,
    allow_reuse: bool,
    show_vehicle: bool,
    message: Option<String>,
}

pub(crate) struct Seek {
    pub site: String,
    pub point: [f64; 2],
    pub time: DateTime<Utc>,
}

impl State {
    pub fn install(&mut self, sequence: Sequence) {
        self.open = true;
        self.sequence = Some(sequence);
        self.selected = None;
        self.texture = None;
        self.allow_reuse = false;
        self.show_vehicle = false;
        self.message = None;
    }

    pub fn show(&mut self, ctx: &egui::Context, scan: Option<DateTime<Utc>>) -> Option<Seek> {
        if !self.open { return None; }
        let mut open = self.open;
        let mut seek = None;
        egui::Window::new("Camera replay").open(&mut open).default_width(354.0)
            .max_width((ctx.content_rect().width() - 24.0).max(160.0)).show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Import camera archive").named("Import camera archive").clicked() {
                        crate::dialog::request_open(crate::dialog::ImportKind::CameraReplay, "");
                    }
                    if ui.button("Load sample").named("Load camera replay sample").clicked() {
                        match Sequence::parse(DEMO) {
                            Ok(sequence) => self.install(sequence),
                            Err(error) => self.message = Some(error.to_string()),
                        }
                    }
                });
                let Some(sequence) = self.sequence.as_ref() else {
                    ui.weak("Open a timestamped still sequence to compare it with the current radar scan.");
                    return;
                };
                ui.strong(&sequence.camera);
                ui.label(format!("{} · {}", sequence.provider, sequence.permission));
                let requested = scan.and_then(|scan| sequence.selection(scan));
                if let Some(still) = requested.map(|index| &sequence.stills[index]) {
                    if requested != self.selected {
                        self.selected = requested;
                        self.texture = match still.texture(ctx) {
                            Ok(texture) => Some(texture),
                            Err(error) => { self.message = Some(error.to_string()); None }
                        };
                    }
                    if let Some(texture) = &self.texture {
                        let size = texture.size_vec2();
                        ui.add(egui::Image::new(texture).fit_to_exact_size(size * (ui.available_width() / size.x).min(1.0)));
                    }
                    let scan = scan.expect("a matched still has a displayed radar time");
                    let seconds = (still.captured_at - scan).num_seconds();
                    let capture = still.captured_at.format("%b %-d %H:%M:%S UTC");
                    let relation = if seconds == 0 { "same time as radar".to_owned() } else {
                        format!("{}s {} radar", seconds.unsigned_abs(), if seconds < 0 { "before" } else { "after" })
                    };
                    ui.label(format!("Captured {capture} · {relation}"));
                    if !still.vehicle_readings.is_empty() {
                        ui.checkbox(&mut self.show_vehicle, "Show consented vehicle readings");
                        if self.show_vehicle {
                            for reading in &still.vehicle_readings {
                                ui.label(format!("{} · {} {} · {}", reading.instrument, reading.value,
                                    reading.unit, reading.observed_at.format("%H:%M:%S UTC")));
                            }
                        }
                    }
                } else {
                    self.selected = None;
                    self.texture = None;
                    ui.weak(if scan.is_some() { "No camera still within five minutes of this scan" }
                        else { "Waiting for a displayed radar scan" });
                }
                let earliest = sequence.stills[0].captured_at;
                if ui.button("Seek radar to first capture").named("Seek radar to first camera capture").clicked() {
                    seek = Some(Seek { site: sequence.radar_site.clone(), point: sequence.point, time: earliest });
                }
                ui.checkbox(&mut self.allow_reuse, "I have permission to share these stills");
                if ui.add_enabled(self.allow_reuse, egui::Button::new("Export camera archive")).clicked() {
                    let mut portable = sequence.clone();
                    for still in &mut portable.stills { still.vehicle_readings.clear(); }
                    match serde_json::to_vec(&portable) {
                        Ok(bytes) => { let _ = crate::dialog::save_bytes("hookecho-camera.json", "json", &bytes); }
                        Err(error) => self.message = Some(error.to_string()),
                    }
                }
                if let Some(message) = &self.message { ui.weak(message); }
            });
        self.open = open;
        seek
    }

    pub fn paint(&self, painter: &egui::Painter, camera: crate::render::mercator::Camera, rect: egui::Rect) {
        let Some(sequence) = self.sequence.as_ref().filter(|_| self.open) else { return };
        crate::ui::detail_window::CameraIdentity {
            site: sequence.camera.clone(), location: String::new(), provider: sequence.provider.clone(),
            point: sequence.point, bearing: sequence.bearing, horizontal_fov: sequence.horizontal_fov,
        }.paint_pin(painter, camera, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_owned_camera_sample_selects_the_closest_still_and_rejects_unmatched_times() {
        let demo = Sequence::parse(DEMO).unwrap();
        assert_eq!(demo.selection(demo.stills[0].captured_at), Some(0));
        assert_eq!(demo.selection(demo.stills[1].captured_at - Duration::seconds(45)), Some(1));
        assert_eq!(demo.selection(demo.stills[0].captured_at - Duration::minutes(6)), None);
        assert!(!demo.stills[0].vehicle_readings.is_empty());
        assert!(crate::image_load::decode_tile(&demo.stills[0].bytes().unwrap()).is_ok());
    }
}
