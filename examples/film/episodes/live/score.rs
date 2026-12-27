//! What is heard: the loop of the drum card, and a band that joins it.
use super::plan::*;
use crate::{
    kit::{
        motion::{mix, unit},
        sound::{Track, *},
    },
    make::Score,
};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Three notes and a bass for each bar of four beats.
fn chord(beat: f32) -> ([f32; 4], f32) {
    const ROUND: [([f32; 4], f32); 4] = [
        ([57., 60., 64., 67.], 33.),
        ([57., 60., 65., 69.], 29.),
        ([55., 60., 64., 67.], 36.),
        ([55., 59., 62., 67.], 31.),
    ];
    ROUND[(beat / 4. + 1e-3).floor().max(0.) as usize % 4]
}
/// A short bright chord of many voices.
fn stab(notes: &[f32], long: f32, bright: f32, seed: u32) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = pad(notes, long, bright, bright * 0.35, seed);
    let n = l.len() as f32;
    for side in [&mut l, &mut r] {
        for (i, s) in side.iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            // A pad comes slowly. This one is there at once.
            let come = (t * 3.5).clamp(0.02, 1.);
            *s *= (t * 400.).min(1.) / come * (-t * 3.4 / long).exp() * (1. - i as f32 / n);
        }
    }
    (l, r)
}
/// A tom, or a deep hit that falls.
fn tom(from: f32, to: f32, long: f32) -> Vec<f32> {
    let mut phase = 0.;
    (0..(long * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let f = to + (from - to) * (-t * 16. / long.max(0.3)).exp();
            phase += TAU * f / RATE as f32;
            warm(phase.sin() * (-t * 4.5 / long).exp(), 1.6) * unit((long - t) * 30.)
        })
        .collect()
}
/// A hand clap and a snare: noise with a body.
fn snare() -> Vec<f32> {
    let mut n = Noise(909);
    let mut a = Biquad::high(1_400., 0.7);
    (0..(0.22 * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let body = (TAU * (185. + 60. * (-t * 60.).exp()) * t).sin() * (-t * 26.).exp();
            a.step(n.next()) * (-t * 22.).exp() * 0.55 + body * 0.7
        })
        .collect()
}
/// What a pad of the card sounds like: sound, gain, side.
fn pad_sound(pad: usize) -> (Vec<f32>, f32, f32) {
    match pad {
        0 => (kick(0.7), 0.95, 0.),
        1 => (snap(), 0.42, 0.1),
        2 => (snare(), 0.16, -0.15),
        3 => (tick(88.), 0.30, 0.45),
        4 => (hat(0.05, 71), 0.30, -0.3),
        5 => (hat(0.17, 72), 0.24, 0.35),
        6 => (tom(210., 88., 0.35), 0.42, -0.35),
        _ => (bell(81., 0.18), 0.12, 0.5),
    }
}

pub fn score() -> Score {
    let long = at(LONG);
    let mut band = Track::new(long);
    let mut low = Track::new(long);
    let mut drums = Track::new(long);
    let mut touch = Track::new(long);
    let mut kicks = Vec::new();

    // The finger, then the loop of the card.
    for (beat, pad) in STRIKES {
        let (sound, gain, side) = pad_sound(pad);
        drums.put(at(beat), &sound, gain * 1.1, side);
        touch.put(at(beat), &tick(76.), 0.2, side);
        if pad == 0 {
            kicks.push(at(beat));
        }
    }
    let plays = |pad: usize, beat: f32| match beat {
        // A heart alone, then the loop comes back pad by pad.
        b if (HEART..HEART + 4.).contains(&b) => false,
        b if (HEART + 4.0..PRINT).contains(&b) => pad == 4 || pad == 3,
        b if (PRINT..WALL - 2.).contains(&b) => pad != 6,
        // A breath before the wall, and one before the last hit.
        b if (WALL - 2.0..WALL).contains(&b) => false,
        b if b >= LAST - 1. => false,
        _ => true,
    };
    let mut bar = PLAY;
    while bar < LONG {
        for (pad, (_, _, steps)) in PADS.iter().enumerate() {
            for step in *steps {
                let beat = bar + *step as f32 / 4.;
                if beat < LONG && plays(pad, beat) {
                    let (sound, gain, side) = pad_sound(pad);
                    // Fewer kicks before the wall, so that it lands.
                    drums.put(at(beat), &sound, gain, side);
                    if pad == 0 {
                        kicks.push(at(beat));
                    }
                }
            }
        }
        bar += 4.;
    }
    // Two sounds close together, as a heart makes them.
    for i in 0..8 {
        let t = at(HEART + i as f32);
        drums.put(t, &kick(0.1), 1., 0.);
        drums.put(t + 0.15, &kick(0.), 0.5, 0.);
        kicks.push(t);
    }
    // Faster and faster, then nothing for a moment.
    let mut beat = WALL - 4.;
    while beat < WALL - 1. {
        let k = (beat - WALL + 4.) / 3.;
        drums.put(at(beat), &snare(), 0.10 + 0.22 * k, 0.);
        beat += if k < 0.45 {
            0.5
        } else if k < 0.75 {
            0.25
        } else {
            0.125
        };
    }

    // Bass between the kicks, chords on the offbeats, and a figure that runs.
    let mut n = 0;
    while (n as f32) * 0.25 < LAST {
        let beat = n as f32 * 0.25;
        let step = n % 16;
        n += 1;
        let (notes, root) = chord(beat);
        let quiet = (HEART..HEART + 4.).contains(&beat)
            || ((WALL - 1.0..WALL).contains(&beat) || beat >= LAST - 1.);
        let rises = (PRINT..WALL).contains(&beat);
        if beat >= PLAY && !quiet {
            let up = [
                0., 0., 12., 0., 0., 0., 12., 7., 0., 0., 12., 0., 0., 7., 12., 10.,
            ][step];
            if step % 4 != 0 && !(HEART..PRINT).contains(&beat) {
                low.put(at(beat), &bass(root + up, 0.085), 0.42, 0.);
            }
            if (HEART + 4.0..PRINT).contains(&beat) && step % 8 == 0 {
                low.put(at(beat), &bass(root, 0.8), 0.36, 0.);
            }
        }
        let full = (TUNNEL..HEART).contains(&beat) || beat >= WALL;
        if full && [0, 3, 6, 10, 12].contains(&step) || rises && step % 8 == 0 {
            let open = if rises {
                700. + 3_200. * (beat - PRINT) / 8.
            } else {
                3_600.
            };
            let (l, r) = stab(&notes.map(|n| n + 12.), 0.34, open, n as u32 * 7 + 1);
            band.put(at(beat), &l, 0.30, -0.8);
            band.put(at(beat), &r, 0.30, 0.8);
        }
        let run = match beat {
            b if b < PLAY => 0.05,
            b if b < TUNNEL => 0.08,
            b if b < HEART => 0.105,
            b if b < HEART + 4. => 0.04,
            b if b < PRINT => 0.08,
            b if b < WALL - 1. => 0.10,
            b if b < WALL || b >= LAST - 1. => 0.,
            _ => 0.115,
        };
        if run > 0. && [0, 2, 3, 5, 6, 8, 10, 11, 13, 14].contains(&step) {
            let figure = [0, 0, 2, 1, 0, 3, 2, 0, 1, 0, 3, 2, 0, 1, 3, 2];
            let high = if step % 5 == 0 { 24. } else { 12. };
            let side = if step % 2 == 0 { -0.5 } else { 0.5 };
            band.put(
                at(beat),
                &pluck(notes[figure[step]] + high, 0.16, 0.8),
                run * 1.3,
                side,
            );
        }
    }
    // A tune over it, where the picture is widest.
    let tune = [
        (0., 76.),
        (0.75, 79.),
        (1.5, 81.),
        (2.5, 79.),
        (3., 76.),
        (4., 77.),
        (4.75, 81.),
        (5.5, 84.),
        (6.5, 81.),
        (7., 77.),
    ];
    let more = [
        (8., 79.),
        (8.75, 76.),
        (9.5, 79.),
        (10.5, 84.),
        (11., 83.),
        (12., 79.),
        (12.75, 83.),
        (13.5, 86.),
        (14.5, 83.),
        (15., 79.),
    ];
    for start in [TUNNEL, ROUND, WALL - 0.] {
        for (i, (b, note)) in tune.iter().chain(&more).enumerate() {
            let beat = start + b;
            if beat < LAST && (beat < HEART || beat >= WALL) {
                let side = if i % 2 == 0 { 0.25 } else { -0.25 };
                band.put(at(beat), &pluck(*note, 0.34, 1.), 0.13, side);
                band.put(at(beat), &bell(*note, 0.4), 0.06, -side);
            }
        }
    }
    // Wide chords below everything.
    let mut bar = 0.;
    while bar < LONG {
        let (notes, _) = chord(bar);
        let (dark, bright, gain) = match bar {
            b if b < TUNNEL => (300., 1_400., 0.13),
            b if b < HEART => (900., 1_900., 0.13),
            b if b < PRINT => (250., 900., 0.18),
            b if b < WALL => (500. + 220. * (b - PRINT), 900. + 420. * (b - PRINT), 0.15),
            _ => (1_200., 2_300., 0.14),
        };
        let more = if bar + 4. >= LONG { 0. } else { 0.4 };
        let (l, r) = pad(&notes, at(4.) + more, dark, bright, bar as u32 * 7 + 3);
        band.put(at(bar), &l, gain, -0.8);
        band.put(at(bar), &r, gain, 0.8);
        bar += 4.;
    }

    // What is seen: cards that fly, grow, turn over, and light that comes.
    for (i, cut) in [TUNNEL, SIZES, ROUND, HAND, LAMP, HEART, PRINT, WALL]
        .iter()
        .enumerate()
    {
        let air = rush(at(1.6), 300., 5_200., 0.92, i as u32 * 31 + 9);
        touch.put(at(cut - 1.5), &air, 0.26, 0.);
        touch.put(at(*cut), &tom(150., 38., 0.8), 0.5, 0.);
        touch.put(
            at(*cut),
            &rush(0.8, 7_000., 900., 0.02, i as u32 + 40),
            0.22,
            0.,
        );
    }
    for (i, grow) in GROWS.iter().enumerate() {
        for (k, n) in [0., 7., 12., 16.].iter().enumerate() {
            let t = at(*grow) + k as f32 * 0.03;
            touch.put(
                t,
                &pluck(69. + 5. * i as f32 + n, 0.4, 0.9),
                0.17,
                k as f32 * 0.4 - 0.6,
            );
        }
        touch.put(at(*grow), &tom(120. - 20. * i as f32, 45., 0.5), 0.5, 0.);
    }
    for (i, turn) in TURNS.iter().enumerate() {
        let side = if i % 2 == 0 { 0.5 } else { -0.5 };
        touch.put(
            at(*turn) - 0.04,
            &rush(0.3, 900., 3_800., 0.35, i as u32 * 5 + 77),
            0.34,
            side,
        );
    }
    for (i, from) in SWEEPS.iter().enumerate() {
        touch.put(at(from + 0.4), &tick(64.), 0.35, 0.);
        // The slider clicks through its steps.
        for k in 0..14 {
            let part = k as f32 / 13.;
            let up = if i % 2 == 0 { part } else { 1. - part };
            let t = at(from + 0.5 + 1.8 * (0.5 - (part * std::f32::consts::PI).cos() * 0.5));
            let note = [
                57., 60., 62., 64., 67., 69., 72., 74., 76., 79., 81., 84., 86., 88.,
            ];
            let n = (up * 13.).round() as usize;
            touch.put(t, &pluck(note[n] + 12., 0.09, 0.6), 0.10, up * 1.4 - 0.7);
        }
    }
    for wave in [PLAY, TUNNEL + 4., DAY, NIGHT, WAVES[0], WAVES[1], LAST] {
        for i in 0..16 {
            let t = at(wave) + 0.03 + i as f32 * 0.034;
            let note = 72. + [0., 4., 7., 12., 16., 19., 24.][i * 3 % 7];
            touch.put(
                t,
                &tick(note),
                0.17 * (1. - i as f32 / 22.),
                (i % 5) as f32 * 0.4 - 0.8,
            );
        }
    }
    touch.put(at(NIGHT), &tick(60.), 0.5, 0.);
    // A long way up to the last layer.
    let up = rush(at(7.2), 200., 7_500., 0.95, 555);
    touch.put(at(PRINT) - 0.1, &up, 0.30, 0.);
    for i in 0..56 {
        let k = i as f32 / 56.;
        let t = at(mix(PRINT, WALL - 1., k.powf(0.62)));
        touch.put(
            t,
            &tick(60. + 26. * k),
            0.05 + 0.09 * k,
            (i % 3) as f32 * 0.5 - 0.5,
        );
    }
    for (i, n) in [69., 72., 76., 81., 84.].into_iter().enumerate() {
        touch.put(
            at(DONE) + i as f32 * 0.035,
            &bell(n, 1.7),
            0.15,
            i as f32 * 0.35 - 0.7,
        );
        touch.put(
            at(LAST) + i as f32 * 0.04,
            &bell(n, 2.),
            0.13,
            0.7 - i as f32 * 0.35,
        );
    }
    drums.put(at(LAST), &kick(0.7), 0.95, 0.);
    low.put(at(LAST), &bass(33., 1.2), 0.4, 0.);

    band.duck(&kicks, 0.62, 0.26);
    low.duck(&kicks, 0.45, 0.14);
    let mut all = Track::new(long);
    for (part, gain) in [(&band, 1.05), (&low, 0.95), (&drums, 1.), (&touch, 0.85)] {
        all.add(part, gain);
    }
    let mut wet = Track::new(long);
    wet.add(&touch, 0.5);
    wet.add(&band, 0.45);
    wet.add(&drums, 0.07);
    all.add(&wet.room(1.6, 0.4), 0.24);
    let mut far = Track::new(long);
    far.add(&band, 0.35);
    all.add(&far.echo(at(0.75), 0.35), 0.2);
    all.left = Biquad::high(30., 0.7).run(&all.left);
    all.right = Biquad::high(30., 0.7).run(&all.right);
    // Quiet at first, close to the heart, and in the two breaths: so the hits are hits.
    let level = [
        (0., 0.62),
        (PLAY - 0.2, 0.62),
        (PLAY, 1.),
        (HEART - 0.1, 1.),
        (HEART, 0.6),
        (HEART + 4., 0.62),
        (PRINT, 0.72),
        (WALL - 1.05, 1.),
        (WALL - 0.95, 0.22),
        (WALL - 0.04, 0.22),
        (WALL, 1.12),
        (LAST - 1.05, 1.),
        (LAST - 0.95, 0.25),
        (LAST - 0.04, 0.25),
        (LAST, 1.1),
        (LONG, 1.1),
    ];
    all.each(|i, s| {
        let beat = i as f32 / RATE as f32 / BEAT;
        let n = level.iter().rposition(|l| l.0 <= beat).unwrap_or(0);
        let (a, b) = (level[n], level[(n + 1).min(level.len() - 1)]);
        s * mix(a.1, b.1, unit((beat - a.0) / (b.0 - a.0).max(1e-3)))
    });
    // The soft end is for the loudest hits only, or everything would be one loud block.
    let peak = 10_f32.powf((-15.5 - all.loudness()) / 20.);
    all.each(|_, s| warm(s * peak, 0.9));
    let n = all.len();
    let fade = (0.25 * RATE as f32) as usize;
    all.each(|i, s| s * ((n - i) as f32 / fade as f32).min(1.));
    all.master(-14., 0.84);
    let heard = all.middle();
    Score {
        mix: all,
        parts: BTreeMap::from([("all", heard)]),
    }
}
