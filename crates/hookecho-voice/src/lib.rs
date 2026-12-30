//! Offline, bounded push-to-talk. Shared by the native audio thread and the
//! optional browser worker. No audio or transcript belongs in app settings.
mod commands;
pub use commands::{command, volume_command};
use sha2::{Digest, Sha256};
use std::io::Read;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

pub const PACK: [(&str, usize, &str); 2] = [
    (
        "en-ru-uk.tzf.gz",
        33400935,
        "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
    ),
    (
        "silero_vad.onnx.gz",
        1936861,
        "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    ),
];
pub const LIMIT: usize = tinyasr::SAMPLE_RATE as usize * 5;

fn unpack(data: &[u8], index: usize) -> Result<Vec<u8>, String> {
    let (_, size, hash) = PACK[index];
    if data.len() != size || format!("{:x}", Sha256::digest(data)) != hash {
        return Err("Invalid English voice pack. Download again.".into());
    }
    let mut buf = Vec::with_capacity(data.len() * 2);
    flate2::read::GzDecoder::new(data)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct Decoder(tinyasr::Models);

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Decoder {
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(constructor))]
    pub fn new(asr: &[u8], vad: &[u8]) -> Result<Decoder, String> {
        let models = tinyasr::Models::load(tinyasr::Files {
            asr: &unpack(asr, 0)?,
            vad: &unpack(vad, 1)?,
        })?;
        Ok(Decoder(models))
    }

    /// Decode the finished recording after release. Never execute provisional words.
    pub fn hear(&self, audio: &[f32]) -> Result<String, String> {
        if audio.is_empty() || audio.len() > LIMIT || !audio.iter().all(|s| s.is_finite()) {
            return Err("No usable recording".into());
        }
        let text = self.transcribe(audio, 3200)?;
        // A short command like “zoom in” can fall between Silero's 32 ms
        // detection windows. Only on an empty result, shift the same audio by
        // 50 ms and try once more. Never reinterpret a nonempty transcript.
        if text.is_empty() && audio.len() <= LIMIT / 2 && audio.iter().any(|&s| s != 0.) {
            return self.transcribe(audio, 4000);
        }
        Ok(text)
    }
}

impl Decoder {
    fn transcribe(&self, audio: &[f32], lead: usize) -> Result<String, String> {
        let mut tr = tinyasr::Transcription::new(&self.0, "en", 4)?;
        tr.set_context_phrases(
            &[
                "ZDR",
                "KDP",
                "PhiDP",
                "reflectivity",
                "velocity",
                "storm relative velocity",
                "spectrum width",
                "correlation coefficient",
                "differential reflectivity",
                "differential phase",
                "isosurface",
                "outer shell",
                "draw slice",
                "rotation",
                "zoom in all the way",
                "zoom out all the way",
            ],
            tinyasr::DEFAULT_CONTEXT_SCORE,
        );
        tr.push(&[0.; 4000][..lead]);
        tr.push(audio);
        tr.push(&[0.; 6400]);
        tr.finish();
        Ok(tr.flatten().map(|w| w.text).collect::<Vec<_>>().join(" "))
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn intent(text: &str) -> String {
    command(text).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn volume_intent(text: &str) -> String {
    volume_command(text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_corrupt_model() {
        assert!(Decoder::new(&[0; 64], &[]).is_err());
    }
    #[test]
    #[ignore = "requires a staged English pack"]
    fn silence() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tinyasr");
        let read = |i: usize| std::fs::read(dir.join(PACK[i].0)).unwrap();
        let d = Decoder::new(&read(0), &read(1)).unwrap();
        assert_eq!(d.hear(&[0.; 16000]).unwrap(), "");
        assert!(d.hear(&vec![0.; LIMIT + 1]).is_err());
    }
}
