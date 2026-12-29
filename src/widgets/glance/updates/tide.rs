use super::*;
/// Evenly spaced sea levels and a surf forecast on one local timeline.
#[derive(Clone, Debug)]
pub struct SurfReport {
    /// Meters above the local datum, including the start and end samples.
    pub tide_m: Vec<f32>,
    /// Local hour at the left edge, from midnight.
    pub start_hour: u8,
    /// Duration in hours.
    pub hours: u8,
    /// Fraction of the forecast window elapsed.
    pub now: f32,
    /// Significant wave height in meters.
    pub waves_m: f32,
    /// Wave period in seconds.
    pub period_s: u16,
    /// Direction and speed.
    pub wind: String,
    /// Preferred interval in hours after the start, including fractional hours.
    pub best: std::ops::Range<f32>,
}
report!(
    TideSurf,
    SurfReport,
    "A local tide timeline, wave height and surf window."
);
impl SurfReport {
    fn time(&self, h: f32) -> String {
        let minute = (self.start_hour as u32 * 60
            + (h.clamp(0., self.hours as f32) * 60.).round() as u32)
            % 1440;
        let locale = crate::locale::current();
        if minute % 60 == 0 {
            locale.hour((minute / 60) as u8)
        } else {
            locale.minutes(minute as u16)
        }
    }
    fn window(&self) -> String {
        let left = self.time(self.best.start);
        let right = self.time(self.best.end);
        let short = match (left.split_once(' '), right.split_once(' ')) {
            (Some((a, p)), Some((_, q))) if p == q => a,
            _ => &left,
        };
        format!("{short}–{right}")
    }
    // Cubic Hermite interpolation with zero slope at each turning point.
    fn height(&self, k: f32) -> Option<f32> {
        let at = part(k) * self.tide_m.len().saturating_sub(1) as f32;
        let i = at.floor() as usize;
        let a = *self.tide_m.get(i)?;
        let b = self.tide_m.get(i + 1).copied().unwrap_or(a);
        let d = b - a;
        let slope = |other: f32| {
            if other * d > 0. {
                2. * d * other / (d + other)
            } else {
                0.
            }
        };
        let m = i
            .checked_sub(1)
            .and_then(|j| self.tide_m.get(j))
            .map_or(d, |v| slope(a - v));
        let n = self.tide_m.get(i + 2).map_or(d, |v| slope(v - b));
        let u = at.fract();
        let level = a + u * (m + u * (3. * d - 2. * m - n + u * (m + n - 2. * d)));
        level.is_finite().then_some(level)
    }
    fn extremes(&self) -> Option<[(f32, f32); 2]> {
        let last = self.tide_m.len().saturating_sub(1).max(1);
        let mut points = self
            .tide_m
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(i, v)| (i as f32 / last as f32, *v));
        let first = points.next()?;
        Some(points.fold([first, first], |[lo, hi], v| {
            [
                if v.1 < lo.1 { v } else { lo },
                if v.1 > hi.1 { v } else { hi },
            ]
        }))
    }
}
impl Feed for SurfReport {
    const NAME: &'static str = "Tide and surf";
    fn interval(&self) -> Option<f32> {
        (self.waves_m > 0. && self.period_s > 0).then_some(50.)
    }
    fn targets(&self) -> [f32; 4] {
        [part(self.now), part(self.waves_m / 5.), 0., 0.]
    }
    fn reading(&self) -> Reading {
        Reading {
            title: "Surf".into(),
            value: format!("{:.1} m · {} s", self.waves_m, self.period_s),
            note: format!("Best {}", self.window()),
            facts: [
                (
                    "Tide",
                    self.height(self.now)
                        .map_or_else(|| "–".into(), |v| format!("{v:.2} m")),
                ),
                ("Wind", self.wind.clone()),
                (
                    "Trend",
                    match (self.height(self.now - 0.01), self.height(self.now + 0.01)) {
                        (Some(a), Some(b)) if a < b => "Rising",
                        (Some(a), Some(b)) if a > b => "Falling",
                        (Some(_), Some(_)) => "Level",
                        _ => "–",
                    }
                    .into(),
                ),
            ],
        }
    }
    fn details(&self) -> String {
        self.extremes().map_or_else(String::new, |[lo, hi]| {
            format!(
                "Now {}, high {:.2} m {}, low {:.2} m {}",
                self.time(part(self.now) * self.hours as f32),
                hi.1,
                self.time(hi.0 * self.hours as f32),
                lo.1,
                self.time(lo.0 * self.hours as f32)
            )
        })
    }
    fn frame(&self, r: Rect, t: &Theme, size: GlanceSize) -> Rect {
        if size != GlanceSize::Large {
            return r;
        }
        let s = t.spacing;
        let top = s.s8 + s.s3;
        row(r, top, r.height - top - s.s6)
    }
    /// High and low water above the picture, the hours below it.
    fn around(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, size: GlanceSize) {
        let Some([lo, hi]) = self.extremes().filter(|_| size == GlanceSize::Large) else {
            return;
        };
        let t = ink.t;
        let s = t.spacing;
        let p = &t.palette;
        let hours = self.hours.max(1) as f32;
        let plot = self.frame(r, t, size);
        let sea = ink.of(0, [0.5, 0.68], 0.16);
        let foam = ink.of(2, [0.46, 0.82], 0.12);
        let n = 4;
        let w = r.width / (n + 1) as f32;
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let x = (r.x + k * r.width - w * 0.5).clamp(r.x, r.right() - w);
            // The first and the last hour stand at the edges of the picture.
            let align = match i {
                0 => 0.,
                i if i == n => 1.,
                _ => 0.5,
            };
            line(
                c,
                t,
                Rect::new(x, plot.bottom(), w, s.s6),
                &self.time(k * hours),
                t.type_scale.label,
                p.muted,
                align,
            );
        }
        let ends = [("High", hi, foam), ("Low", lo, sea)];
        for (i, (name, (k, v), color)) in ends.into_iter().enumerate() {
            let w = r.width * 0.5;
            let info = Rect::new(r.x + i as f32 * w, r.y, w, plot.y - r.y);
            c.fill_circle(Point::new(info.x + s.s2, info.y + s.s2), s.s1, color);
            let details = col(info, s.s4, w - s.s4);
            line(
                c,
                t,
                row(details, 0., s.s4),
                &format!("{name} · {}", self.time(k * hours)),
                t.type_scale.label,
                p.muted,
                0.,
            );
            line(
                c,
                t,
                row(details, s.s4, s.s6),
                &format!("{v:.2} m"),
                t.type_scale.copy_lg,
                p.text,
                0.,
            );
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        now: [f32; 4],
        size: GlanceSize,
    ) {
        let t = ink.t;
        let s = t.spacing;
        let p = &t.palette;
        let large = size == GlanceSize::Large;
        let sea = ink.of(0, [0.5, 0.68], 0.16);
        let foam = ink.of(2, [0.46, 0.82], 0.12);
        let gold = ink.of(3, [0.54, 0.81], 0.13);
        let hours = self.hours.max(1) as f32;
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let x = |k: f32| (k * 2. - 1.) * half;
        f.rect([-half, 0., half * 2., 100.], 0., sea.with_alpha(0.08));
        if let Some([lo, hi]) = self.extremes() {
            let y = |v: f32| {
                if hi.1 == lo.1 {
                    45.
                } else {
                    64. - (v - lo.1) * 40. / (hi.1 - lo.1)
                }
            };
            let from = x(part(self.best.start / hours));
            let to = x(part(self.best.end / hours));
            if to > from {
                f.rect([from, 0., to - from, 100.], 0., gold.with_alpha(0.22));
            }
            let n = if large { 4 } else { 2 };
            for i in 0..=n {
                let k = i as f32 / n as f32;
                let u = x(k);
                f.line((u, 0.), (u, 100.), 0.6, p.muted.with_alpha(0.3));
            }
            if let Some(mut curve) = (0..=80)
                .map(|i| {
                    let k = i as f32 / 80.;
                    self.height(k).map(|v| (x(k), y(v)))
                })
                .collect::<Option<Vec<_>>>()
            {
                f.ribbon(&curve, [2.; 2], foam);
                curve.extend([(half, 100.), (-half, 100.)]);
                f.poly(&curve, sea.with_alpha(0.28));
            }
            if large {
                for ((k, v), color) in [(hi, foam), (lo, sea)] {
                    f.dot(x(k), y(v), 3.3, p.surface);
                    f.dot(x(k), y(v), 2.1, color);
                }
            }
            if let Some(v) = self.height(now[0]) {
                let u = x(now[0]);
                f.line((u, 0.), (u, 99.), 1., p.text);
                f.dot(u, y(v), 4.3, p.text);
                f.dot(u, y(v), 2.4, p.surface);
                if large {
                    let w = s.s8 * 2. + s.s3;
                    let pos = Rect::new(
                        (f.at(u, 0.).x - w * 0.5).clamp(r.x, r.right() - w),
                        r.y + s.s1,
                        w,
                        s.s5,
                    );
                    label(f.c, t, pos, &self.time(now[0] * hours));
                }
            }
        }
        for j in 0..3 {
            let phase =
                j as f32 * 1.8 - now[3] * std::f32::consts::TAU / self.period_s.max(1) as f32;
            let mut wave: Vec<_> = (0..=40)
                .map(|i| {
                    let k = i as f32 / 40.;
                    (
                        x(k),
                        79. + j as f32 * 7. + (k * 15. + phase).sin() * now[1] * 12.,
                    )
                })
                .collect();
            wave.extend([(half, 100.), (-half, 100.)]);
            f.poly(&wave, if j == 1 { foam } else { sea }.with_alpha(0.58));
        }
    }
}
