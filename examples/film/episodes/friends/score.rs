//! What is heard: a voice without words that says them anyway, and a band of small sounds.
use super::plan::*;
use crate::{
    kit::sound::{Front as F, Syllable, Track, Vowel as V, *},
    make::Score,
};
use rusty_gui::CaptionWord;
use std::collections::BTreeMap;

type Part = (f32, f32, f32, F, V, V);
/// When a sentence begins, and its words.
type Sentence = (f32, Vec<(&'static str, Vec<Part>)>);
/// Everything the orb says: where it begins, and each word with its syllables as
/// (seconds after the beginning, length, note, how it starts, vowel, vowel it ends on).
pub fn lines() -> Vec<Sentence> {
    vec![
        (
            0.03,
            vec![("Hi.", vec![(0., 0.42, 64., F::Breath, V::Ah, V::Ee)])],
        ),
        (
            HOOK,
            vec![
                ("I\u{2019}m", vec![(0., 0.2, 60., F::None, V::Ah, V::Mm)]),
                ("a", vec![(0.23, 0.12, 57., F::None, V::Uh, V::Uh)]),
                (
                    "widget.",
                    vec![
                        (0.38, 0.17, 64., F::Soft, V::Oo, V::Ih),
                        (0.58, 0.42, 60., F::Pop, V::Ih, V::Eh),
                    ],
                ),
            ],
        ),
        (
            LISTEN,
            vec![
                ("I", vec![(0., 0.18, 57., F::None, V::Ah, V::Ee)]),
                (
                    "listen.",
                    vec![
                        (0.22, 0.2, 60., F::Pop, V::Ih, V::Ih),
                        (0.45, 0.3, 57., F::Hiss, V::Eh, V::Mm),
                    ],
                ),
            ],
        ),
        (
            THINK,
            vec![
                ("I", vec![(0., 0.18, 60., F::None, V::Ah, V::Ee)]),
                ("think.", vec![(0.25, 0.5, 64., F::Soft, V::Ih, V::Mm)]),
            ],
        ),
        (
            SPEAK,
            vec![
                ("I", vec![(0., 0.18, 64., F::None, V::Ah, V::Ee)]),
                (
                    "speak.",
                    vec![
                        (0.25, 0.3, 69., F::Hiss, V::Ee, V::Ee),
                        (0.56, 0.16, 71., F::None, V::Ee, V::Ah),
                        (0.73, 0.52, 72., F::None, V::Ah, V::Oh),
                    ],
                ),
            ],
        ),
        (
            BROUGHT,
            vec![
                ("And", vec![(0., 0.15, 64., F::None, V::Eh, V::Mm)]),
                ("I", vec![(0.17, 0.13, 64., F::None, V::Ah, V::Ee)]),
                ("brought", vec![(0.32, 0.24, 62., F::Pop, V::Oh, V::Ah)]),
            ],
        ),
        (
            NUMBER,
            vec![
                (
                    "19",
                    vec![
                        (0., 0.2, 69., F::None, V::Ah, V::Ee),
                        (0.22, 0.24, 72., F::Pop, V::Ee, V::Mm),
                    ],
                ),
                ("friends.", vec![(0.5, 0.55, 76., F::Soft, V::Eh, V::Mm)]),
            ],
        ),
        (
            ALL,
            vec![
                (
                    "Every",
                    vec![
                        (0., 0.16, 64., F::None, V::Eh, V::Eh),
                        (0.17, 0.14, 62., F::None, V::Er, V::Ee),
                    ],
                ),
                ("one", vec![(0.34, 0.24, 60., F::None, V::Oo, V::Uh)]),
                ("of", vec![(0.6, 0.12, 60., F::None, V::Uh, V::Uh)]),
                ("us", vec![(0.74, 0.26, 64., F::None, V::Uh, V::Uh)]),
                ("is", vec![(1.06, 0.16, 67., F::None, V::Ih, V::Ih)]),
                ("plain", vec![(1.26, 0.32, 69., F::Pop, V::Eh, V::Ee)]),
                ("Rust.", vec![(1.62, 0.6, 72., F::Soft, V::Uh, V::Uh)]),
            ],
        ),
    ]
}
/// The words of the last line with their times, for the captions widget.
pub fn words() -> Vec<CaptionWord> {
    let all = lines();
    let mut out = Vec::new();
    if let Some((at, words)) = all.last() {
        for (word, parts) in words {
            let from = at + parts.first().map_or(0., |p| p.0);
            let to = at + parts.last().map_or(0., |p| p.0 + p.1);
            out.push(CaptionWord::new(
                *word,
                (from * 1000.) as u64,
                (to * 1000.) as u64,
            ));
        }
    }
    out
}
pub fn said() -> Vec<(f32, f32, String)> {
    let all = lines();
    (all.iter().enumerate())
        .map(|(i, (at, words))| {
            let text: Vec<_> = words.iter().map(|w| w.0).collect();
            let next = all.get(i + 1).map_or(END, |n| n.0);
            (*at, next.min(at + 3.2) - 0.05, text.join(" "))
        })
        .collect()
}

pub fn score() -> Score {
    let mut syllables = Vec::new();
    for (at, words) in lines() {
        for (from, long, note, front, a, b) in words.into_iter().flat_map(|w| w.1) {
            syllables.push(Syllable {
                at: at + from,
                long,
                note: note - 5.,
                front,
                from: a,
                to: b,
            });
        }
    }
    // The last breath: it hums while the name is on screen.
    syllables.push(Syllable {
        at: END + 0.1,
        long: 1.5,
        note: 60.,
        front: F::None,
        from: V::Mm,
        to: V::Oh,
    });
    let voice = sing(&syllables, LONG);

    let mut speech = Track::new(LONG);
    speech.put(0., &voice, 0.74, 0.);
    // Something like glass doubles the melody, so that it is no person and no machine.
    for s in &syllables {
        speech.put(s.at + 0.012, &bell(s.note + 24., 0.22), 0.055, 0.25);
    }

    let mut band = Track::new(LONG);
    let mut drums = Track::new(LONG);
    let mut low = Track::new(LONG);
    let mut touch = Track::new(LONG);

    // Chords, two seconds each. The bright half of the film stands on the fourth and the fifth.
    let chord = |t: f32| -> ([f32; 4], f32) {
        let bar = (t / 2.) as usize;
        if is_day(t) {
            [([65., 69., 72., 76.], 41.), ([67., 71., 74., 79.], 43.)][bar % 2]
        } else {
            [
                ([57., 64., 67., 72.], 33.),
                ([53., 60., 67., 69.], 41.),
                ([60., 64., 67., 74.], 36.),
                ([55., 62., 67., 71.], 43.),
            ][bar % 4]
        }
    };
    for bar in 0..(LONG / 2.).ceil() as usize {
        let t = bar as f32 * 2.;
        let (notes, root) = chord(t + 0.1);
        let bright = if t < NUMBER {
            900.
        } else if is_day(t + 0.5) {
            3_200.
        } else {
            1_900.
        };
        let (l, r) = pad(&notes, 2.35, bright * 0.5, bright, bar as u32 + 5);
        let gain = if t < 0.5 { 0.10 } else { 0.13 };
        for (side, x) in [(-0.8, &l), (0.8, &r)] {
            band.put(t, x, gain, side);
        }
        if (NUMBER - 0.1..ALL - 0.1).contains(&t) {
            for (at, up, long) in [
                (0., 0., 0.42),
                (0.75, 0., 0.2),
                (1.25, 12., 0.16),
                (1.5, 7., 0.32),
            ] {
                low.put(t + at, &bass(root + up, long), 0.30, 0.);
            }
        } else if t >= 0.5 || bar == 0 {
            low.put(t, &bass(root, 1.7), 0.22, 0.);
        }
    }
    // Drums come with the friends and go when all of them are seen.
    let mut beats = Vec::new();
    let mut half = (NUMBER * 2.) as usize;
    while half as f32 * 0.5 < ALL - 0.2 {
        let t = half as f32 * 0.5;
        if half % 2 == 0 {
            drums.put(t, &kick(0.5), 0.70, 0.);
            beats.push(t);
        } else {
            drums.put(t, &snap(), 0.42, 0.1);
        }
        for (i, gain) in [(0, 0.10), (1, 0.20), (2, 0.14), (3, 0.09)] {
            let late = if i % 2 == 1 { 0.012 } else { 0. };
            let seed = (half * 4 + i) as u32 * 97 + 3;
            drums.put(
                t + i as f32 * 0.125 + late,
                &hat(0.04, seed),
                gain,
                if i % 2 == 0 { -0.35 } else { 0.4 },
            );
        }
        half += 1;
    }
    // Before that only a heart.
    for t in [HOOK - 0.12, CODE, LISTEN, THINK, SPEAK] {
        drums.put(t, &kick(0.1), 0.42, 0.);
        beats.push(t);
    }
    drums.put(ALL, &kick(0.8), 0.95, 0.);
    beats.push(ALL);
    // Four beats for everybody, and one for the name.
    for t in PULSES.into_iter().chain([END + 0.18]) {
        drums.put(t, &kick(0.9), 0.92, 0.);
        beats.push(t);
        for i in 0..4 {
            let seed = (t * 40.) as u32 + i * 13;
            drums.put(
                t + i as f32 * 0.125,
                &hat(0.05, seed),
                0.13,
                if i % 2 == 0 { -0.35 } else { 0.4 },
            );
        }
    }

    // A small figure of plucked notes that follows the chords.
    let mut sixteenth = (FRIENDS / 0.25) as usize;
    while sixteenth as f32 * 0.25 < ALL {
        let t = sixteenth as f32 * 0.25;
        let (notes, _) = chord(t);
        let figure = [0, 2, 3, 1, 2, 0, 3, 2];
        if [0, 1, 3, 4, 6].contains(&(sixteenth % 8)) {
            let n = notes[figure[sixteenth % 8]] + 12.;
            band.put(
                t,
                &pluck(n, 0.24, 0.5),
                0.085,
                if sixteenth % 2 == 0 { -0.5 } else { 0.5 },
            );
        }
        sixteenth += 1;
    }

    // What the pictures do.
    for c in cues() {
        let (notes, _) = chord(c.at);
        let tone = |i: usize| notes[i % 4] + 12. * (i / 4) as f32;
        match c.what {
            Sound::Type => touch.put(c.at, &tick(84. + (c.step % 5) as f32 * 2.), 0.20, 0.1),
            Sound::Press => {
                touch.put(c.at, &tick(tone(0)), 0.42, 0.);
                touch.put(c.at, &pluck(tone(c.step) + 12., 0.35, 0.8), 0.20, 0.15);
            }
            Sound::Note => touch.put(
                c.at,
                &bell(tone(c.step) + 12., 0.5),
                0.17,
                -0.2 + 0.1 * c.step as f32,
            ),
            Sound::Drop => {
                touch.put(c.at, &kick(0.9), 0.30, 0.);
                touch.put(c.at, &pluck(tone(1), 0.5, 0.3), 0.24, 0.3);
            }
            Sound::Fly => {
                let side = if c.step % 2 == 0 { 0.5 } else { -0.5 };
                touch.put(
                    c.at - 0.16,
                    &rush(0.42, 500., 2_600., 0.45, c.step as u32 * 31 + 9),
                    0.10,
                    side,
                );
            }
            Sound::Open => {
                touch.put(c.at - 0.9, &rush(1.3, 240., 5_200., 0.72, 5), 0.24, 0.);
                for (i, n) in notes.iter().enumerate() {
                    touch.put(
                        c.at + i as f32 * 0.035,
                        &bell(n + 12., 1.4),
                        0.13,
                        -0.6 + 0.4 * i as f32,
                    );
                }
            }
            Sound::Pulse => {
                let i = PULSES.iter().position(|p| *p == c.at).unwrap_or(0);
                for (k, n) in notes.iter().enumerate() {
                    let n = n + 12. + [0., 3., 5., 7.][i];
                    touch.put(
                        c.at + k as f32 * 0.02,
                        &bell(n, 0.9),
                        0.12,
                        -0.6 + 0.4 * k as f32,
                    );
                    touch.put(c.at, &pluck(n - 12., 0.4, 0.8), 0.10, 0.5 - 0.3 * k as f32);
                }
            }
            Sound::Close => touch.put(c.at - 0.1, &rush(0.9, 4_200., 160., 0.12, 8), 0.26, 0.),
        }
    }

    band.duck(&beats, 0.45, 0.30);
    low.duck(&beats, 0.35, 0.16);
    // The voice has the room while it speaks.
    let spoken: Vec<f32> = lines().iter().map(|l| l.0).collect();
    band.duck(&spoken, 0.35, 1.4);

    let mut mix = Track::new(LONG);
    mix.add(&band, 1.);
    mix.add(&low, 1.);
    mix.add(&drums, 1.);
    mix.add(&touch, 1.);
    mix.add(&speech, 1.);
    let mut wet = Track::new(LONG);
    wet.add(&speech, 0.5);
    wet.add(&touch, 0.55);
    wet.add(&band, 0.35);
    wet.add(&drums, 0.05);
    mix.add(&wet.room(1.9, 0.42), 0.26);
    let mut far = Track::new(LONG);
    far.add(&speech, 0.5);
    far.add(&touch, 0.4);
    mix.add(&far.echo(0.375, 0.35), 0.20);
    let mut cut = Biquad::high(28., 0.7);
    mix.left = cut.run(&mix.left);
    cut = Biquad::high(28., 0.7);
    mix.right = cut.run(&mix.right);
    mix.each(|_, s| warm(s, 1.15));
    // The film ends where it began, so that it can go round.
    let n = mix.len();
    let fade = (0.25 * RATE as f32) as usize;
    mix.each(|i, s| s * ((n - i) as f32 / fade as f32).min(1.) * (i as f32 / 96.).min(1.));
    mix.master(-14., 0.84);
    let whole = mix.middle();
    let music: Vec<f32> = (band.middle().iter().zip(low.middle()).zip(drums.middle()))
        .map(|((a, b), c)| a + b * 0.6 + c)
        .collect();
    Score {
        mix,
        parts: BTreeMap::from([("voice", voice), ("all", whole), ("music", music)]),
    }
}
