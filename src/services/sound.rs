//! The logic functions' sounds: short generated tones, as the app makes them (logic/engine.ts
//! `playSound`), so there are no sound files to ship.

use std::sync::OnceLock;

const RATE: u32 = 22_050;

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Square,
    Saw,
}

struct Tone {
    hz: f32,
    start: f32,
    lasts: f32,
    wave: Wave,
    volume: f32,
}

fn tones(kind: &str) -> Vec<Tone> {
    let tone = |hz, start, lasts, wave, volume| Tone {
        hz,
        start,
        lasts,
        wave,
        volume,
    };
    match kind {
        "alert" => [0.0, 0.25, 0.5].map(|s| tone(1000.0, s, 0.15, Wave::Square, 0.12)).into(),
        "alarm" => [(0.0, 880.0), (0.4, 660.0), (0.8, 880.0), (1.2, 660.0)]
            .map(|(s, hz)| tone(hz, s, 0.38, Wave::Saw, 0.1))
            .into(),
        _ => vec![tone(880.0, 0.0, 0.18, Wave::Sine, 0.25), tone(1320.0, 0.16, 0.3, Wave::Sine, 0.25)],
    }
}

/// A whole .wav file.
fn wav(kind: &str) -> Vec<u8> {
    let tones = tones(kind);
    let end = tones.iter().map(|t| t.start + t.lasts).fold(0.0, f32::max) + 0.02;
    let samples = (0..(end * RATE as f32) as u32).map(|i| {
        let now = i as f32 / RATE as f32;
        let sum: f32 = tones
            .iter()
            .filter(|t| (t.start..t.start + t.lasts).contains(&now))
            .map(|t| {
                let at = now - t.start;
                let phase = (at * t.hz).fract();
                let v = match t.wave {
                    Wave::Sine => (phase * std::f32::consts::TAU).sin(),
                    Wave::Square => 1.0 - 2.0 * phase.round(),
                    Wave::Saw => 2.0 * phase - 1.0,
                };
                // Faded in and out: no clicks.
                v * t.volume * (at / 0.01).min((t.lasts - at) / 0.03).clamp(0.0, 1.0)
            })
            .sum();
        (sum.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
    });
    let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let len = data.len() as u32;
    let mut out = Vec::with_capacity(data.len() + 44);
    out.extend(b"RIFF");
    out.extend((36 + len).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend(v.to_le_bytes());
    }
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    for v in [2u16, 16] {
        out.extend(v.to_le_bytes());
    }
    out.extend(b"data");
    out.extend(len.to_le_bytes());
    out.extend(data);
    out
}

/// Play "chime", "alert" or "alarm". Returns at once.
pub fn play(kind: &str) {
    if crate::platform::quiet() {
        return;
    }
    // Kept for good: Windows reads the sound while it plays.
    static WAVS: OnceLock<[(&str, Vec<u8>); 3]> = OnceLock::new();
    let wavs = WAVS.get_or_init(|| ["chime", "alert", "alarm"].map(|k| (k, wav(k))));
    let (_, wav) = wavs.iter().find(|w| w.0 == kind).unwrap_or(&wavs[0]);
    #[cfg(windows)]
    // SAFETY: a whole .wav file in memory that is never freed.
    unsafe {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let _ = PlaySoundW(windows::core::PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
    #[cfg(not(windows))]
    let _ = wav;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_whole_wav_files() {
        for k in ["chime", "alert", "alarm"] {
            let w = wav(k);
            let len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
            assert!(w.len() == len + 44 && len > RATE as usize / 2, "{k}");
            assert!(w[44..].iter().any(|b| *b != 0));
        }
    }
}
