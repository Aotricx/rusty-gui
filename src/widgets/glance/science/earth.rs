use super::*;

instrument!(
    Orrery,
    "Wind the inner solar system forward in days. Circular orbits with compressed radii and an illustrative starting alignment."
);
impl Orrery {
    /// Elapsed whole days from the model's starting position.
    pub fn new(days: usize) -> Self {
        Self {
            bench: Bench::new(days, 0, usize::MAX),
        }
    }
    /// Ecliptic longitudes in degrees, from Mercury through Mars.
    pub fn longitudes(&self) -> [f32; 4] {
        [(88., 33.), (224.7, 132.), (365.25, 243.), (687., 20.)].map(|(period, start)| {
            ((self.value() as f64 % period * 360. / period + start) % 360.) as f32
        })
    }
}
impl Model for Orrery {
    const NAME: &'static str = "Orbital day";
    const PANEL: Panel = Panel::Orbits;
    fn gesture(&self) -> Gesture {
        Gesture::Wind(0., 50., 365.)
    }
    fn reading(&self) -> String {
        format!("Day {}", self.value())
    }
    fn caption(&self) -> String {
        "Wind the year".into()
    }
    fn spoken_detail(&self) -> String {
        let [m, v, e, r] = self.longitudes();
        format!("Mercury {m:.0}°, Venus {v:.0}°, Earth {e:.0}°, Mars {r:.0}°")
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let night = i.night();
        f.rect([-72., 0., 144., 100.], 0., night);
        for k in 0..33 {
            let x = ((k * 73 + 9) % 135) as f32 - 67.;
            let y = ((k * 41 + 3) % 93) as f32 + 3.;
            f.dot(
                x,
                y,
                if k % 7 == 0 { 0.83 } else { 0.42 },
                i.white().with_alpha(0.55),
            );
        }
        let sun = tone(i, 3, 0.94);
        for (r, alpha) in [(19., 0.06), (14., 0.1), (10., 0.22)] {
            f.dot(0., 50., r, sun.with_alpha(alpha));
        }
        f.dot(0., 50., 8., tone(i, 1, 0.8));
        f.dot(-1., 49., 6.7, sun);
        for (j, angle) in self.longitudes().into_iter().enumerate() {
            let r = 15. + 10. * j as f32;
            let a = angle.to_radians();
            ring(f, (0., 50.), r, 0.6, i.white().with_alpha(0.36));
            let (x, y) = point((0., 50.), r, a);
            let body = tone(i, [6, 3, 0, 7][j], 0.74);
            let size = [2.4, 3.8, 4.5, 3.4][j];
            f.dot(x, y, size, body);
            let (u, v) = point((x, y), size * 0.38, a + PI);
            f.dot(u, v, size * 0.6, body.mix(i.white(), 0.43));
            if j == 2 {
                f.dot(x + 1., y - 1., 1.7, tone(i, 2, 0.8));
                if large {
                    let (x, y) = point((x, y), 6.8, TAU * self.value() as f32 / 27.3);
                    f.dot(x, y, 0.94, i.white());
                }
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        for (j, a) in self.longitudes().into_iter().enumerate() {
            let slot = slice(r, j as f32 / 4., (j + 1) as f32 / 4.);
            pair(
                c,
                slot,
                ["Mercury", "Venus", "Earth", "Mars"][j],
                &format!("{a:.0}°"),
                t,
            );
            c.fill_rect(
                band(slice(slot, 0.28, 0.72), 0.44, 0.49),
                super::super::glance_color(t, [6, 3, 0, 7][j]),
            );
        }
    }
}

instrument!(
    DiveTank,
    "An underwater pressure model. Drag the submarine from the surface to 300 metres."
);
impl DiveTank {
    /// Depth in metres in a 300 m water column.
    pub fn new(depth: usize) -> Self {
        Self {
            bench: Bench::new(depth, 0, 300),
        }
    }
    fn y(&self) -> f32 {
        23. + self.value() as f32 * 0.2
    }
    /// Approximate absolute pressure in bar.
    pub fn bar(&self) -> f32 {
        1. + self.value() as f32 * 0.1
    }
}
impl Model for DiveTank {
    const NAME: &'static str = "Dive depth";
    const PANEL: Panel = Panel::Ocean;
    fn gesture(&self) -> Gesture {
        Gesture::Down(23., 83.)
    }
    fn grip(&self, p: &Plan, t: &Theme) -> Option<Rect> {
        Some(p.grip(t, 0., self.y(), 72., 30.))
    }
    fn reading(&self) -> String {
        format!("{} m", self.value())
    }
    fn caption(&self) -> String {
        format!("{:.1} bar", self.bar())
    }
    fn spoken_detail(&self) -> String {
        format!(
            "{} absolute, {} m above the seabed",
            self.caption(),
            300 - self.value()
        )
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let y = self.y();
        let sea = tone(i, 0, 0.29);
        f.rect([-72., 0., 144., 100.], 0., sea);
        let surface = tone(i, 2, 0.74);
        for k in 0..28 {
            let h = k as f32 / 28.;
            f.rect([-72., h * 91., 144., 4.], 0., surface.mix(sea, h.sqrt()));
        }
        f.fill(
            "M-70 0 H-16 L-60 72 Z M-9 0 H19 L-35 55 Z",
            i.white().with_alpha(0.1),
        );
        f.fill(
            "M-72 79 L-49 97 L-5 94 L30 97 L51 93 L72 71 V100 H-72 Z",
            i.night(),
        );
        for k in 0..=12 {
            let h = 23. + k as f32 * 5.;
            f.line(
                (51., h),
                (if k % 4 == 0 { 63. } else { 56. }, h),
                0.9,
                i.white(),
            );
        }
        f.poly(&[(49., y), (41., y - 3.), (41., y + 3.)], i.white());
        if large {
            for j in 0..5 {
                let x = -54. + j as f32 * 9.;
                let y = 57. + (j * 13 % 17) as f32;
                f.poly(&[(x - 4., y - 2.), (x + 2., y), (x - 4., y + 2.)], sea);
                f.dot(x + 1., y, 1.6, sea);
            }
        }
        for k in 0..7 {
            let x = -66. + k as f32 * 3.;
            let h = 9. + (k * 7 % 17) as f32;
            f.ribbon(
                &[(x, 96.), (x + 2., 92. - h * 0.4), (x - 1., 96. - h)],
                [2.5, 0.3],
                i.night(),
            );
        }
        f.poly(
            &[(23., y), (46., y - 7.), (46., y + 7.)],
            i.white().with_alpha(0.19),
        );
        let gold = tone(i, 3, 0.86);
        let ochre = tone(i, 1, 0.64);
        for k in 0..5 {
            ring(
                f,
                (-39. - k as f32 * 4., y - (k * k) as f32),
                1. + (k % 2) as f32,
                0.55,
                i.white(),
            );
        }
        f.poly(&[(-26., y), (-36., y - 10.), (-36., y + 10.)], ochre);
        f.rect([-9., y - 16., 15., 9.], 2., gold);
        f.line((0., y - 16.), (0., y - 20.), 2., i.night());
        f.line((0., y - 20.), (4., y - 20.), 2., i.night());
        f.rect([-30., y - 10., 62., 23.], 12., ochre);
        f.rect([-30., y - 11., 62., 19.], 10., gold);
        f.line((-20., y - 8.), (20., y - 8.), 1., i.white());
        for x in [-12., 2., 16.] {
            f.dot(x, y, 5., i.night());
            f.dot(x, y, 3.6, tone(i, 0, 0.57));
            f.dot(x - 1., y - 1., 1.4, i.white());
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        pair(
            c,
            slice(r, 0., 0.5),
            "To seabed",
            &format!("{} m", 300 - self.value()),
            t,
        );
        pair(
            c,
            slice(r, 0.5, 1.),
            "Water pressure",
            &format!("{:.1} bar", self.bar() - 1.),
            t,
        );
    }
}

instrument!(Seismograph,"A signed trace in micrometres, with a movable stylus and a magnified section around its tip.",samples:Vec<f32>,peak:f32,trace:Vec<(usize,f32,f32)>);
impl Seismograph {
    /// Equally spaced readings. Non-finite samples are gaps.
    pub fn new(values: impl IntoIterator<Item = f32>) -> Self {
        let samples: Vec<_> = values.into_iter().collect();
        let peak = samples
            .iter()
            .filter(|v| v.is_finite())
            .fold(0f32, |p, v| p.max(v.abs()));
        // Reduce the immutable overview once. Keep all data for inspection and zoom.
        let step = samples.len().div_ceil(160).max(1);
        let trace = samples
            .chunks(step)
            .enumerate()
            .map(|(j, block)| {
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for &v in block {
                    if v.is_finite() {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                (j * step, lo, hi)
            })
            .collect();
        Self {
            bench: Bench::new(0, 0, samples.len().saturating_sub(1)),
            samples,
            trace,
            peak,
        }
    }
    /// The displacement under the stylus, if recorded.
    pub fn displacement(&self) -> Option<f32> {
        self.samples
            .get(self.value())
            .copied()
            .filter(|v| v.is_finite())
    }
    fn span(&self) -> f32 {
        let plan = &self.bench.plan;
        plan.picture.width / (2. * plan.scale) - 10.
    }
    fn fraction(&self, k: usize) -> f32 {
        if self.peak == 0. {
            0.
        } else {
            self.samples[k] / self.peak
        }
    }
}
impl Model for Seismograph {
    const NAME: &'static str = "Sample";
    const PANEL: Panel = Panel::Wide;
    fn empty(&self) -> bool {
        self.samples.is_empty()
    }
    fn gesture(&self) -> Gesture {
        Gesture::Across(-self.span(), self.span())
    }
    fn reading(&self) -> String {
        self.displacement()
            .map_or_else(|| "Gap".into(), |v| format!("{v:.1} µm"))
    }
    fn caption(&self) -> String {
        format!("Sample {}", self.value() + 1)
    }
    fn spoken_detail(&self) -> String {
        format!("{}, peak {:.1} µm", self.caption(), self.peak)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _large: bool) {
        let p = i.t.palette;
        let span = self.span();
        let trace = super::super::glance_color(i.t, 7);
        f.rect(
            [-span - 8., 12., 2. * span + 16., 79.],
            3.,
            p.surface_sunken,
        );
        for j in -6..=6 {
            let x = j as f32 * span / 6.;
            f.line((x, 13.), (x, 90.), 0.5, p.border);
        }
        for j in -3..=3 {
            let y = 52. + j as f32 * 10.;
            f.line(
                (-span - 4., y),
                (span + 4., y),
                0.5,
                if j == 0 { p.muted } else { p.border },
            );
        }
        for x in [-span - 6., span + 6.] {
            f.rect([x - 2., 9., 4., 85.], 2., i.steel(0.5));
            f.line((x, 10.), (x, 92.), 0.9, i.white());
        }
        let pos = |k: usize| -span + 2. * span * k as f32 / self.bench.max.max(1) as f32;
        let mut previous = None;
        for &(k, lo, hi) in &self.trace {
            let x = pos(k);
            if lo > hi {
                previous = None;
                continue;
            }
            let y = |v: f32| {
                52. - if self.peak > 0. {
                    v / self.peak * 34.
                } else {
                    0.
                }
            };
            let a = (x, y(lo));
            let b = (x, y(hi));
            if let Some(prev) = previous {
                f.line(prev, a, 1.2, trace);
            } else {
                f.dot(x, a.1, 0.8, trace);
            }
            if lo != hi {
                f.line(a, b, 1.2, trace);
            }
            previous = Some(b);
        }
        let x = pos(self.value());
        let y = if self.displacement().is_some() {
            52. - self.fraction(self.value()) * 34.
        } else {
            52.
        };
        f.line((-span - 4., 6.), (span + 4., 6.), 3., i.steel(0.48));
        f.rect([x - 7., 1., 14., 10.], 2., p.text);
        f.line((x, 10.), (x, y), 1.5, p.text);
        if self.displacement().is_some() {
            f.dot(x, y, 3.6, p.text);
            f.dot(x, y, 2., p.surface);
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let zoom = slice(r, 0., 0.56);
        for j in 0..17 {
            if let Some(k) = (self.value() + j)
                .checked_sub(8)
                .filter(|k| *k < self.samples.len())
            {
                let h = self.fraction(k);
                if h.is_finite() {
                    let bin = slice(zoom, j as f32 / 17., (j as f32 + 0.7) / 17.);
                    let y = 0.5 - h * 0.47;
                    c.fill_rect(
                        band(bin, y.min(0.48), y.max(0.52)),
                        if j == 8 {
                            t.palette.accent
                        } else {
                            t.palette.muted
                        },
                    );
                }
            }
        }
        pair(
            c,
            slice(r, 0.56, 1.),
            "Peak",
            &format!("{:.1} µm", self.peak),
            t,
        );
    }
}
