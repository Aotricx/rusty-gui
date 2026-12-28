//! Still life in the kitchen and by the fire.
use super::*;

/// A starter jar with a band at the original level and a history of the rise.
pub type StarterRise = WorldLog<StarterSample>;
/// One reading since the starter was fed.
#[derive(Clone, Copy, Debug)]
pub struct StarterSample {
    /// Height as a percentage of the freshly fed height (100 at feeding).
    pub height: u16,
    /// Jar temperature in degrees Celsius.
    pub temperature: i16,
}

impl Subject for StarterSample {
    const NAME: &'static str = "Sourdough";
    const METRIC: &'static str = "Starter height";
    const HUE: usize = 1;
    fn amount(&self) -> f32 {
        self.height.into()
    }
    fn value(&self) -> String {
        format!("{}%", self.height)
    }
    fn detail(&self) -> String {
        format!("Jar {} °C", self.temperature)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _: f32) {
        let (cream, amber, brown, glass) = (
            tone(i, 3, 0.96),
            tone(i, 1, 0.77),
            tone(i, 1, 0.39),
            tone(i, 2, 0.88),
        );
        sky(f, i.of(2, [0.82, 0.28], 0.07), i.of(3, [0.94, 0.54], 0.07));
        f.light((-24., 35.), [78., 80.], cream, 0.55);
        f.rect([-250., 77., 500., 24.], 0., tone(i, 1, 0.57));
        for j in 0..6 {
            let y = 78. + j as f32 * 4.;
            f.line((-170., y), (160., y + 2.), 1., brown.with_alpha(0.35));
        }
        // Two ears of grain leaning towards the jar.
        for (x, sign) in [(-36., -1.), (36., 1.)] {
            for k in 0..2 {
                let tilt = sign * (0.18 + k as f32 * 0.42);
                let (a, b) = (-tilt.sin(), tilt.cos());
                let at = |h: f32| (x - a * h, 84. - b * h);
                f.line(at(0.), at(62.), 1., amber);
                for j in 0..6 {
                    for d in [-1., 1.] {
                        f.stamp(
                            "M0 0 Q-5 -6 0 -10 Q5 -6 0 0",
                            at(32. + j as f32 * 5.),
                            [tilt + d * 0.58, 0.92],
                            if d > 0. { cream } else { amber },
                        );
                    }
                }
            }
        }
        f.light((3., 91.), [43., 7.], i.night(), 0.8);
        f.rect([-27., 14., 54., 79.], 10., glass);
        f.rect([-25., 16., 50., 75.], 9., i.of(2, [0.72, 0.43], 0.055));
        let unit = 62. / self.amount().max(320.);
        let h = self.amount() * unit;
        let y = 89. - h;
        if h > 0. {
            f.rect([-23., y, 46., h], 6., amber);
            f.rect([-23., y, 46., h.min(8.)], 4., cream);
            for j in 0..54 {
                let x = (j * 17 % 39) as f32 - 19.;
                let by = 84. - (j * 31 % 57) as f32;
                if by > y + 9. {
                    let r = 0.7 + (j % 5) as f32 * 0.35;
                    f.dot(x, by, r, brown.with_alpha(0.47));
                    f.dot(x, by + 0.7, r * 0.75, cream.with_alpha(0.52));
                }
            }
        }
        f.rect([-22., 23., 3., 58.], 1.5, i.white().with_alpha(0.58));
        f.rect([19., 26., 1.5, 54.], 0.75, cream.with_alpha(0.5));
        f.rect([-28., 87. - 100. * unit, 56., 4.], 2., tone(i, 7, 0.54));
        f.fill(
            "M-29 19 L-22 6 H22 L29 19 Q23 26 14 21 Q8 26 0 22 Q-9 26 -15 21 Q-22 26 -29 19",
            cream,
        );
        for j in -3..=3 {
            let x = j as f32 * 6.;
            f.line((x, 7.), (x * 1.2, 20.), 2., amber.with_alpha(0.54));
        }
        f.rect([-26., 12., 52., 3.], 1.5, brown);
    }
}

/// A fireplace with flue temperature, flame height and session history.
pub type Hearth = WorldLog<HearthSample>;
/// A fireplace observation.
#[derive(Clone, Copy, Debug)]
pub struct HearthSample {
    /// Flue temperature in degrees Celsius.
    pub temperature: i16,
    /// Visible flame height in centimetres, zero when extinguished.
    pub flame_cm: u16,
}
impl Subject for HearthSample {
    const NAME: &'static str = "Fireplace";
    const METRIC: &'static str = "Flue heat";
    const HUE: usize = 7;
    fn amount(&self) -> f32 {
        self.temperature.into()
    }
    fn value(&self) -> String {
        format!("{} °C", self.temperature)
    }
    fn detail(&self) -> String {
        format!("Flame {} cm", self.flame_cm)
    }
    fn active(&self) -> bool {
        self.flame_cm > 0
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, phase: f32) {
        let (coal, brick, red, orange, gold) = (
            i.night(),
            tone(i, 7, 0.32),
            tone(i, 7, 0.59),
            tone(i, 1, 0.76),
            tone(i, 3, 0.94),
        );
        sky(f, coal, brick);
        for row in 0..7 {
            for col in -6..=6 {
                let x = col as f32 * 36. + (row % 2) as f32 * 18.;
                f.rect(
                    [x - 17., row as f32 * 14., 34., 12.],
                    2.,
                    brick.with_alpha(0.44),
                );
            }
        }
        let strength = (self.flame_cm as f32 / 40.).min(1.);
        f.light((0., 71.), [119., 103.], red, strength);
        f.rect([-250., 84., 500., 16.], 0., coal);
        f.light((0., 85.), [92., 12.], orange, strength);
        if self.active() {
            let flame = "M0 0 C-24 -7 -11 -30 -16 -42 Q-8 -41 -7 -30 C-2 -40 -12 -47 1 -65 C-3 -45 17 -41 9 -24 Q17 -28 17 -34 C21 -19 18 -3 0 0";
            for (x, k) in [(-22., 0.6), (22., 0.68), (0., 1.)] {
                let wave = (phase * 2. + x).sin();
                let size = k * (0.28 + strength * 0.82) * (1. + wave * 0.035);
                for (layer, color) in [(1., red), (0.83, orange), (0.56, gold), (0.32, i.white())] {
                    f.stamp(
                        flame,
                        (x, 79.),
                        [wave * 0.08 + x * 0.007, size * layer],
                        color,
                    );
                }
            }
            for j in 0..14 {
                let rise = (j as f32 * 0.37 + phase / TAU).fract();
                let x = (j * 19 % 75) as f32 - 37. + 3. * (phase + j as f32).sin();
                f.dot(x, 73. - rise * 67., 1.2 - rise, gold.with_alpha(1. - rise));
            }
        }
        for (x, y, end) in [(-38., 87., 21.), (35., 86., -24.)] {
            f.line((x, y), (end, 76.), 14., coal);
            f.line((x, y - 6.), (end, 70.), 2., brick.mix(orange, strength));
            for (r, color) in [(7., brick), (5., coal), (3., brick), (1., coal)] {
                f.dot(x, y, r, color);
            }
        }
    }
}
