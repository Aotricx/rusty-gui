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
            note: if self.vents == 0 {
                "Vents closed".into()
            } else {
                format!("Vents {}% open", self.vents)
            },
            facts: [
                ("Humidity", format!("{}%", self.humidity)),
                ("Soil", format!("{}%", self.soil)),
                ("Light", format!("{} lx", self.lux)),
            ],
        }
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        if panel.size != GlanceSize::Large {
            return panel.standard(c, a);
        }
        let Panel { r, ink, .. } = panel;
        let t = ink.t;
        let s = t.spacing;
        let w = r.width * 0.48;
        Panel {
            r: col(r, 0., w - s.s2),
            ..panel
        }
        .block(c, a);
        let meters = col(r, w, r.width - w);
        for (i, v) in [self.humidity, self.soil].into_iter().enumerate() {
            let band = row(meters, i as f32 * r.height * 0.5, s.s6);
            let (name, value) = &a.facts[i];
            line(
                c,
                t,
                col(band, 0., band.width * 0.64),
                name,
                t.type_scale.label,
                t.palette.muted,
                0.,
            );
            line(
                c,
                t,
                col(band, band.width * 0.64, band.width * 0.36),
                value,
                t.type_scale.copy,
                t.palette.text,
                1.,
            );
            let track = row(band, band.height + s.s1, s.s1);
            let radius = CornerRadii::all(s.s0_5);
            c.fill_rounded_rect(track, radius, ink.steel(0.5).with_alpha(0.2));
            c.fill_rounded_rect(
                col(track, 0., track.width * part(v as f32 / 100.)),
                radius,
                ink.of(if i == 0 { 0 } else { 5 }, [0.48, 0.72], 0.12),
            );
        }
    }
    fn around(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, size: GlanceSize) {
        if size == GlanceSize::Large {
            let t = ink.t;
            let s = t.spacing;
            let tag = Rect::new(r.right() - s.s8 * 3., r.y, s.s8 * 3., s.s6);
            line(
                c,
                t,
                tag,
                &format!("{} lx", self.lux),
                t.type_scale.label,
                t.palette.muted,
                1.,
            );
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
        let mut f = field(c, r, 152., 110.);
        f.o.y += f.scale * 7.;
        let frame = ink.steel(0.6);
        let glass = ink.of(0, [0.74, 0.6], 0.09);
        let sun = ink.of(3, [0.8, 0.85], 0.16);
        let pot = ink.of(1, [0.58, 0.69], 0.15);
        f.light((-51., 13.), [58., 45.], sun, 0.45 * light);
        if light > 0. {
            f.dot(-51., 13., 10., sun.with_alpha(light));
        }
        f.fill(
            "M-65 34 L-45 26 L-12 26 L-39 93 L-65 93 Z",
            glass.with_alpha(0.1),
        );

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
            f.poly(
                &[
                    (x * 0.35, 16.),
                    (x * 0.82, 28. - open * 27.),
                    (x * 0.82, 28.),
                ],
                ink.night().with_alpha(0.32 * open),
            );
            f.line((x * 0.35, 16.), (x * 0.82, 28. - open * 27.), 3., glass);
            f.line((x * 0.82, 28.), (x * 0.82, 28. - open * 27.), 1., frame);
        }
        f.line((-66., 33.), (66., 33.), 1.5, frame);
        f.rect([-71., 93., 142., 4.], 1., frame);
        for (x, h) in [(-42., 34.), (0., 49.), (42., 30.)] {
            let stem = ink.of(5, [0.43, 0.61], 0.13);
            f.line((x, 78.), (x, 76. - h), 2., stem);
            for i in 0..6 {
                let side = if i % 2 == 0 { 1. } else { -1. };
                let y = 72. - i as f32 * h / 6.;
                let k = 1. - i as f32 * 0.07;
                let a = side * (1.7 * water - 0.85) - side * 0.26 * k;
                let leaf = ink
                    .of(5, [0.5 + 0.03 * i as f32, 0.59 + i as f32 * 0.04], 0.16)
                    .mix(sun, 0.86 * (1. - water));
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
