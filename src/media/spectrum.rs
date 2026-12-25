//! What sound looks like: how loud it is now, how loud each part of it is, and a whole recording
//! at a glance.
use std::f32::consts::TAU;

/// Samples looked at together. At 48 kHz this is about a fiftieth of a second.
const WINDOW: usize = 1024;
/// The quietest and the loudest level that is told apart, in decibels below full scale.
const QUIET_DB: f32 = -56.;
const LOUD_DB: f32 = -10.;

/// Level and frequency bands of sound as it comes in, for [`Orb`](crate::Orb),
/// [`Waveform`](crate::Waveform) and your own pictures.
///
/// Push every block of samples that is recorded or played. Both numbers are between 0 and 1 and
/// follow the ear: twice as loud is a step up, not twice the number. It allocates only when it is
/// made.
///
/// ```
/// use rusty_gui::media::Spectrum;
/// let mut sound = Spectrum::new(16_000);
/// let tone: Vec<f32> = (0..1024).map(|i| (i as f32 * 0.4).sin() * 0.5).collect();
/// sound.push(&tone);
/// assert!(sound.level() > 0.5);
/// let (loudest, _) = (sound.bands().iter().enumerate())
///     .max_by(|a, b| a.1.total_cmp(b.1))
///     .unwrap();
/// assert!((8..=10).contains(&loudest)); // about 1 kHz
/// ```
#[derive(Debug, Clone)]
pub struct Spectrum {
    /// The last samples, `at` being the oldest.
    ring: Vec<f32>,
    at: usize,
    /// Sine and cosine of each step round the circle, and the soft edge of the window.
    turns: Vec<(f32, f32)>,
    edge: Vec<f32>,
    work: Vec<(f32, f32)>,
    /// First bin of each band, and one past the last.
    bins: [usize; Self::BANDS + 1],
    bands: [f32; Self::BANDS],
    level: f32,
}
impl Spectrum {
    /// The number of bands: from 80 Hz to 8 kHz, each a third higher than the one before.
    pub const BANDS: usize = 16;

    /// Listens to one channel of `rate` samples a second.
    #[must_use]
    pub fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        let mut bins = [0; Self::BANDS + 1];
        let (low, high) = (80_f32, 8_000_f32.min(rate * 0.48).max(160.));
        for (i, bin) in bins.iter_mut().enumerate() {
            let hz = low * (high / low).powf(i as f32 / Self::BANDS as f32);
            *bin = (hz * WINDOW as f32 / rate).round() as usize;
        }
        bins[0] = bins[0].max(1);
        for i in 1..bins.len() {
            bins[i] = bins[i].max(bins[i - 1] + 1).min(WINDOW / 2);
        }
        Self {
            ring: vec![0.; WINDOW],
            at: 0,
            turns: (0..WINDOW / 2)
                .map(|i| (-TAU * i as f32 / WINDOW as f32).sin_cos())
                .collect(),
            edge: (0..WINDOW)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos())
                .collect(),
            work: vec![(0., 0.); WINDOW],
            bins,
            bands: [0.; Self::BANDS],
            level: 0.,
        }
    }
    /// Takes samples of one channel, `-1.0..=1.0`.
    pub fn push(&mut self, samples: &[f32]) {
        self.take(samples.iter().copied());
    }
    /// Takes samples as a microphone gives them.
    pub fn push_i16(&mut self, samples: &[i16]) {
        self.take(samples.iter().map(|s| f32::from(*s) / 32_768.));
    }
    /// Takes the first channel of samples that alternate between `channels`.
    pub fn push_interleaved(&mut self, samples: &[f32], channels: usize) {
        self.take(samples.iter().step_by(channels.max(1)).copied());
    }
    /// Forgets everything, as if it had been silent.
    pub fn clear(&mut self) {
        self.ring.fill(0.);
        self.bands = [0.; Self::BANDS];
        self.level = 0.;
    }
    /// How loud it is now.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.level
    }
    /// How loud each band is, from the lowest to the highest.
    #[must_use]
    pub fn bands(&self) -> &[f32; Self::BANDS] {
        &self.bands
    }
    fn take(&mut self, samples: impl ExactSizeIterator<Item = f32>) {
        let count = samples.len();
        if count == 0 {
            return;
        }
        for s in samples.skip(count.saturating_sub(WINDOW)) {
            self.ring[self.at] = if s.is_finite() { s.clamp(-1., 1.) } else { 0. };
            self.at = (self.at + 1) % WINDOW;
        }
        self.look();
    }
    fn look(&mut self) {
        let bits = WINDOW.trailing_zeros();
        let mut power = 0.;
        for i in 0..WINDOW {
            let s = self.ring[(self.at + i) % WINDOW];
            power += s * s;
            let to = i.reverse_bits() >> (usize::BITS - bits);
            self.work[to] = (s * self.edge[i], 0.);
        }
        self.level = loudness((power / WINDOW as f32).sqrt());
        let mut half = 1;
        while half < WINDOW {
            let stride = WINDOW / (2 * half);
            for from in (0..WINDOW).step_by(2 * half) {
                for k in 0..half {
                    let (sin, cos) = self.turns[k * stride];
                    let (re, im) = self.work[from + k + half];
                    let turned = (re * cos - im * sin, re * sin + im * cos);
                    let (re, im) = self.work[from + k];
                    self.work[from + k] = (re + turned.0, im + turned.1);
                    self.work[from + k + half] = (re - turned.0, im - turned.1);
                }
            }
            half *= 2;
        }
        for i in 0..Self::BANDS {
            let span = &self.work[self.bins[i]..self.bins[i + 1].max(self.bins[i] + 1)];
            let sum: f32 = span.iter().map(|(re, im)| re * re + im * im).sum();
            // A sine of full scale fills two bins with a quarter of the window each.
            let loud = sum.sqrt() * 4. / WINDOW as f32 * 0.6;
            // Voices are quieter the higher they go. Lift the upper bands so that all can be seen.
            let lift = 1. + 2.2 * i as f32 / Self::BANDS as f32;
            self.bands[i] = loudness(loud * lift);
        }
    }
}

/// Loudness between 0 and 1 of an amplitude, in even steps for the ear.
fn loudness(amplitude: f32) -> f32 {
    if amplitude <= 0. {
        return 0.;
    }
    let db = 20. * amplitude.log10();
    ((db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0., 1.)
}

/// The loudest sample of each of `count` equal parts of a recording, as
/// [`SoundTrack`](crate::SoundTrack) draws it. The loudest part of all is 1, so a quiet recording
/// can be read as well.
///
/// ```
/// use rusty_gui::media::peaks;
/// assert_eq!(peaks(&[0.1, -0.5, 0.0, 0.25], 2), [1.0, 0.5]);
/// ```
#[must_use]
pub fn peaks(samples: &[f32], count: usize) -> Vec<f32> {
    let count = count.min(samples.len());
    let part = |i: usize| i * samples.len() / count.max(1);
    let mut all: Vec<f32> = (0..count)
        .map(|i| {
            let span = &samples[part(i)..part(i + 1)];
            span.iter().fold(0_f32, |m, s| m.max(s.abs()))
        })
        .collect();
    let most = all.iter().fold(0_f32, |m, v| m.max(*v));
    if most > 0. && most.is_finite() {
        for v in &mut all {
            *v /= most;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: f32, loud: f32) -> Vec<f32> {
        (0..4096)
            .map(|i| (TAU * hz * i as f32 / rate).sin() * loud)
            .collect()
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        for (hz, rate) in [(120., 16_000.), (440., 48_000.), (3_000., 44_100.)] {
            let mut s = Spectrum::new(rate as u32);
            s.push(&tone(hz, rate, 0.4));
            let bin = (hz * WINDOW as f32 / rate).round() as usize;
            let band = s.bins.iter().rposition(|b| *b <= bin).unwrap_or(0).min(15);
            let best = (0..16).max_by(|a, b| s.bands[*a].total_cmp(&s.bands[*b]));
            let best = best.unwrap_or(99);
            assert!(best.abs_diff(band) <= 1, "{hz} Hz: {best}, not {band}");
            let far = (band + 8) % 16;
            assert!(s.bands[far] < s.bands[best] * 0.5, "{hz} Hz: {:?}", s.bands);
        }
    }

    #[test]
    fn silence_and_broken_samples_are_silent() {
        let mut s = Spectrum::new(48_000);
        s.push(&[f32::NAN; 2000]);
        assert_eq!((s.level(), s.bands()), (0., &[0.; 16]));
        s.push_i16(&[20_000; 64]);
        assert!(s.level() > 0.);
        s.clear();
        assert_eq!(s.level(), 0.);
    }

    #[test]
    fn peaks_cover_short_and_empty_recordings() {
        assert!(peaks(&[], 40).is_empty());
        assert_eq!(peaks(&[0.; 4], 2), [0., 0.]);
        assert_eq!(peaks(&[0.5], 40), [1.]);
    }
}
