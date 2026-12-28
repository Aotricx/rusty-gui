use super::*;
/// Evenly spaced sea levels and the surf forecast for the same window.
#[derive(Clone, Debug)]
pub struct SurfReport {
    /// Metres above the local datum.
    pub tide_m: Vec<f32>,
    /// Fraction of the forecast window elapsed.
    pub now: f32,
    /// Significant wave height in metres.
    pub waves_m: f32,
    /// Wave period in seconds.
    pub period_s: u16,
    /// Direction and speed.
    pub wind: String,
    /// Preferred local time window.
    pub best: String,
}
report!(
    TideSurf,
    SurfReport,
    "A tide trace, current level and surf window."
);
impl SurfReport {
    fn height(&self, k: f32) -> Option<f32> {
        let at = part(k) * self.tide_m.len().saturating_sub(1) as f32;
        let i = at.floor() as usize;
        let a = *self.tide_m.get(i)?;
        let b = self.tide_m.get(i + 1).copied().unwrap_or(a);
        let level = a + (b - a) * at.fract();
        level.is_finite().then_some(level)
    }
}
impl Feed for SurfReport {
    const NAME: &'static str = "Tide and surf";
    fn targets(&self) -> [f32; 4] {
        [part(self.now), part(self.waves_m / 5.), 0., 0.]
    }
    fn reading(&self) -> Reading {
        Reading {
            title: "Surf".into(),
            value: format!("{:.1} m · {} s", self.waves_m, self.period_s),
            note: format!("Best {}", self.best),
            facts: [
                (
                    "Tide now",
                    self.height(self.now)
                        .map_or_else(|| "–".into(), |v| format!("{v:.2} m")),
                ),
                ("Wind", self.wind.clone()),
                ("Period", format!("{} s", self.period_s)),
            ],
        }
    }
    fn picture(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, now: [f32; 4], _: GlanceSize) {
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale / 2.;
        let sea = ink.of(0, [0.49, 0.66], 0.16);
        let foam = ink.of(2, [0.49, 0.84], 0.12);
        let sun = ink.of(3, [0.74, 0.84], 0.16);
        f.rect([-half, 0., half * 2., 100.], 0., sea.with_alpha(0.08));
        f.light((half * 0.55, 26.), [52., 44.], sun, 0.29);
        f.dot(half * 0.55, 26., 11., sun);
        let (lo, hi) = self
            .tide_m
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        let point = |k: f32| {
            self.height(k).map(|v| {
                (
                    (2. * k - 1.) * half * 0.9,
                    51. - (v - (lo + hi) / 2.) * 42. / (hi - lo).max(0.01),
                )
            })
        };
        let Some(mut curve) = (0..=64)
            .map(|i| point(i as f32 / 64.))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        curve.insert(0, (-half, curve[0].1));
        curve.push((half, curve[65].1));
        f.ribbon(&curve, [2.5; 2], foam);
        curve.extend([(half, 100.), (-half, 100.)]);
        f.poly(&curve, sea.with_alpha(0.32));
        for j in 0..3 {
            let mut wave: Vec<_> = (0..=42)
                .map(|i| {
                    let x = i as f32 / 21. - 1.;
                    (
                        x * half,
                        79. + j as f32 * 7. + (x * 6. + j as f32 * 2.).sin() * (2. + 8. * now[1]),
                    )
                })
                .collect();
            wave.extend([(half, 100.), (-half, 100.)]);
            f.poly(&wave, if j == 1 { foam } else { sea }.with_alpha(0.58));
        }
        if let Some((x, y)) = point(now[0]) {
            f.line((x, 7.), (x, 94.), 1., ink.t.palette.text);
            f.dot(x, y, 6., ink.t.palette.text);
            f.dot(x, y, 3.5, ink.t.palette.surface);
        }
    }
}
