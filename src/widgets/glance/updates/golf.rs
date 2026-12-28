use super::*;
/// Approach distances and ball landings on a schematic hole.
#[derive(Clone, Debug)]
pub struct HoleReport {
    /// Hole number.
    pub hole: u16,
    /// Expected stroke count.
    pub par: u8,
    /// Front, centre and back of the green in yards.
    pub yards: [u16; 3],
    /// Local wind speed and direction.
    pub wind: String,
    /// Landing points from left to right and tee to green, both 0 to 1.
    pub shots: Vec<(f32, f32)>,
}
report!(
    GolfApproach,
    HoleReport,
    "An overhead fairway and the approach to the green."
);
impl Feed for HoleReport {
    const NAME: &'static str = "Golf";
    fn targets(&self) -> [f32; 4] {
        let (x, y) = self.shots.last().copied().unwrap_or((0.08, 0.));
        [part(x), part(y), 0., 0.]
    }
    fn reading(&self) -> Reading {
        let [front, middle, back] = self.yards;
        let count = self.shots.len();
        Reading {
            title: format!("Hole {} · Par {}", self.hole, self.par),
            value: format!("{middle} yd"),
            note: format!(
                "{count} shot{} · {}",
                if count == 1 { "" } else { "s" },
                self.wind
            ),
            facts: [
                ("Front", format!("{front} yd")),
                ("Middle", format!("{middle} yd")),
                ("Back", format!("{back} yd")),
            ],
        }
    }
    fn picture(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, now: [f32; 4], _: GlanceSize) {
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale / 2.;
        let grass = |k| ink.of(2, [k, k - 0.12], 0.12);
        let rough = grass(0.52);
        let sand = ink.of(3, [0.89, 0.81], 0.09);
        f.rect([-half, 0., half * 2., 100.], 0., rough);
        let x = half / 80.;
        for i in 0..43 {
            let u = (i * 37 % 161) as f32 - 80.;
            let v = (i * 47 % 101) as f32;
            if (v - 50. + u * 0.46).abs() < 26. {
                continue;
            }
            let a = u * x;
            f.dot(a + 1., v + 2., 4., ink.night().with_alpha(0.26));
            f.dot(a, v, 4., grass(0.45));
            f.dot(a - 1., v - 1., 2.8, grass(0.59));
        }
        let path = |k: f32| ((k - 0.5) * half * 1.46, 77. - 52. * k - 9. * (6. * k).sin());
        for i in 0..=32 {
            let (a, b) = path(i as f32 / 32.);
            f.dot(a, b, 18., grass(0.64));
        }
        for i in 0..=24 {
            let k = i as f32 / 24.;
            let (a, b) = path(k);
            f.dot(
                a,
                b,
                13. + 2. * (k * 11.).sin(),
                grass(if i % 2 == 0 { 0.74 } else { 0.71 }),
            );
        }
        for (a, b) in [(37., 22.), (51., 44.), (-35., 73.)] {
            f.stamp(
                "M-8 0 C-9 -6 1 -6 7 -3 Q12 4 2 3 Q-6 7 -8 0 Z",
                (a * x, b),
                [-0.48, 1.],
                sand,
            );
        }
        let (gx, gy) = path(1.);
        f.dot(gx, gy, 12., grass(0.83));
        f.dot(gx, gy, 2., ink.night());
        f.line((gx, gy), (gx, gy - 19.), 1.3, ink.white());
        f.poly(
            &[(gx, gy - 19.), (gx + 10., gy - 15.), (gx, gy - 11.)],
            ink.of(1, [0.6, 0.7], 0.23),
        );
        let ball = |u: f32, v: f32| ((part(u) - 0.5) * half * 1.74, 77. - 52. * part(v));
        let mut prev = ball(0.08, 0.);
        for &(a, b) in self.shots.iter().take(self.shots.len().saturating_sub(1)) {
            let end = ball(a, b);
            f.line(prev, end, 1.2, ink.white());
            f.dot(end.0, end.1, 2., ink.white());
            prev = end;
        }
        let end = ball(now[0], now[1]);
        f.line(prev, end, 1.2, ink.white());
        f.dot(end.0, end.1, 6., ink.night().with_alpha(0.4));
        f.dot(end.0, end.1, 3.4, ink.white());
    }
}
