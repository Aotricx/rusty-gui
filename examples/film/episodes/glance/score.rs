//! What is heard: a small band that has the same day. A bell wakes it, the way to work gives it
//! a beat, a heart keeps the time, a record begins to play, and the days run up a scale.
use super::plan::*;
use crate::{
    kit::sound::{Track, *},
    make::Score,
};
use std::collections::BTreeMap;

/// Four notes and a bass for each bar of two seconds.
fn chord(t: f32) -> ([f32; 4], f32) {
    const ROUND: [([f32; 4], f32); 4] = [
        ([57., 61., 64., 66.], 38.),
        ([57., 59., 62., 66.], 35.),
        ([55., 59., 62., 66.], 43. - 12.),
        ([57., 59., 62., 64.], 33.),
    ];
    ROUND[(t / 2.).floor().max(0.) as usize % 4]
}
/// The notes that fit to every chord of the round.
const SCALE: [f32; 5] = [62., 64., 66., 69., 71.];
fn step(i: usize) -> f32 {
    SCALE[i % 5] + 12. * (i / 5) as f32
}

pub fn score() -> Score {
    let mut band = Track::new(LONG);
    let mut low = Track::new(LONG);
    let mut drums = Track::new(LONG);
    let mut touch = Track::new(LONG);
    let mut beats = Vec::new();

    // Wide chords from the first light on. They are dark while the bell rings.
    let mut bar = 0.;
    while bar < LONG - 2. {
        let (notes, root) = chord(bar);
        let (dark, bright, gain) = match bar {
            b if b < STOP - 1. => (200., 500., 0.10),
            b if b < AT[WAY] - 1. => (500., 1_500., 0.15),
            b if b < AT[LOCK] - 1. => (700., 1_900., 0.14),
            b if b < AT[WARMTH] - 1. => (300., 700., 0.15),
            b if b < AT[RUN] - 1. => (400., 2_200., 0.15),
            b if b < AT[MUSIC] - 1. => (300., 900., 0.12),
            b if b < AT[SUMMER] - 1. => (400., 1_100., 0.15),
            b if b < BOARD - 1. => (300., 2_600., 0.16),
            _ => (900., 2_400., 0.16),
        };
        let (l, r) = pad(&notes, 2.5, dark, bright, bar as u32 * 7 + 3);
        band.put(bar, &l, gain, -0.75);
        band.put(bar, &r, gain, 0.75);
        // The bass comes with the way to work, rests at the door, and is back for the evening.
        let plays = (AT[WAY]..AT[LOCK] - 0.5).contains(&bar)
            || (AT[WARMTH] + 0.9..AT[MUSIC] - 0.5).contains(&bar)
            || (PLAY - 0.6..DAYS.0 - 0.5).contains(&bar)
            || (BOARD - 0.6..LONG - 4.).contains(&bar);
        if plays {
            for (at, long, up) in [
                (0., 0.45, 0.),
                (0.75, 0.2, 0.),
                (1.25, 0.2, 12.),
                (1.5, 0.35, 7.),
            ] {
                low.put(bar + at, &bass(root + up, long), 0.30, 0.);
            }
        }
        bar += 2.;
    }

    // Drums: soft at breakfast, full on the road and on the board.
    let mut half = (4.5_f32 / 0.5) as usize;
    while (half as f32) * 0.5 < LONG - 3. {
        let t = half as f32 * 0.5;
        half += 1;
        let (kicks, hats, snaps) = match t {
            t if t < AT[WAY] => (half % 4 == 2, 0.35, false),
            t if t < AT[LOCK] - 0.4 => (true, 1., true),
            t if t < AT[WARMTH] + 0.9 => (false, 0., false),
            t if t < AT[RUN] - 0.4 => (true, 0.7, true),
            // Here a heart beats.
            t if t < AT[MUSIC] - 0.4 => (false, 0.25, false),
            t if t < PLAY => (false, 0., false),
            t if t < DAYS.0 => (half % 2 == 1, 0.5, true),
            t if t < BOARD - 0.1 => (false, 0., false),
            _ => (true, 1., true),
        };
        if kicks {
            drums.put(t, &kick(0.35), 0.62, 0.);
            beats.push(t);
        }
        if snaps && half % 2 == 0 {
            drums.put(t, &snap(), 0.24, 0.12);
        }
        for i in 0..4 {
            let gain = [0.05, 0.10, 0.17, 0.08][i] * hats;
            if gain > 0. {
                let late = if i % 2 == 1 { 0.014 } else { 0. };
                let seed = (half * 4 + i) as u32 * 97 + 3;
                let side = if i % 2 == 0 { -0.35 } else { 0.4 };
                drums.put(t + i as f32 * 0.125 + late, &hat(0.04, seed), gain, side);
            }
        }
    }
    // The heart of the runner: two sounds close together.
    let mut t = AT[RUN];
    while t < goes(RUN) {
        drums.put(t, &kick(0.05), 0.85, 0.);
        drums.put(t + 0.17, &kick(0.), 0.45, 0.);
        beats.push(t);
        t += HEART;
    }

    // A figure of plucked notes. It is the thread through the whole day.
    let mut n = (STOP / 0.25) as usize;
    while (n as f32) * 0.25 < LONG - 2.5 {
        let t = n as f32 * 0.25;
        let gain = match t {
            t if t < 4.5 => 0.05,
            t if t < AT[LOCK] => 0.085,
            t if t < AT[WARMTH] => 0.03,
            t if t < AT[MUSIC] - 0.3 => 0.085,
            t if t < PLAY => 0.,
            t if t < DAYS.0 => 0.05,
            t if t < BOARD => 0.,
            _ => 0.10,
        };
        if gain > 0. && [0, 1, 3, 4, 6].contains(&(n % 8)) {
            let (notes, _) = chord(t);
            let figure = [0, 2, 3, 1, 2, 0, 3, 2];
            let note = notes[figure[n % 8]] + 12.;
            band.put(
                t,
                &pluck(note, 0.26, 0.5),
                gain,
                if n % 2 == 0 { -0.5 } else { 0.5 },
            );
        }
        n += 1;
    }

    // The alarm: two small bells that a hammer goes between, until a finger stops them.
    for ring in 0..3 {
        for i in 0..11 {
            let t = ring as f32 + i as f32 * 0.05;
            let note = if i % 2 == 0 { 86. } else { 81. };
            touch.put(
                t,
                &bell(note, 0.16),
                0.16,
                if i % 2 == 0 { -0.3 } else { 0.3 },
            );
        }
    }
    // A card that comes, one that grows, and light that spreads.
    for (i, at) in AT.iter().enumerate() {
        let side = if i % 2 == 0 { 0.4 } else { -0.4 };
        if i > 0 {
            let air = rush(0.7, 400., 2_400., 0.55, i as u32 * 31 + 9);
            touch.put(at - 0.4, &air, 0.10, side);
        }
        let (m, l) = grows(i);
        for (at, up) in [(m, 0), (l, 2)] {
            let (notes, _) = chord(at);
            touch.put(at, &pluck(notes[up] + 12., 0.4, 0.4), 0.16, side);
            touch.put(
                at + 0.03,
                &pluck(notes[up + 1] + 12., 0.4, 0.4),
                0.12,
                -side,
            );
        }
    }
    for m in &MOODS[1..] {
        let (notes, _) = chord(m.at);
        if m.light {
            touch.put(m.at - 0.6, &rush(1.2, 240., 5_200., 0.6, 5), 0.18, 0.);
            for (i, n) in notes.iter().enumerate() {
                let t = m.at + i as f32 * 0.05;
                touch.put(t, &bell(n + 12., 1.6), 0.12, -0.6 + 0.4 * i as f32);
            }
        } else {
            touch.put(m.at - 0.1, &rush(1., 4_200., 160., 0.12, 8), 0.18, 0.);
        }
    }
    // What a finger does.
    for f in &TOUCHES {
        let (notes, _) = chord(f.press);
        touch.put(f.press, &tick(notes[0]), 0.42, 0.);
        touch.put(f.press, &pluck(notes[2] + 12., 0.35, 0.8), 0.16, 0.15);
    }
    // Through the hours: drops, more of them toward the evening.
    for i in 0..22 {
        let k = i as f32 / 22.;
        let t = mix_time(HOURS.0 + 0.5, HOURS_END + 0.3, k.powf(0.8));
        let note = step(5 + (i * 7) % 9) + 12.;
        touch.put(
            t,
            &pluck(note, 0.09, 0.2),
            0.03 + 0.06 * k,
            ((i * 5) % 7) as f32 / 3.5 - 0.9,
        );
    }
    // The bolt goes home, and the answer is yes.
    touch.put(LOCKED, &kick(0.9), 0.55, 0.);
    touch.put(LOCKED, &tick(50.), 0.7, 0.);
    for (i, n) in [66., 69., 74.].into_iter().enumerate() {
        touch.put(
            LOCKED + 0.1 + i as f32 * 0.09,
            &bell(n, 0.9),
            0.15,
            i as f32 * 0.3 - 0.3,
        );
    }
    // Every half degree is a step up.
    let steps = ((WARM.1 - WARM.0) * 2.) as usize;
    for i in 1..=steps {
        let k = i as f32 / steps as f32;
        // The hand is slow, fast, slow.
        let part = (0..200).map(|n| n as f32 / 200.);
        let at = part
            .into_iter()
            .find(|x| crate::kit::motion::glide(*x) >= k - 0.03);
        let t = mix_time(DIAL.0, DIAL.1, at.unwrap_or(1.));
        touch.put(t, &pluck(step(i), 0.22, 0.7), 0.17, k - 0.5);
        touch.put(t, &tick(80.), 0.10, k - 0.5);
    }
    // The record: a needle, a little dust, and a slow tune.
    let mut dust = Noise(515);
    let crackle: Vec<f32> = (0..((goes(MUSIC) - PLAY) * RATE as f32) as usize)
        .map(|_| {
            let x = dust.next();
            if x > 0.9996 { x * 0.9 } else { x * 0.006 }
        })
        .collect();
    touch.put(PLAY + 0.1, &crackle, 0.14, 0.);
    for (at, note, long) in [
        (0.5, 74., 0.9),
        (1.25, 78., 0.5),
        (1.5, 76., 0.9),
        (2.25, 73., 0.5),
        (2.5, 74., 1.4),
        (3.5, 69., 1.2),
        (4., 71., 1.4),
    ] {
        touch.put(PLAY + at, &bell(note, long), 0.17, 0.15);
        touch.put(PLAY + at, &pluck(note - 12., long * 0.6, 0.3), 0.10, -0.15);
    }
    // The days: each is a small step, and they run up two octaves to the island.
    let mut left = DAY_COUNT;
    let mut t = DAYS.0;
    while left > 0 && t < DAYS.1 + 0.1 {
        let now = days(t);
        if now != left {
            left = now;
            let gone = (DAY_COUNT - left) as usize;
            touch.put(t, &tick(72. + gone as f32 * 0.5), 0.10, 0.2);
            if gone % 3 == 1 {
                let k = gone as f32 / DAY_COUNT as f32;
                touch.put(
                    t,
                    &pluck(step(gone / 3), 0.25, 0.6),
                    0.07 + 0.09 * k,
                    0.6 * k - 0.3,
                );
            }
        }
        t += 1. / 240.;
    }
    for (i, n) in [62., 66., 69., 74., 78.].into_iter().enumerate() {
        let t = DAYS.1 + i as f32 * 0.04;
        touch.put(t, &bell(n, 1.8), 0.13, i as f32 * 0.3 - 0.6);
    }
    touch.put(BOARD - 0.95, &rush(1.2, 200., 6_000., 0.8, 77), 0.26, 0.);
    // Everybody else comes to the board.
    for i in 0..10 {
        let t = joins(i);
        touch.put(
            t,
            &pluck(step(i + 2), 0.25, 0.8),
            0.13,
            i as f32 * 0.16 - 0.7,
        );
    }
    // The last chord stays.
    let (notes, root) = ([62., 66., 69., 74.], 38.);
    drums.put(LONG - 2.5, &kick(0.6), 0.7, 0.);
    low.put(LONG - 2.5, &bass(root, 1.2), 0.3, 0.);
    for (i, n) in notes.into_iter().enumerate() {
        touch.put(
            LONG - 2.5 + i as f32 * 0.03,
            &bell(n, 2.2),
            0.14,
            i as f32 * 0.4 - 0.6,
        );
    }

    band.duck(&beats, 0.40, 0.30);
    low.duck(&beats, 0.35, 0.16);
    let mut mix = Track::new(LONG);
    for (part, gain) in [(&band, 1.), (&low, 1.), (&drums, 1.), (&touch, 1.)] {
        mix.add(part, gain);
    }
    let mut wet = Track::new(LONG);
    wet.add(&touch, 0.6);
    wet.add(&band, 0.4);
    wet.add(&drums, 0.05);
    mix.add(&wet.room(2.1, 0.42), 0.28);
    let mut far = Track::new(LONG);
    far.add(&touch, 0.4);
    mix.add(&far.echo(0.375, 0.32), 0.18);
    mix.left = Biquad::high(28., 0.7).run(&mix.left);
    mix.right = Biquad::high(28., 0.7).run(&mix.right);
    mix.each(|_, s| warm(s, 1.15));
    let n = mix.len();
    let fade = (0.9 * RATE as f32) as usize;
    mix.each(|i, s| s * ((n - i) as f32 / fade as f32).min(1.) * (i as f32 / 96.).min(1.));
    mix.master(-14., 0.84);
    let all = mix.middle();
    Score {
        mix,
        parts: BTreeMap::from([("all", all)]),
    }
}
fn mix_time(from: f32, to: f32, k: f32) -> f32 {
    from + (to - from) * k
}
