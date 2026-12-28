use super::*;
/// A greenhouse sensor report.
#[derive(Clone, Debug)]
pub struct GreenhouseReport {
    /// Air temperature in Celsius.
    pub celsius: f32,
    /// Relative humidity in percent.
    pub humidity: u8,
    /// Soil moisture in percent.
    pub soil: u8,
    /// Illuminance in lux.
    pub lux: u32,
    /// How far the roof vents are open, in percent.
    pub vents: u8,
}
report!(
    Greenhouse,
    GreenhouseReport,
    "A glasshouse with leaves that droop as soil dries."
);
impl Feed for GreenhouseReport {
    const NAME: &'static str = "Greenhouse";
    fn targets(&self) -> [f32; 4] {
        [
            part(self.soil as f32 / 50.),
            part(self.vents as f32 / 100.),
            part(self.lux as f32 / 20000.),
            part(self.humidity as f32 / 100.),
        ]
    }
    fn reading(&self) -> Reading {
        Reading {
            title: "Greenhouse".into(),
            value: format!("{:.1}°C", self.celsius),
            note: format!("Vents {}% open", self.vents),
            facts: [
                ("Humidity", format!("{}%", self.humidity)),
                ("Soil", format!("{}%", self.soil)),
                ("Light", format!("{} lx", self.lux)),
            ],
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        [water, open, light, mist]: [f32; 4],
        _: GlanceSize,
    ) {
        let mut f = field(c, r, 146., 100.);
        let frame = ink.steel(0.6);
        let glass = ink.of(0, [0.74, 0.6], 0.09);
        let sun = ink.of(3, [0.8, 0.85], 0.16);
        let pot = ink.of(1, [0.58, 0.69], 0.15);
        f.light((32., 33.), [69., 52.], sun, 0.38 * light);
        f.dot(32., 33., 6. + light * 6., sun);
        f.fill(
            "M-66 95 L-66 33 L0 7 L66 33 L66 95 Z",
            glass.with_alpha(0.14 + mist * 0.14),
        );
        for side in [-1., 1.] {
            let x = side * 66.;
            for dx in [x / 3., x] {
                f.line((dx, 33.), (dx, 94.), 1.6, frame);
            }
            f.line((0., 7.), (x, 33.), 2., frame);
            f.line((x * 0.35, 16.), (x * 0.82, 28. - open * 31.), 3., glass);
            f.line((x * 0.82, 28.), (x * 0.82, 28. - open * 31.), 1., frame);
        }
        f.line((-66., 33.), (66., 33.), 1.5, frame);
        f.rect([-71., 93., 142., 4.], 1., frame);
        for (x, h) in [(-42., 34.), (0., 49.), (42., 30.)] {
            let stem = ink.of(2, [0.43, 0.61], 0.13);
            f.line((x, 78.), (x, 76. - h), 2., stem);
            for i in 0..6 {
                let side = if i % 2 == 0 { 1. } else { -1. };
                let y = 72. - i as f32 * h / 6.;
                let k = 1. - i as f32 * 0.07;
                let a = side * (1.2 * water - 0.48) - side * 0.26 * k;
                let leaf = ink
                    .of(2, [0.5 + 0.03 * i as f32, 0.59 + i as f32 * 0.04], 0.16)
                    .mix(sun, 0.4 * (1. - water));
                f.stamp(
                    "M0 0 Q8 -12 22 -2 Q13 9 0 0 Z",
                    (x, y),
                    [
                        if side > 0. {
                            -a
                        } else {
                            std::f32::consts::PI - a
                        },
                        k,
                    ],
                    leaf,
                );
                f.line(
                    (x, y),
                    (x + side * a.cos() * 16. * k, y - side * a.sin() * 16. * k),
                    0.7,
                    stem,
                );
            }
            f.poly(
                &[
                    (x - 13., 75.),
                    (x + 13., 75.),
                    (x + 10., 93.),
                    (x - 10., 93.),
                ],
                pot,
            );
            f.rect([x - 14., 74., 28., 5.], 1., pot.mix(ink.white(), 0.2));
            f.rect([x - 7., 81., 3., 10.], 1., ink.white().with_alpha(0.28));
        }
    }
}
