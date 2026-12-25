//! The sound of a film, made from nothing: voices, drums, rooms, and a meter to set the loudness.
use super::motion::{mix, unit};
use std::f32::consts::{PI, TAU};

pub const RATE: u32 = 48_000;
const R: f32 = RATE as f32;

/// Two channels of sound.
#[derive(Debug, Clone, Default)]
pub struct Track {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}
impl Track {
    pub fn new(seconds: f32) -> Self {
        let n = (seconds * R) as usize;
        Self {
            left: vec![0.; n],
            right: vec![0.; n],
        }
    }
    pub fn len(&self) -> usize {
        self.left.len()
    }
    /// Adds a sound that begins at `at` seconds. `side` is -1 for left and 1 for right.
    pub fn put(&mut self, at: f32, sound: &[f32], gain: f32, side: f32) {
        let turn = (side.clamp(-1., 1.) + 1.) * PI * 0.25;
        let (l, r) = (turn.cos() * gain * 1.414, turn.sin() * gain * 1.414);
        let from = (at * R) as isize;
        for (i, s) in sound.iter().enumerate() {
            let to = from + i as isize;
            if to >= 0 && (to as usize) < self.len() {
                self.left[to as usize] += s * l;
                self.right[to as usize] += s * r;
            }
        }
    }
    pub fn add(&mut self, other: &Self, gain: f32) {
        for (a, b) in self.left.iter_mut().zip(&other.left) {
            *a += b * gain;
        }
        for (a, b) in self.right.iter_mut().zip(&other.right) {
            *a += b * gain;
        }
    }
    pub fn each(&mut self, mut f: impl FnMut(usize, f32) -> f32) {
        for i in 0..self.len() {
            self.left[i] = f(i, self.left[i]);
            self.right[i] = f(i, self.right[i]);
        }
    }
    /// Makes room for `at` moments: the level dips by `deep` and comes back in `long` seconds.
    pub fn duck(&mut self, at: &[f32], deep: f32, long: f32) {
        let n = self.len();
        let mut gain = vec![1_f32; n];
        for a in at {
            let from = (a * R) as usize;
            for (i, g) in gain.iter_mut().enumerate().skip(from) {
                let t = (i - from) as f32 / R / long;
                if t > 1. {
                    break;
                }
                *g = g.min(1. - deep * (1. - t).powi(2));
            }
        }
        for (i, g) in gain.iter().enumerate() {
            self.left[i] *= g;
            self.right[i] *= g;
        }
    }
    /// Parts of it one after the other, with ends too short to hear.
    pub fn cut(&self, parts: &[(f32, f32)]) -> Self {
        let mut out = Self::default();
        let at = |t: f32| ((t * R).round() as usize).min(self.len());
        for (from, to) in parts {
            let (from, to) = (at(*from), at(*to));
            let soft = |i: usize| {
                let a = if from == 0 {
                    1.
                } else {
                    (i - from) as f32 / 240.
                };
                let b = if to == self.len() {
                    1.
                } else {
                    (to - i) as f32 / 240.
                };
                a.min(b).min(1.)
            };
            out.left.extend((from..to).map(|i| self.left[i] * soft(i)));
            out.right
                .extend((from..to).map(|i| self.right[i] * soft(i)));
        }
        out
    }
    pub fn middle(&self) -> Vec<f32> {
        (self.left.iter().zip(&self.right))
            .map(|(a, b)| (a + b) * 0.5)
            .collect()
    }
    /// A room around the sound: early echoes, then a dense tail of `long` seconds.
    pub fn room(&self, long: f32, dark: f32) -> Self {
        let mut out = Self::new(self.len() as f32 / R);
        let n = out.len().min(self.len());
        const LINES: [usize; 8] = [1_433, 1_601, 1_867, 2_053, 2_251, 2_399, 2_617, 2_897];
        let mut lines: Vec<Vec<f32>> = LINES.iter().map(|l| vec![0.; *l]).collect();
        let fade = LINES.map(|l| 10_f32.powf(-3. * l as f32 / R / long));
        let mut low = [0_f32; 8];
        let mut pass: Vec<Vec<f32>> = [241, 557, 389, 743].map(|l| vec![0.; l]).into();
        for i in 0..n {
            let mut feed = [self.left[i], self.right[i]];
            for (k, line) in pass.iter_mut().enumerate() {
                let at = i % line.len();
                let old = line[at];
                let v = feed[k % 2] + old * 0.62;
                line[at] = v;
                feed[k % 2] = old - v * 0.62;
            }
            let mut read = [0_f32; 8];
            for (k, line) in lines.iter().enumerate() {
                let v = line[i % line.len()];
                low[k] += (v - low[k]) * (1. - dark);
                read[k] = low[k] * fade[k];
            }
            let all = read.iter().sum::<f32>() * 0.25;
            for (k, line) in lines.iter_mut().enumerate() {
                let at = i % line.len();
                line[at] = feed[k % 2] * 0.35 + read[k] - all;
            }
            out.left[i] = read[0] + read[2] - read[4] + read[6];
            out.right[i] = read[1] - read[3] + read[5] + read[7];
        }
        out
    }
    /// Echoes from side to side.
    pub fn echo(&self, time: f32, back: f32) -> Self {
        let mut out = self.clone();
        let d = (time * R) as usize;
        out.left.fill(0.);
        out.right.fill(0.);
        let (mut a, mut b) = (0., 0.);
        for i in d..self.len() {
            let l = self.middle_at(i - d) + out.right[i - d] * back;
            let r = out.left[i - d] * back;
            a += (l - a) * 0.35;
            b += (r - b) * 0.35;
            out.left[i] = a;
            out.right[i] = b;
        }
        out
    }
    fn middle_at(&self, i: usize) -> f32 {
        (self.left[i] + self.right[i]) * 0.5
    }
    /// Loudness as broadcasters measure it (ITU-R BS.1770), in LUFS.
    pub fn loudness(&self) -> f32 {
        let weigh = |x: &[f32]| {
            let a = Biquad::new([
                1.535_124_9,
                -2.691_696_2,
                1.198_392_8,
                -1.690_659_3,
                0.732_480_8,
            ]);
            let b = Biquad::new([1., -2., 1., -1.990_047_5, 0.990_072_25]);
            b.run(&a.run(x))
        };
        let (l, r) = (weigh(&self.left), weigh(&self.right));
        let block = (0.4 * R) as usize;
        let powers: Vec<f32> = (0..self.len().saturating_sub(block))
            .step_by(block / 4)
            .map(|i| {
                let sum = |v: &[f32]| v[i..i + block].iter().map(|s| s * s).sum::<f32>();
                (sum(&l) + sum(&r)) / block as f32
            })
            .collect();
        let db = |p: f32| -0.691 + 10. * p.max(1e-12).log10();
        let mean = |gate: f32| {
            let on: Vec<f32> = powers.iter().copied().filter(|p| db(*p) > gate).collect();
            on.iter().sum::<f32>() / on.len().max(1) as f32
        };
        let first = db(mean(-70.));
        db(mean((first - 10.).max(-70.)))
    }
    /// Brings it to `target` LUFS and keeps every peak below `top`, looking a little ahead.
    pub fn master(&mut self, target: f32, top: f32) {
        for _ in 0..4 {
            let gain = 10_f32.powf((target - self.loudness()) / 20.);
            self.each(|_, s| s * gain);
            self.limit(top);
        }
    }
    fn limit(&mut self, top: f32) {
        let n = self.len();
        let ahead = (0.004 * R) as usize;
        // Between two samples the wave can be higher than both, so it looks at four places.
        let peak = |v: &[f32], i: usize| {
            let at = |k: isize| v[(i as isize + k).clamp(0, n as isize - 1) as usize];
            let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
            let mut most = b.abs();
            for t in [0.25_f32, 0.5, 0.75] {
                let q = b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)));
                most = most.max(q.abs());
            }
            most * 1.02
        };
        let need: Vec<f32> = (0..n)
            .map(|i| (top / peak(&self.left, i).max(peak(&self.right, i)).max(1e-9)).min(1.))
            .collect();
        let mut gain = 1_f32;
        let back = 1. - (-1. / (0.09 * R)).exp();
        let mut hold = std::collections::VecDeque::new();
        for i in 0..n + ahead {
            if i < n {
                while hold.back().is_some_and(|j: &usize| need[*j] >= need[i]) {
                    hold.pop_back();
                }
                hold.push_back(i);
            }
            if i < ahead {
                continue;
            }
            let now = i - ahead;
            while hold.front().is_some_and(|j| *j < now) {
                hold.pop_front();
            }
            let to = hold.front().map_or(1., |j| need[*j]);
            gain = if to < gain {
                (gain + (to - gain) * 0.035)
                    .max(to.min(gain))
                    .min(need[now].max(to))
            } else {
                gain + (to - gain) * back
            };
            let g = gain.min(need[now]);
            self.left[now] *= g;
            self.right[now] *= g;
        }
    }
    /// The file every player reads: 24 bit, two channels.
    pub fn wav(&self) -> Vec<u8> {
        let bytes = self.len() as u32 * 6;
        let mut f = Vec::with_capacity(bytes as usize + 44);
        f.extend(b"RIFF");
        f.extend((36 + bytes).to_le_bytes());
        f.extend(b"WAVEfmt ");
        f.extend(16_u32.to_le_bytes());
        f.extend([1_u16, 2].iter().flat_map(|v| v.to_le_bytes()));
        f.extend([RATE, RATE * 6].iter().flat_map(|v| v.to_le_bytes()));
        f.extend([6_u16, 24].iter().flat_map(|v| v.to_le_bytes()));
        f.extend(b"data");
        f.extend(bytes.to_le_bytes());
        for i in 0..self.len() {
            for v in [self.left[i], self.right[i]] {
                let v = (v.clamp(-1., 1.) * 8_388_607.) as i32;
                f.extend(&v.to_le_bytes()[..3]);
            }
        }
        f
    }
}

/// A filter with two poles, as in every equalizer.
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    k: [f32; 5],
    z: [f64; 2],
}
impl Biquad {
    pub fn new(k: [f32; 5]) -> Self {
        Self { k, z: [0.; 2] }
    }
    fn shape(hz: f32, q: f32) -> (f32, f32) {
        let w = TAU * hz.clamp(10., R * 0.45) / R;
        (w.cos(), w.sin() / (2. * q))
    }
    pub fn low(hz: f32, q: f32) -> Self {
        let (c, a) = Self::shape(hz, q);
        let n = 1. + a;
        let b = (1. - c) / n;
        Self::new([b * 0.5, b, b * 0.5, -2. * c / n, (1. - a) / n])
    }
    pub fn high(hz: f32, q: f32) -> Self {
        let (c, a) = Self::shape(hz, q);
        let n = 1. + a;
        let b = (1. + c) / n;
        Self::new([b * 0.5, -b, b * 0.5, -2. * c / n, (1. - a) / n])
    }
    pub fn band(hz: f32, q: f32) -> Self {
        let (c, a) = Self::shape(hz, q);
        let n = 1. + a;
        Self::new([a / n, 0., -a / n, -2. * c / n, (1. - a) / n])
    }
    pub fn step(&mut self, x: f32) -> f32 {
        let k = self.k.map(f64::from);
        let x = f64::from(x);
        let y = k[0] * x + self.z[0];
        self.z[0] = k[1] * x - k[3] * y + self.z[1];
        self.z[1] = k[2] * x - k[4] * y;
        y as f32
    }
    /// Changes the shape and keeps what is ringing.
    pub fn turn(&mut self, to: Self) {
        self.k = to.k;
    }
    pub fn run(mut self, x: &[f32]) -> Vec<f32> {
        x.iter().map(|s| self.step(*s)).collect()
    }
}

/// Noise that is the same every time.
#[derive(Debug, Clone)]
pub struct Noise(pub u32);
impl Noise {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2. - 1.
    }
}

/// Hertz of a note counted in half tones, 69 being the A at 440.
pub fn hz(note: f32) -> f32 {
    440. * 2_f32.powf((note - 69.) / 12.)
}
fn make(seconds: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(seconds * R) as usize)
        .map(|i| f(i as f32 / R))
        .collect()
}
/// Soft overdrive.
pub fn warm(x: f32, k: f32) -> f32 {
    (x * k).tanh() / k.tanh()
}

/// A round low drum. `click` is how much of the beater is heard.
pub fn kick(click: f32) -> Vec<f32> {
    let mut phase = 0.;
    let mut n = Noise(77);
    make(0.42, |t| {
        phase += TAU * (47. + 120. * (-t * 38.).exp()) / R;
        let body = phase.sin() * (-t * 9.).exp() * (t * 900.).min(1.);
        warm(body + n.next() * (-t * 420.).exp() * click, 1.5) * unit((0.42 - t) * 40.)
    })
}
/// A snap of fingers rather than a snare.
pub fn snap() -> Vec<f32> {
    let mut n = Noise(4_242);
    let mut a = Biquad::band(1_900., 1.6);
    let mut b = Biquad::high(900., 0.7);
    make(0.24, |t| {
        let more = |at: f32, k: f32| if t < at { 0. } else { (-(t - at) * k).exp() };
        let env = more(0., 260.) * 0.7 + more(0.011, 260.) * 0.6 + more(0.021, 34.);
        b.step(a.step(n.next())) * env * 2.4
    })
}
/// A closed hat, `long` seconds of it.
pub fn hat(long: f32, seed: u32) -> Vec<f32> {
    let mut n = Noise(seed);
    let mut a = Biquad::high(8_200., 0.8);
    make(long * 3., |t| {
        a.step(n.next()) * (-t / long * 3.).exp() * 0.5
    })
}
/// A plucked note of glass and wood: struck, bright, soon gone.
pub fn pluck(note: f32, long: f32, bright: f32) -> Vec<f32> {
    let f = hz(note);
    make(long * 2.5, |t| {
        let up = (t * 700.).min(1.);
        let mod_ = (TAU * f * 3.01 * t).sin() * bright * (-t / long * 5.).exp();
        let body = (TAU * f * t + mod_ * 1.6).sin() * (-t / long * 1.9).exp();
        let glass = (TAU * f * 2. * t).sin() * (-t / long * 4.).exp() * 0.25 * bright;
        up * (body + glass) * unit((long * 2.5 - t) * 20.)
    })
}
/// A bell with a slow end.
pub fn bell(note: f32, long: f32) -> Vec<f32> {
    let f = hz(note);
    make(long * 2.2, |t| {
        let part = |k: f32, a: f32, d: f32| (TAU * f * k * t).sin() * a * (-t / long * d).exp();
        let all =
            part(1., 0.6, 1.8) + part(2.003, 0.3, 3.) + part(3.98, 0.16, 5.) + part(6.77, 0.07, 9.);
        all * (t * 500.).min(1.) * unit((long * 2.2 - t) * 12.)
    })
}
/// A bass note with a rounded front.
pub fn bass(note: f32, long: f32) -> Vec<f32> {
    let f = hz(note);
    let mut low = Biquad::low(300., 0.8);
    let mut phase = 0.;
    make(long + 0.08, |t| {
        phase = (phase + f / R).fract();
        let saw = phase * 2. - 1.;
        let sub = (TAU * phase).sin();
        low.turn(Biquad::low(180. + 900. * (-t * 14.).exp(), 0.9));
        let env =
            (t * 260.).min(1.) * unit((long + 0.08 - t) * 14.) * (0.75 + 0.25 * (-t * 6.).exp());
        warm(low.step(saw * 0.5) + sub * 0.7, 1.4) * env
    })
}
/// A wide soft chord. It opens from dark to `bright` hertz.
pub fn pad(notes: &[f32], long: f32, dark: f32, bright: f32, seed: u32) -> (Vec<f32>, Vec<f32>) {
    let mut n = Noise(seed | 1);
    let mut side = |shift: f32| {
        let mut voices: Vec<(f32, f32)> = (notes.iter())
            .flat_map(|m| [-0.07, 0.0, 0.08].map(|d| hz(m + d + shift)))
            .map(|f| (n.next().abs(), f))
            .collect();
        let share = 1. / (voices.len() as f32).sqrt();
        let (mut a, mut b) = (Biquad::low(dark, 0.6), Biquad::low(dark, 0.7));
        let mut i = 0_usize;
        make(long, |t| {
            if i % 32 == 0 {
                let open = mix(dark, bright, unit(t / long));
                a.turn(Biquad::low(open, 0.6));
                b.turn(Biquad::low(open, 0.7));
            }
            i += 1;
            let mut sum = 0.;
            for (p, f) in &mut voices {
                *p = (*p + *f / R).fract();
                sum += *p * 2. - 1.;
            }
            b.step(a.step(sum * share)) * (t * 3.5).min(1.) * unit((long - t) * 3.)
        })
    };
    (side(0.02), side(-0.03))
}
/// Air that rushes past: `from` and `to` in hertz, loudest at `top` of its way.
pub fn rush(long: f32, from: f32, to: f32, top: f32, seed: u32) -> Vec<f32> {
    let mut n = Noise(seed | 1);
    let mut a = Biquad::band(from, 1.1);
    let mut b = Biquad::band(from, 1.1);
    let mut i = 0_usize;
    make(long, |t| {
        let k = t / long;
        if i % 16 == 0 {
            let f = from * (to / from).powf(k);
            a.turn(Biquad::band(f, 1.1));
            b.turn(Biquad::band(f * 1.4, 0.9));
        }
        i += 1;
        let env = if k < top {
            (k / top).powi(3)
        } else {
            (1. - (k - top) / (1. - top)).powi(2)
        };
        let x = n.next();
        (a.step(x) + b.step(x) * 0.6) * env * 1.6
    })
}
/// The small dry sound of something that is pressed.
pub fn tick(note: f32) -> Vec<f32> {
    let mut n = Noise(991);
    let f = hz(note);
    let mut a = Biquad::band(2_600., 1.2);
    make(0.06, |t| {
        (TAU * f * t).sin() * (-t * 95.).exp() * 0.7 + a.step(n.next()) * (-t * 320.).exp() * 0.9
    })
}

/// A vowel, by the places at which a throat rings. Between two of them it glides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vowel {
    Ah,
    Eh,
    Ih,
    Ee,
    Oh,
    Oo,
    Uh,
    Er,
    /// Closed lips.
    Mm,
}
impl Vowel {
    fn rings(self) -> [f32; 4] {
        match self {
            Self::Ah => [800., 1_250., 2_800., 3_800.],
            Self::Eh => [580., 1_900., 2_650., 3_800.],
            Self::Ih => [420., 2_100., 2_800., 3_800.],
            Self::Ee => [300., 2_500., 3_200., 4_000.],
            Self::Oh => [500., 900., 2_600., 3_500.],
            Self::Oo => [330., 800., 2_400., 3_400.],
            Self::Uh => [620., 1_250., 2_600., 3_600.],
            Self::Er => [480., 1_400., 1_750., 3_400.],
            Self::Mm => [260., 1_050., 2_200., 3_300.],
        }
    }
    fn loud(self) -> f32 {
        if self == Self::Mm { 0.35 } else { 1. }
    }
}
/// How a syllable begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Front {
    None,
    /// Breath, as in "hi".
    Breath,
    /// A hiss, as in "speak".
    Hiss,
    /// Lips or tongue that open: "t", "k", "b".
    Pop,
    /// A softer hiss, as in "friends" or "think".
    Soft,
}
/// One syllable of a voice.
#[derive(Debug, Clone, Copy)]
pub struct Syllable {
    pub at: f32,
    pub long: f32,
    pub note: f32,
    pub front: Front,
    pub from: Vowel,
    pub to: Vowel,
}

/// Somebody who sings syllables: a buzz as vocal cords make it, shaped by vowels.
pub fn sing(syllables: &[Syllable], seconds: f32) -> Vec<f32> {
    let n = (seconds * R) as usize;
    let mut out = vec![0_f32; n];
    let mut noise = Noise(31_337);
    let mut rings = [Biquad::band(500., 6.); 4];
    let mut hiss = Biquad::high(5_200., 0.8);
    let mut soft = Biquad::band(3_300., 0.8);
    let mut smooth = Biquad::low(6_800., 0.7);
    let (mut phase, mut pitch, mut loud, mut air) = (0_f32, 60_f32, 0_f32, 0_f32);
    let mut shape = Vowel::Mm.rings();
    let mut at = 0;
    for (i, out) in out.iter_mut().enumerate() {
        let t = i as f32 / R;
        while at + 1 < syllables.len() && syllables[at + 1].at <= t {
            at += 1;
        }
        let Some(s) = syllables.get(at) else { break };
        let own = t - s.at;
        let on = own >= 0. && own < s.long;
        let k = unit(own / s.long);
        // The front of a syllable takes its time before the cords sound.
        let wait = match s.front {
            Front::None => 0.,
            Front::Breath => 0.03,
            Front::Hiss => 0.075,
            Front::Soft => 0.045,
            Front::Pop => 0.022,
        };
        let voiced = on && own > wait;
        let goal = if voiced {
            let tail = unit((s.long - own) / 0.09);
            mix(s.from.loud(), s.to.loud(), unit(k * 1.6 - 0.4)) * tail * (0.82 + 0.18 * (1. - k))
        } else {
            0.
        };
        loud += (goal - loud) * if goal > loud { 0.0026 } else { 0.0016 };
        let blow = if on && own < wait + 0.02 {
            match s.front {
                Front::None => 0.,
                Front::Breath => 0.22,
                Front::Hiss => 0.5,
                Front::Soft => 0.3,
                Front::Pop => 0.6 * (-own * 160.).exp(),
            }
        } else {
            0.
        };
        air += (blow - air) * 0.008;
        // A voice slides into its note from below and trembles once it holds it.
        let shake = (TAU * 5.4 * t).sin() * 0.16 * unit((own - 0.18) * 5.);
        let to = s.note - 1.1 * (-own.max(0.) * 28.).exp() + shake;
        pitch += (to - pitch) * 0.0035;
        let f = hz(pitch);
        phase = (phase + f / R).fract();
        // A rounded saw: strong low parts, and enough high ones to hear the vowel.
        let open = 0.58;
        let cord = if phase < open {
            let x = phase / open;
            3. * x * x - 2. * x * x * x
        } else {
            1. - (phase - open) / (1. - open) * 1.2
        };
        let buzz = (cord - 0.5) * loud + noise.next() * 0.012 * loud;
        if i % 24 == 0 {
            let (a, b) = (s.from.rings(), s.to.rings());
            let way = unit((k - 0.25) / 0.5);
            for r in 0..4 {
                let goal = mix(a[r], b[r], way * way * (3. - 2. * way));
                shape[r] += (goal - shape[r]) * 0.045;
                rings[r].turn(Biquad::band(shape[r], [5., 9., 11., 12.][r]));
            }
        }
        let gains = [1., 0.72, 0.40, 0.22];
        let throat: f32 = (rings.iter_mut().zip(gains))
            .map(|(r, g)| r.step(buzz) * g)
            .sum();
        let blown = match s.front {
            Front::Hiss => hiss.step(noise.next()),
            _ => soft.step(noise.next()),
        } * air;
        *out = smooth.step(throat * 2.6 + buzz * 0.10 + blown * 0.4);
    }
    out
}
