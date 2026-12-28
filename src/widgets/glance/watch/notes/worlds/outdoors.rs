//! Four habitats. The foreground is drawn in hundredths of the picture height.
use super::*;

/// A clutch, from eggs to hatchlings.
pub type NestBox = WorldLog<NestCheck>;
/// Occupants seen at one inspection.
#[derive(Clone, Copy, Debug)]
pub struct NestCheck {
    /// Unhatched eggs.
    pub eggs: u16,
    /// Chicks present.
    pub chicks: u16,
}
impl Subject for NestCheck {
    const NAME: &'static str = "Nest box";
    const METRIC: &'static str = "Chicks";
    const HUE: usize = 2;
    fn amount(&self) -> f32 {
        self.chicks.into()
    }
    fn value(&self) -> String {
        self.chicks.to_string()
    }
    fn detail(&self) -> String {
        format!(
            "{} {}",
            self.eggs,
            if self.eggs == 1 { "egg" } else { "eggs" }
        )
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _: f32) {
        let (wood, straw, moss) = (tone(i, 1, 0.36), tone(i, 3, 0.84), tone(i, 5, 0.41));
        sky(f, i.of(2, [0.84, 0.47], 0.09), straw);
        f.light((-27., 22.), [80., 70.], i.white(), 0.65);
        for d in [-1., 1.] {
            for j in 0..6 {
                let x = d * (34. + j as f32 * 14.);
                let y = 24. + (j * 29 % 48) as f32;
                f.dot(x, y, 18., moss.with_alpha(0.27));
                f.stamp(
                    "M0 0 Q-29 -9 0 -48 Q25 -16 0 0",
                    (x, 94.),
                    [d * 0.54, 1.25],
                    moss,
                );
                f.line((x, 94.), (x + 22. * d, 58.), 1., straw.with_alpha(0.6));
            }
        }
        f.fill("M-110 100 L-80 74 Q-25 84 0 79 T110 68 L120 100", wood);
        f.fill("M-45 60 Q0 35 45 60 Q37 99 0 96 Q-37 98 -45 60", wood);
        let count = self.chicks.min(5);
        for j in 0..count {
            let k = j as f32 - (count as f32 - 1.) / 2.;
            let x = k * 18.;
            let y = 33. + k.abs() * 7.;
            let blue = tone(i, 0, 0.49 + j as f32 * 0.04);
            f.line((x * 0.78, 64.), (x, y), 21., blue);
            f.dot(x, y, 12., blue);
            f.dot(x, y + 9., 9., straw);
            for d in [-1., 1.] {
                f.dot(x + d * 6., y, 4., i.white());
                f.dot(x + d * 6., y, 2.6, i.night());
                f.dot(x + d * 6. - 0.7, y - 0.9, 0.86, i.white());
            }
            f.poly(
                &[
                    (x - 6., y + 4.),
                    (x, y + 1.),
                    (x + 6., y + 4.),
                    (x, y + 12.),
                ],
                tone(i, 1, 0.76),
            );
            f.poly(&[(x - 4., y + 4.), (x + 4., y + 4.), (x, y + 8.)], wood);
        }
        let egg = tone(i, 2, 0.89);
        for j in 0..self.eggs.min(6) {
            let x = if self.chicks > 0 {
                (if j % 2 == 0 { -1. } else { 1. }) * (28. - (j / 2) as f32 * 12.)
            } else {
                (j as f32 - (self.eggs.min(6) as f32 - 1.) * 0.5) * 12.
            };
            f.stamp(
                "M0 0 C-16 0 -6 -26 0 -26 C8 -26 15 0 0 0",
                (x, 72.),
                [x * 0.009, 0.91],
                egg,
            );
            for k in 0..4 {
                f.dot(
                    x * 1.13 + (k * 5 % 8) as f32 - 3.,
                    55. + k as f32 * 3.,
                    0.95,
                    moss,
                );
            }
        }
        f.fill(
            "M-46 59 Q0 81 46 59 Q30 99 0 94 Q-34 95 -46 59",
            tone(i, 1, 0.56),
        );
        for j in 0..34 {
            let x = (j * 23 % 68) as f32 - 34.;
            let y = 73. - x * x / 130. + (j * 7 % 16) as f32;
            f.line(
                (x - 8., y + x / 6.),
                (x + 8., y - x / 6. - 3.),
                1.7,
                if j % 3 == 0 { wood } else { straw },
            );
        }
    }
}

/// A dusk survey of flashes counted in one minute.
pub type Fireflies = WorldLog<FlashCount>;
/// Observations during one minute of a survey.
#[derive(Clone, Copy, Debug)]
pub struct FlashCount {
    /// Number of flashes, not the number of insects.
    pub flashes: u16,
    /// Air temperature in degrees Celsius.
    pub temperature: i16,
}
impl Subject for FlashCount {
    const NAME: &'static str = "Fireflies";
    const METRIC: &'static str = "Flashes / min";
    const HUE: usize = 5;
    fn amount(&self) -> f32 {
        self.flashes.into()
    }
    fn value(&self) -> String {
        self.flashes.to_string()
    }
    fn detail(&self) -> String {
        format!("Air {} °C", self.temperature)
    }
    fn active(&self) -> bool {
        self.flashes > 0
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, phase: f32) {
        let (reed, pond, lemon) = (tone(i, 2, 0.23), tone(i, 2, 0.52), tone(i, 3, 0.97));
        sky(f, i.of(6, [0.39, 0.26], 0.10), tone(i, 4, 0.8));
        f.dot(-24., 20., 9., lemon);
        f.light((-24., 20.), [39., 39.], lemon, 0.42);
        for j in -24i32..=24 {
            let x = j as f32 * 6.;
            let h = 8. + (j * 47).rem_euclid(21) as f32;
            f.poly(&[(x - 10., 58.), (x, 58. - h), (x + 9., 58.)], reed);
        }
        f.rect([-250., 57., 500., 44.], 0., pond);
        f.light((-23., 62.), [27., 36.], lemon, 0.6);
        for j in 0..36 {
            let x = (j * 73 % 192) as f32 - 96.;
            let y = 59. + (j * 17 % 38) as f32;
            f.line((x, y), (x + 12., y), 1.1, lemon.with_alpha(0.28));
        }
        for d in [-1., 1.] {
            for j in 0..36 {
                let x = d * (j as f32 * 3. + 7.);
                let y = ((j * 23 % 59) as f32 + 14.) * (x.abs() / 55.).clamp(0.25, 1.);
                f.ribbon(
                    &[(x, 103.), (x + d, 100. - y * 0.5), (x - 4. * d, 100. - y)],
                    [6., 0.],
                    reed,
                );
                if j % 5 == 2 {
                    f.line((x - d, 106. - y), (x - 5. * d, 92. - y), 3., reed);
                }
            }
        }
        for j in 0..self.flashes.min(48) {
            // Space the points around the pond in a golden-angle spiral.
            let (sin, cos) = (j as f32 * 2.399_963).sin_cos();
            let radius = ((j as f32 + 0.5) / f32::from(self.flashes.min(48))).sqrt();
            let x = cos * radius * 46.;
            let y = 59. + sin * radius * 28.;
            let glow = 0.72 + 0.25 * (phase + j as f32 * 2.4).sin();
            f.light((x, y), [8., 8.], lemon, glow);
            f.dot(x, y, 2. * glow, lemon);
        }
    }
}

/// Plume above the vent and tremors in the past hour.
pub type Volcano = WorldLog<PlumeCheck>;
/// A volcano observation.
#[derive(Clone, Copy, Debug)]
pub struct PlumeCheck {
    /// Height of the plume above the vent in metres.
    pub metres: u16,
    /// Recorded tremors in the preceding hour.
    pub tremors: u16,
}
impl Subject for PlumeCheck {
    const NAME: &'static str = "Volcano";
    const METRIC: &'static str = "Plume";
    const HUE: usize = 6;
    fn amount(&self) -> f32 {
        self.metres.into()
    }
    fn value(&self) -> String {
        format!("{} m", self.metres)
    }
    fn detail(&self) -> String {
        format!("{} tremors / h", self.tremors)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _: f32) {
        let (rock, dusk, ridge, sun) = (
            tone(i, 6, 0.26),
            tone(i, 4, 0.52),
            tone(i, 6, 0.41),
            tone(i, 1, 0.91),
        );
        sky(f, i.of(4, [0.72, 0.43], 0.15), tone(i, 1, 0.86));
        f.dot(-29., 29., 15., sun);
        f.light((-26., 34.), [60., 60.], sun, 0.61);
        for j in -5..=5 {
            let x = j as f32 * 28.;
            let y = 52. + (j as f32 * 5.).sin() * 12.;
            f.poly(&[(x - 39., 85.), (x, y), (x + 49., 85.)], dusk);
        }
        if self.metres > 0 {
            let k = self.amount() / (self.amount() + 280.);
            for j in 0..22 {
                let u = j as f32 / 21.;
                let x = 32. * u * u * k + 2. * (u * 14.).sin();
                let y = 49. - 36. * k * (1. - (1. - u).powi(3));
                let r = (3. + u * 9. + (j as f32 * 2.).sin() * 2.) * k;
                f.dot(x, y, r, ridge);
                f.dot(x - r * 0.42, y - r * 0.28, r * 0.79, dusk.mix(sun, 0.4));
            }
        }
        f.fill(
            "M-128 98 L-42 70 L-11 45 H10 L31 64 L100 94 L130 110 H-140",
            rock,
        );
        f.fill("M-90 91 L-42 70 L-11 45 H-2 L-28 79 L-20 62 L-48 82", ridge);
        f.fill("M-75 81 L-41 69 L-11 45 H-6 L-31 66 L-25 56", dusk);
        f.fill("M3 47 L21 78 L18 65 L51 83 L23 61 L10 46", ridge);
        f.line((-10., 45.), (9., 45.), 2., sun);
        f.fill(
            "M-190 62 L-47 82 L-23 78 L6 95 L49 76 L71 80 L186 55 V110 H-190",
            i.night(),
        );
    }
}

/// A butterfly house during emergence.
pub type ButterflyHouse = WorldLog<ButterflyCount>;
/// A count in one enclosure.
#[derive(Clone, Copy, Debug)]
pub struct ButterflyCount {
    /// Butterflies that have emerged.
    pub adults: u16,
    /// Remaining pupae.
    pub pupae: u16,
}
impl Subject for ButterflyCount {
    const NAME: &'static str = "Butterfly house";
    const METRIC: &'static str = "Emerged";
    const HUE: usize = 4;
    fn amount(&self) -> f32 {
        self.adults.into()
    }
    fn value(&self) -> String {
        self.adults.to_string()
    }
    fn detail(&self) -> String {
        format!(
            "{} {}",
            self.pupae,
            if self.pupae == 1 { "pupa" } else { "pupae" }
        )
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _: f32) {
        let (leaf, vein, gold) = (tone(i, 2, 0.36), tone(i, 5, 0.67), tone(i, 3, 0.87));
        sky(f, i.of(5, [0.81, 0.35], 0.12), leaf);
        f.light((18., 30.), [88., 84.], gold, 0.7);
        for j in -8..=8 {
            let x = j as f32 * 17.;
            let angle = (x * 0.23).sin();
            f.stamp(
                "M0 0 Q-32 -30 0 -65 Q28 -34 0 0",
                (x, 118.),
                [angle, 1.],
                leaf,
            );
            f.line(
                (x, 118.),
                (x + 56. * angle.sin(), 118. - 56. * angle.cos()),
                1.,
                vein,
            );
        }
        f.line((-139., 0.), (130., 14.), 3., leaf);
        for j in 0..self.pupae.min(8) {
            let x = -34. + j as f32 * 10.;
            let y = 7. + x * 0.05;
            f.stamp(
                "M0 0 C-4 6 -7 16 0 19 C8 19 4 7 0 0",
                (x, y),
                [0., 1.],
                leaf,
            );
            f.dot(x, y + 13., 3., vein);
            f.line((x - 3., y + 10.), (x + 3., y + 10.), 1.3, gold);
        }
        if self.adults == 0 {
            return;
        }
        let dark = i.night();
        let orange = tone(i, 1, 0.74);
        for d in [-1., 1.] {
            let wing = |f: &mut Field<'_, '_>, path: &str, color: Color| {
                for part in
                    crate::widgets::glance::home_parts::shape(path, |x, y| f.at(d * x, y), f.scale)
                {
                    f.c.fill_polygon(&part, color);
                }
            };
            wing(f, "M0 56 C45 2 52 28 31 59 C46 78 12 98 0 62", dark);
            wing(
                f,
                "M3 56 Q45 8 30 53 L19 58 Z M4 60 Q40 52 26 73 Q10 86 4 60",
                orange,
            );
            wing(f, "M5 58 L32 37 L16 55 Z M7 61 L29 60 L16 68 Z", gold);
            for (x, y) in [(35., 36.), (34., 47.), (29., 69.), (19., 78.)] {
                f.ribbon(
                    &[(5. * d, 59.), (x * 0.57 * d, (y + 59.) * 0.5), (x * d, y)],
                    [1.5, 0.5],
                    dark,
                );
            }
            for (x, y) in [
                (37., 32.),
                (36., 39.),
                (34., 46.),
                (32., 52.),
                (31., 66.),
                (29., 73.),
                (24., 78.),
                (18., 80.),
            ] {
                f.dot(x * d, y, 1.25, i.white());
            }
            f.line((2. * d, 49.), (8. * d, 39.), 1., dark);
            f.dot(8. * d, 39., 1.5, dark);
        }
        f.line((0., 50.), (0., 69.), 5., dark);
        f.dot(0., 49., 3.3, dark);
    }
}
