use super::*;
/// Local wind and the preferred speed range for this rig.
#[derive(Debug, Clone)]
pub struct WindReport {
    /// Bearing the wind comes from, clockwise from north in degrees.
    pub from: f32,
    /// Sustained wind in knots.
    pub knots: f32,
    /// Gust speed in knots.
    pub gust: f32,
    /// Caller-selected working window in knots.
    pub range: std::ops::RangeInclusive<f32>,
}
report!(
    KiteWind,
    WindReport,
    "Wind for kites and sails with a downwind window and gust warning."
);
impl Feed for WindReport {
    const NAME: &'static str = "Wind";
    fn targets(&self) -> [f32; 4] {
        let (s, c) = if self.from.is_finite() {
            self.from.to_radians().sin_cos()
        } else {
            (0., 1.)
        };
        let max = self.range.end().max(1.);
        [s, c, part(self.knots / max), part(self.gust / max)]
    }
    fn reading(&self) -> Reading {
        let low = self.range.start();
        let high = self.range.end();
        let condition = if self.knots.max(self.gust) > *high {
            "Too strong"
        } else if self.knots < *low {
            "Too weak"
        } else {
            "In range"
        };
        let bearing = self.from.rem_euclid(360.).round() % 360.;
        Reading {
            title: format!("From {bearing}°"),
            value: format!("{} kn", self.knots),
            note: condition.into(),
            facts: [
                ("Gusts", format!("{} kn", self.gust)),
                ("Window", format!("{low}–{high} kn")),
                ("Downwind", format!("{}°", (bearing + 180.) % 360.)),
            ],
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        [s, cos, speed, gust]: [f32; 4],
        _: GlanceSize,
    ) {
        let mut f = field(c, r, 100., 100.);
        let a = s.atan2(cos);
        let at = |angle: f32, d: f32| (d * angle.sin(), 50. - d * angle.cos());
        let sea = ink.of(0, [0.5, 0.71], 0.16);
        let sail = ink.of(1, [0.62, 0.78], 0.2);
        let pale = ink.t.palette.muted;
        f.dot(0., 50., 46., sea.with_alpha(0.09));
        for i in 0..48 {
            let v = i as f32 * std::f32::consts::TAU / 48.;
            f.line(
                at(v, if i % 4 == 0 { 42. } else { 44. }),
                at(v, 46.),
                if i % 4 == 0 { 1.6 } else { 0.8 },
                pale,
            );
        }
        f.poly(&[(-3., 6.), (0., 0.), (3., 6.)], sail);
        let arc = |d| {
            (0..=32)
                .map(|i| at(a + std::f32::consts::PI + (i as f32 / 16. - 1.) * 1.45, d))
                .collect::<Vec<_>>()
        };
        let mut zone = arc(39.);
        zone.push((0., 50.));
        f.poly(&zone, sea.with_alpha(0.22));
        f.ribbon(&arc(39.), [1.3; 2], sea);
        f.ribbon(&arc(10. + gust * 27.), [1.; 2], pale);
        let kite = at(a + std::f32::consts::PI, 10. + speed * 25.);
        f.line(at(a, 37.), kite, 1.6, ink.t.palette.text);
        f.stamp("M-7 0 L0 10 L7 0 L0 -5 Z", kite, [a, 1.], sail);
        f.stamp(
            "M0 10 L7 0 L0 -5 Z",
            kite,
            [a, 1.],
            sail.mix(ink.night(), 0.3),
        );
        f.stamp(
            "M-7 -9 L0 -4 L7 -9 L0 6 Z",
            (0., 50.),
            [a, 1.],
            ink.t.palette.text,
        );
        f.dot(0., 50., 1.6, ink.t.palette.surface);
    }
}
