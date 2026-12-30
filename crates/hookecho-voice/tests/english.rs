//! Exercise a real voice command on the same bounded input as the native mic.
//! See docs/voice-commands.md for the synthetic test recording and attribution.
use hookecho_voice::{Decoder, LIMIT, PACK, command, volume_command};
use std::path::Path;

#[test]
#[ignore = "requires a staged English pack"]
fn spoken_product() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |i: usize| std::fs::read(root.join("target/tinyasr").join(PACK[i].0)).unwrap();
    let decoder = Decoder::new(&read(0), &read(1)).unwrap();
    let clip = root.join("scripts/web/fixtures/show-storm-relative-velocity.wav");
    let mut wave = hound::WavReader::open(clip).unwrap();
    let spec = wave.spec();
    assert_eq!(
        (spec.channels, spec.sample_rate, spec.bits_per_sample),
        (1, 16000, 16)
    );
    let audio: Vec<_> = wave
        .samples::<i16>()
        .take(LIMIT)
        .map(|s| f32::from(s.unwrap()) / 32768.)
        .collect();
    let heard = decoder.hear(&audio).unwrap();
    assert_eq!(command(&heard).as_deref(), Some("product:SRV"), "{heard:?}");
    assert_eq!(
        volume_command(&heard).as_deref(),
        Some("product:SRV"),
        "{heard:?}"
    );
}
