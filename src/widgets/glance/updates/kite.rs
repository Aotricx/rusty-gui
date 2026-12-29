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
    const FILLS: bool = false;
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
    fn footer(&self, t: &Theme) -> f32 {
        t.spacing.s8 * 3. + t.spacing.s5
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        let Panel { ink, r, size } = panel;
        let t = ink.t;
        let p = &t.palette;
        let f = t.type_scale;
        let s = t.spacing;
        let small = size == GlanceSize::Small;
        let large = size == GlanceSize::Large;
        let status = panel.note(&a.note);
        let color = if ink.state.is_live()
            && (!self.range.contains(&self.knots) || self.gust > *self.range.end())
        {
            p.danger
        } else {
            p.text
        };
        let align = if small { 0.5 } else { 0. };
        let height = if small { s.s5 } else { s.s6 };
        line(
            c,
            t,
            row(r, 0., height),
            status,
            if small { f.copy_lg } else { f.heading },
            color,
            align,
        );
        if large {
            let half = r.width / 2.;
            for (i, (name, v)) in [("Wind", &a.value), ("Gust", &a.facts[0].1)]
                .into_iter()
                .enumerate()
            {
                let block = col(r, i as f32 * half, half);
                let status = row(block, height + s.s2, s.s8);
                let x = status.x + s.s1;
                let y = status.center().y;
                if i == 0 {
                    c.fill_circle(Point::new(x, y), s.s1, p.text);
                } else {
                    c.fill_polygon(
                        &[
                            Point::new(x - s.s1, y - s.s1),
                            Point::new(x + s.s1, y - s.s1),
                            Point::new(x, y + s.s1),
                        ],
                        ink.of(1, [0.51, 0.79], 0.16),
                    );
                }
                line(
                    c,
                    t,
                    col(status, s.s4, s.s8 + s.s1),
                    name,
                    f.label,
                    p.muted,
                    0.,
                );
                line(
                    c,
                    t,
                    col(status, s.s8 + s.s5, half - s.s8 - s.s6),
                    v,
                    f.heading,
                    p.text,
                    0.,
                );
            }
        } else {
            line(
                c,
                t,
                row(r, height, height),
                &format!("{} · Gust {}", a.value, a.facts[0].1),
                f.label,
                p.text,
                align,
            );
        }
        let y = if small {
            r.bottom() - s.s2
        } else if large {
            r.bottom() - s.s6
        } else {
            r.bottom() - s.s8
        };
        let upper = (*self.range.end() * 1.35)
            .max(self.gust * 1.08)
            .max(self.knots * 1.08)
            .max(1.);
        let x = |v: f32| r.x + s.s1 + part(v / upper) * (r.width - s.s2);
        let good = ink.of(5, [0.52, 0.78], 0.15);
        let gust = ink.of(1, [0.51, 0.79], 0.16);
        for (left, right, paint) in [
            (0., upper, p.border),
            (*self.range.start(), *self.range.end(), good),
        ] {
            c.draw_line(
                Point::new(x(left), y),
                Point::new(x(right), y),
                s.s1_5,
                paint,
            );
        }
        let u = x(self.knots);
        let v = x(self.gust);
        c.fill_circle(Point::new(u, y), s.s1_5, p.surface);
        c.fill_circle(Point::new(u, y), s.s1, p.text);
        c.fill_polygon(
            &[
                Point::new(v - s.s1, y - s.s2),
                Point::new(v + s.s1, y - s.s2),
                Point::new(v, y),
            ],
            gust,
        );
        if !small {
            line(
                c,
                t,
                if large {
                    col(row(r, 0., height), r.width * 0.58, r.width * 0.42)
                } else {
                    row(r, height * 2., s.s5)
                },
                &a.title,
                f.label,
                p.muted,
                if large { 1. } else { 0. },
            );
            line(
                c,
                t,
                row(r, y - r.y + s.s1_5, s.s5),
                &format!("Window {}", a.facts[1].1),
                f.label,
                p.muted,
                0.5,
            );
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        [sin, cos, speed, _]: [f32; 4],
        _: GlanceSize,
    ) {
        let t = ink.t;
        let s = t.spacing;
        let high = (r.height - s.s8).min(r.width - s.s8).max(s.s6);
        let mut f = field(
            c,
            Rect::new(
                r.center().x - high * 0.5,
                r.center().y - high * 0.5,
                high,
                high,
            ),
            100.,
            100.,
        );
        for (dx, dy, name) in [(0., -1., "N"), (1., 0., "E"), (0., 1., "S"), (-1., 0., "W")] {
            let d = high * 0.5 + s.s1_5;
            let place = Rect::new(
                r.center().x + dx * d - s.s2,
                r.center().y + dy * d - s.s2,
                s.s4,
                s.s4,
            );
            line(f.c, t, place, name, t.type_scale.label, t.palette.text, 0.5);
        }
        let a = sin.atan2(cos);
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
