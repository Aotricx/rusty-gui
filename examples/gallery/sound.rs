//! A voice for the examples: numbers that move like speech, and a short tune with a file around it.
use rusty_gui::media::Spectrum;
use std::{f32::consts::TAU, sync::OnceLock};

/// Samples a second of the tune.
pub const RATE: u32 = 22_050;

/// How loud somebody speaks at `ms`: syllables, words and a breath now and then.
pub fn speech(ms: f32) -> f32 {
    let s = ms / 1000.;
    let syllable = (0.5 + 0.5 * (TAU * s * 3.7 + 1.9 * (TAU * s * 0.61).sin()).sin()).powf(1.4);
    let word = (0.55 + 0.45 * (TAU * s * 1.13 + 0.7).sin()).clamp(0., 1.);
    let breath = ((TAU * s / 5.2).sin() * 6. + 4.2).clamp(0., 1.);
    (syllable * (0.35 + 0.65 * word) * breath).clamp(0., 1.)
}

/// The parts of that voice: two strong places that wander, as vowels do.
pub fn vowels(ms: f32) -> [f32; Spectrum::BANDS] {
    let (s, loud) = (ms / 1000., speech(ms));
    let first = 3.5 + 1.8 * (TAU * s * 0.83).sin();
    let second = 9. + 3. * (TAU * s * 1.27 + 1.).sin();
    std::array::from_fn(|i| {
        let near = |at: f32, wide: f32| (-((i as f32 - at) / wide).powi(2)).exp();
        let hiss = 0.25 * (0.5 + 0.5 * (TAU * s * 2.9 + i as f32).sin());
        loud * (near(first, 2.6) + 0.75 * near(second, 2.2) + hiss).min(1.)
    })
}

/// Eight seconds of a small tune, one channel. It is played into memory once.
pub fn tune() -> &'static [f32] {
    static PLAYED: OnceLock<Vec<f32>> = OnceLock::new();
    PLAYED.get_or_init(play_tune)
}

fn play_tune() -> Vec<f32> {
    let notes = [
        (0., 329.6),
        (0.5, 392.),
        (1., 493.9),
        (1.75, 440.),
        (2.25, 392.),
        (2.75, 293.7),
        (3.5, 329.6),
        (4., 493.9),
        (4.5, 587.3),
        (5.25, 493.9),
        (5.75, 440.),
        (6.25, 329.6),
    ];
    let bass = [(0., 82.4), (1.75, 110.), (3.5, 98.), (5.25, 82.4)];
    (0..RATE as usize * 8)
        .map(|i| {
            let s = i as f32 / RATE as f32;
            let play = |(at, hz): (f32, f32), long: f32, bright: f32| {
                let on = s - at;
                if on < 0. {
                    return 0.;
                }
                let swell = (on * 60.).min(1.) * (-on / long).exp();
                let wave = |k: f32| (TAU * hz * k * on).sin();
                swell * (wave(1.) + bright * wave(2.) + bright * 0.5 * wave(3.01))
            };
            let high: f32 = notes.map(|n| play(n, 0.45, 0.35)).iter().sum();
            let low: f32 = bass.map(|n| play(n, 1.1, 0.5)).iter().sum();
            (0.26 * high + 0.24 * low).clamp(-1., 1.)
        })
        .collect()
}

/// `samples` as a WAV file, which every system and browser plays.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    file.extend([RATE, RATE * 2].iter().flat_map(|v| v.to_le_bytes()));
    file.extend([2_u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend(
        samples
            .iter()
            .flat_map(|s| ((s.clamp(-1., 1.) * 32_767.) as i16).to_le_bytes()),
    );
    file
}
