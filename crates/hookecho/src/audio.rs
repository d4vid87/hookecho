//! Alert audio cues: synthesized tones, a bundled severe-warning chime, and optional user files.
//!
//! Playback runs on a detached thread that owns the output stream for its lifetime, so the
//! call returns immediately. A missing/busy audio device or an undecodable file is logged,
//! never fatal — headless and audio-less machines keep working.
//!
//! The web build has no rodio (cpal's WebAudio backend needs a user-gesture resume and a stream
//! to keep alive); it renders the same tones into a one-shot `<audio>` element instead — see the
//! bottom of this file.

use crate::settings::AlertSound;
#[cfg(not(target_arch = "wasm32"))]
const STORM_CHIME_MP3: &[u8] = include_bytes!("../assets/severe-warning-chime.mp3");
#[cfg(any(target_arch = "wasm32", test))]
const STORM_CHIME_MS: u32 = 2136;
#[cfg(not(target_arch = "wasm32"))]
use rodio::source::{SineWave, Source};
#[cfg(not(target_arch = "wasm32"))]
use rodio::Sink;
#[cfg(not(target_arch = "wasm32"))]
use std::io::BufReader;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

const TONE_RATE: u32 = 16_000;
const EAS_MS: u32 = 8_000;

/// Local attention sound only. Both players use the approved preview's equal
/// 853/960 Hz mix, -12 dBFS peak and 8 ms raised-cosine fades.
fn attention_signal() -> impl Iterator<Item = i16> {
    let len = TONE_RATE * EAS_MS / 1000;
    let fade = TONE_RATE * 8 / 1000;
    (0..len).map(move |i| {
        let edge = i.min(len - 1 - i).min(fade);
        let envelope = 0.5 - 0.5 * (std::f64::consts::PI * edge as f64 / fade as f64).cos();
        let phase = std::f64::consts::TAU * i as f64 / TONE_RATE as f64;
        let mix = ((853.0 * phase).sin() + (960.0 * phase).sin()) * 0.5;
        (mix * envelope * 0.251_188_643 * i16::MAX as f64).round() as i16
    })
}

#[cfg(not(target_arch = "wasm32"))]
static TONE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn tone_epoch() -> u64 {
    TONE_EPOCH.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn stop_tones() {
    TONE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

/// Play an alert sound once at `volume` (0.0..=1.0), non-blocking. Best-effort: failures logged.
#[cfg(not(target_arch = "wasm32"))]
pub fn play(sound: &AlertSound, volume: f32) {
    let sound = sound.clone();
    let epoch = tone_epoch();
    std::thread::spawn(move || play_blocking(&sound, volume, epoch));
}

/// [`play`], but on the calling thread: returns when the sound has finished.
///
/// This is what lets the tone come *before* the voice instead of on top of it — see
/// `speech::announce`, which owns the one thread both of them run on.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn play_blocking(sound: &AlertSound, volume: f32, epoch: u64) {
    let cancelled = || tone_epoch() != epoch;
    if cancelled() { return; }
    let (_stream, handle) = match rodio::OutputStream::try_default() {
        Ok(s) => s,
        Err(e) => {
            log::warn!("no audio output for alert sound: {e}");
            return;
        }
    };
    let sink = match Sink::try_new(&handle) {
        Ok(s) => s,
        Err(e) => {
            log::warn!("audio sink failed: {e}");
            return;
        }
    };
    sink.set_volume(volume.clamp(0.0, 1.0));
    // Prepare without emitting samples, since opening the device and decoding can race mute.
    sink.pause();
    match sound {
        AlertSound::StormChime => {
            if let Ok(src) = rodio::Decoder::new(std::io::Cursor::new(STORM_CHIME_MP3)) {
                sink.append(src);
            } else {
                append_builtin(&sink, &AlertSound::Chime);
            }
        }
        AlertSound::Custom(path) => {
            if !append_file(&sink, path) {
                // Fall back to the default chime so the alert is never silent.
                append_builtin(&sink, &AlertSound::Chime);
            }
        }
        builtin => append_builtin(&sink, builtin),
    }
    if !cancelled() { sink.play(); }
    drain(&sink, Duration::from_secs(30), cancelled);
}

/// Play WAV bytes that some other part of the app just produced (today: Piper's stdout), and
/// return when they have finished.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn play_wav_blocking(bytes: Vec<u8>, volume: f32, cancelled: impl Fn() -> bool) {
    if cancelled() { return; }
    let Ok((_stream, handle)) = rodio::OutputStream::try_default() else {
        log::warn!("no audio output for speech");
        return;
    };
    let Ok(sink) = Sink::try_new(&handle) else {
        return;
    };
    sink.set_volume(volume.clamp(0.0, 1.0));
    sink.pause();
    match rodio::Decoder::new(std::io::Cursor::new(bytes)) {
        Ok(src) => sink.append(src),
        Err(e) => {
            log::warn!("speech audio decode failed: {e}");
            return;
        }
    }
    // A spoken warning runs longer than any tone, and a long instruction longer still.
    if !cancelled() { sink.play(); }
    drain(&sink, Duration::from_secs(120), cancelled);
}

/// Wait for the sink to empty, but not forever.
///
/// `Sink::sleep_until_end` is a channel receive that never returns if the device disappears
/// mid-stream — unplug a USB headset and the thread is gone for the life of the process. That was
/// survivable when every playback owned a throwaway thread; now that one thread serializes the
/// tone and the speech behind a lock, a wedged wait would silence every warning after it.
#[cfg(not(target_arch = "wasm32"))]
fn drain(sink: &Sink, cap: Duration, cancelled: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !sink.empty() {
        if cancelled() {
            sink.stop();
            return;
        }
        if start.elapsed() >= cap {
            sink.stop();
            log::warn!("audio device stopped draining after {cap:?}; giving up on this cue");
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn stopping_playback_discards_audio_already_in_the_sink() {
    let (sink, mut output) = Sink::new_idle();
    sink.append(rodio::buffer::SamplesBuffer::new(1, 16_000, vec![0.5; 160]));
    // Use Rodio's in-memory sink so the regression cannot produce sound.
    assert_eq!(output.next(), Some(0.5));
    drain(&sink, Duration::from_secs(1), || true);
    // Rodio applies stop to its source on its next control update (every 5 ms).
    assert!(output.skip(80).take(80).all(|sample| sample == 0.0));
}

/// Try to queue a user audio file (wav/mp3/ogg/flac). Returns false (logged) on any failure.
#[cfg(not(target_arch = "wasm32"))]
fn append_file(sink: &Sink, path: &str) -> bool {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            log::warn!("alert sound file open failed ({path}): {e}");
            return false;
        }
    };
    match rodio::Decoder::new(BufReader::new(file)) {
        Ok(src) => {
            sink.append(src);
            true
        }
        Err(e) => {
            log::warn!("alert sound decode failed ({path}): {e}");
            false
        }
    }
}

/// Queue a synthesized tone. File-backed choices fall back to `Chime` here.
#[cfg(not(target_arch = "wasm32"))]
fn append_builtin(sink: &Sink, sound: &AlertSound) {
    let tone = |freq: f32, ms: u64| SineWave::new(freq).take_duration(Duration::from_millis(ms));
    match sound {
        // Two-tone alert: high then lower, gentle fade so it isn't harsh.
        AlertSound::Chime | AlertSound::Custom(_) | AlertSound::StormChime => {
            sink.append(tone(880.0, 280).fade_in(Duration::from_millis(20)));
            sink.append(tone(660.0, 320));
        }
        // Single bright note with a quick fade tail.
        AlertSound::Ding => {
            sink.append(tone(1047.0, 220).fade_in(Duration::from_millis(10)));
        }
        // Rising/falling siren sweep, two cycles.
        AlertSound::Siren => {
            for _ in 0..2 {
                sink.append(tone(600.0, 200));
                sink.append(tone(900.0, 200));
            }
        }
        // Three urgent bursts separated by gaps (silence via near-zero-amplitude tone).
        AlertSound::Alarm => {
            for _ in 0..3 {
                sink.append(tone(950.0, 160));
                sink.append(tone(950.0, 90).amplify(0.0));
            }
        }
        AlertSound::Eas => sink.append(rodio::buffer::SamplesBuffer::new(
            1,
            TONE_RATE,
            attention_signal().collect::<Vec<_>>(),
        )),
        // Four rapid low ticks.
        AlertSound::Pulse => {
            for _ in 0..4 {
                sink.append(tone(440.0, 70));
                sink.append(tone(440.0, 50).amplify(0.0));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Web
// ---------------------------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
thread_local! {
    // Independent cues can overlap. Keep handles so mute can interrupt all of them.
    static WEB_TONES: std::cell::RefCell<Vec<web_sys::HtmlAudioElement>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn stop_tones() {
    WEB_TONES.with_borrow_mut(|tones| {
        for el in tones.drain(..) {
            let _ = el.pause();
        }
    });
}

/// Play an alert sound once at `volume` (0.0..=1.0) through a throwaway `<audio>` element.
///
/// Synthesized tones use WAV data URLs. The deep chime is a hashed offline shell asset.
/// `Custom` has no meaning here — there is no filesystem
/// to read a user's file from — so it falls back to the chime, exactly as a failed open does
/// natively.
///
// ponytail: no rodio and no NWR streaming on the web, and a browser may refuse to play a cue
// that no user gesture asked for (autoplay policy) — the alert is still on screen. A WebAudio
// graph behind a "enable sound" click is the upgrade path if that turns out to matter.
#[cfg(target_arch = "wasm32")]
pub fn play(sound: &AlertSound, volume: f32) {
    use base64::Engine as _;
    let synthesized = |cue: &AlertSound| {
        format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(wav(cue)))
    };
    let src = match sound {
        AlertSound::StormChime => js_sys::Reflect::get(&js_sys::global(), &"__stormChimeUrl".into())
            .ok()
            .and_then(|url| url.as_string())
            .unwrap_or_else(|| synthesized(&AlertSound::Chime)),
        _ => synthesized(sound),
    };
    match web_sys::HtmlAudioElement::new_with_src(&src) {
        Ok(el) => {
            el.set_volume(volume.clamp(0.0, 1.0) as f64);
            // The promise is dropped: a rejection (autoplay blocked) is not worth a task to log.
            let _ = el.play();
            WEB_TONES.with_borrow_mut(|tones| {
                tones.retain(|tone| !tone.paused());
                tones.push(el);
            });
        }
        Err(e) => log::warn!("alert sound element failed: {e:?}"),
    }
}

/// How long [`play`] will be making noise for, in milliseconds.
///
/// The browser gives no completion callback worth having on a throwaway `<audio>` element, so the
/// web build waits out the tone by the clock before it starts speaking.
#[cfg(any(target_arch = "wasm32", test))]
pub fn duration_ms(sound: &AlertSound) -> u32 {
    match sound {
        AlertSound::StormChime => STORM_CHIME_MS,
        AlertSound::Eas => EAS_MS,
        _ => segments(sound).iter().map(|(_, ms)| *ms as u32).sum(),
    }
}

/// The single-frequency cues as `(hz, ms)` runs, `0.0` meaning silence.
#[cfg(any(target_arch = "wasm32", test))]
fn segments(sound: &AlertSound) -> Vec<(f32, u64)> {
    match sound {
        AlertSound::Chime | AlertSound::Custom(_) => vec![(880.0, 280), (660.0, 320)],
        AlertSound::StormChime | AlertSound::Eas => vec![], // Separate audio sources.
        AlertSound::Ding => vec![(1047.0, 220)],
        AlertSound::Siren => [(600.0, 200), (900.0, 200)].repeat(2),
        AlertSound::Alarm => [(950.0, 160), (0.0, 90)].repeat(3),
        AlertSound::Pulse => [(440.0, 70), (0.0, 50)].repeat(4),
    }
}

/// Render a mono PCM WAV. Keep 16-bit precision for the quieter dual tone.
#[cfg(any(target_arch = "wasm32", test))]
fn wav(sound: &AlertSound) -> Vec<u8> {
    let width: u16 = if matches!(sound, AlertSound::Eas) { 2 } else { 1 };
    let byte_rate = TONE_RATE * u32::from(width);
    let data_len = byte_rate * duration_ms(sound) / 1000;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&TONE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes()); // block align
    out.extend_from_slice(&(8 * width).to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    if matches!(sound, AlertSound::Eas) {
        for sample in attention_signal() {
            out.extend_from_slice(&sample.to_le_bytes());
        }
        return out;
    }
    for (hz, ms) in segments(sound) {
        let n = (TONE_RATE as u64 * ms / 1000) as usize;
        let ramp = (TONE_RATE as usize / 200).max(1); // ~5 ms
        for i in 0..n {
            let env = (i.min(n - i - 1) as f32 / ramp as f32).min(1.0);
            let t = i as f32 / TONE_RATE as f32;
            let s = if hz > 0.0 {
                (t * hz * std::f32::consts::TAU).sin() * env
            } else {
                0.0
            };
            out.push((128.0 + s * 120.0) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_storm_chime_decodes() {
        assert!(rodio::Decoder::new(std::io::Cursor::new(STORM_CHIME_MP3)).is_ok());
    }

    #[test]
    fn attention_signal_matches_on_native_and_web_without_playback() {
        let bytes = wav(&AlertSound::Eas);
        let decoded = rodio::Decoder::new(std::io::Cursor::new(bytes)).unwrap();
        let rate = decoded.sample_rate() as usize;
        assert_eq!(decoded.channels(), 1);
        let pcm: Vec<_> = decoded.convert_samples::<f32>().collect();
        assert_eq!(pcm.len(), 8 * rate);
        assert_eq!(duration_ms(&AlertSound::Eas), 8000);
        assert_eq!(pcm.first(), Some(&0.0));
        assert_eq!(pcm.last(), Some(&0.0));
        assert!(pcm.iter().all(|s| s.abs() < 0.252));

        // Both frequencies must be present together throughout the tone.
        for window in pcm.chunks_exact(rate) {
            for hz in [853.0, 960.0] {
                let step = std::f64::consts::TAU * hz / rate as f64;
                let projection: f64 = window
                    .iter()
                    .enumerate()
                    .map(|(i, &s)| s as f64 * (i as f64 * step).sin())
                    .sum();
                assert!((0.124..0.127).contains(&(2.0 * projection / rate as f64)));
            }
        }
        let (sink, output) = Sink::new_idle();
        append_builtin(&sink, &AlertSound::Eas);
        assert!(output.take(pcm.len()).eq(pcm));
    }

    #[test]
    fn wav_header_and_length_match_the_tone() {
        // 220 ms at 16 kHz mono 8-bit = 3520 sample bytes after a 44-byte header.
        let bytes = wav(&AlertSound::Ding);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(&bytes[36..40], b"data");
        let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_len, 3520);
        assert_eq!(bytes.len(), 44 + data_len);
        // Silence sits at the 8-bit midpoint, and the ramp keeps the first sample there.
        assert_eq!(bytes[44], 128);
    }
}
