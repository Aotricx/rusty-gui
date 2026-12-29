use super::*;
/// Approach distances and ball landings on a schematic hole.
#[derive(Clone, Debug)]
pub struct HoleReport {
    /// Hole number.
    pub hole: u16,
    /// Expected stroke count.
    pub par: u8,
    /// Front, center and back of the green in yards.
    pub yards: [u16; 3],
    /// Local wind speed and direction.
    pub wind: String,
    /// Bearing the wind comes from, clockwise from north in degrees.
    pub wind_from: f32,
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
                ("Back", format!("{back} yd")),
                ("", String::new()),
            ],
        }
    }
    fn footer(&self, t: &Theme) -> f32 {
        t.spacing.s8 + t.spacing.s5
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        if panel.size != GlanceSize::Large {
            return panel.standard(c, a);
        }
        let Panel { ink, r, .. } = panel;
        let t = ink.t;
        let f = t.type_scale;
        let p = &t.palette;
        line(
            c,
            t,
            row(r, 0., r.height * 0.5),
            &a.title,
            f.heading,
            p.text,
            0.,
        );
        line(
            c,
            t,
            row(r, r.height * 0.5, r.height * 0.5),
            panel.note(&a.note),
            f.copy,
            p.muted,
            0.,
        );
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        now: [f32; 4],
        size: GlanceSize,
    ) {
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale / 2.;
        let large = size == GlanceSize::Large;
        let grass = |light: f32| ink.of(5, [light, light - 0.09], 0.13);
        let sand = ink.of(3, [0.91, 0.8], 0.065);
        let rough = grass(0.48);
        f.rect([-half, 0., half * 2., 100.], 0., rough);
        let x = half / 80.;
        let shadow = ink.night().with_alpha(0.29);
        let leaf = grass(0.56);
        let pine = grass(0.39);
        for i in 0..52 {
            let u = (i * 37 % 161) as f32 - 80.;
            let v = (i * 59 % 101) as f32;
            if (v - 50. + u * 0.46).abs() < 24. {
                continue;
            }
            let a = u * x;
            let radius = 2.5 + (i % 4) as f32 * 0.55;
            f.dot(a + 1.6, v + 2., radius, shadow);
            f.dot(a, v, radius, pine);
            for (dx, dy) in [(-0.5, -0.2), (0.3, -0.5), (0.2, 0.25)] {
                f.dot(a + dx * radius, v + dy * radius, radius * 0.62, leaf);
            }
            f.dot(
                a - radius * 0.36,
                v - radius * 0.54,
                radius * 0.46,
                grass(0.64),
            );
        }
        let path = |k: f32| ((k - 0.5) * half * 1.46, 77. - 52. * k - 9. * (6. * k).sin());
        let course: Vec<_> = (0..=36).map(|i| path(i as f32 / 36.)).collect();
        let fringe = grass(0.59);
        f.ribbon(&course, [33., 33.], fringe);
        for (a, b) in [path(0.), path(1.)] {
            f.dot(a, b, 16.5, fringe);
        }
        let edge = |k: f32, side: f32| {
            let (a, b) = path(k);
            let slope = (-52. - 54. * (k * 6.).cos()).atan2(half * 1.46);
            let width = side * (12. + (k * 10.).sin() * 2.);
            (a - slope.sin() * width, b + slope.cos() * width)
        };
        for i in 0..18 {
            let k = i as f32 / 18.;
            let next = (i + 1) as f32 / 18.;
            f.poly(
                &[edge(k, -1.), edge(k, 1.), edge(next, 1.), edge(next, -1.)],
                grass(if i % 2 == 0 { 0.74 } else { 0.7 }),
            );
        }
        let (tx, ty) = path(0.);
        f.dot(tx, ty, 12., grass(0.71));
        for (a, b) in [(36., 28.), (54., 43.), (-35., 73.)] {
            let bunker = "M-8 0 C-9 -6 1 -6 7 -3 Q12 4 2 3 Q-6 7 -8 0 Z";
            f.stamp(bunker, (a * x, b - 1.), [-0.48, 1.08], shadow);
            f.stamp(bunker, (a * x, b), [-0.48, 1.], sand);
        }
        let (gx, gy) = path(1.);
        f.dot(gx, gy, 13., grass(0.53));
        f.dot(gx, gy, 12., grass(0.86).mix(sand, 0.22));
        f.dot(gx, gy, 1.8, ink.night());
        f.line((gx, gy), (gx, gy - 19.), 1., ink.white());
        f.poly(
            &[(gx, gy - 19.), (gx + 9., gy - 15.), (gx, gy - 11.)],
            ink.of(7, [0.58, 0.72], 0.23),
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
        for i in (0..16).step_by(2) {
            let dash = |j| {
                let k = j as f32 / 16.;
                (end.0 + (gx - end.0) * k, end.1 + (gy - end.1) * k)
            };
            f.line(dash(i), dash(i + 1), 0.85, ink.night());
        }
        f.dot(end.0, end.1, 6., ink.night().with_alpha(0.4));
        f.dot(end.0, end.1, 3.4, ink.white());
        // Far enough down the diagonal that a very round corner leaves the arrow whole.
        let reach = 8. * f.scale + ink.t.spacing.s0_5;
        let mut down = 12. * f.scale;
        while past_corner(r, ink.t, down, reach) > down && down < r.height * 0.5 {
            down += 1.;
        }
        let down = down / f.scale;
        let wind = (-half + down.max(11.), down);
        f.dot(wind.0, wind.1, 8., ink.t.palette.surface);
        f.stamp(
            "M0 6 L-4 -5 L0 -3 L4 -5 Z",
            wind,
            [self.wind_from.to_radians(), 1.],
            ink.t.palette.text,
        );
        if large {
            let t = ink.t;
            let s = t.spacing;
            for (i, (name, yd)) in [("Back", self.yards[2]), ("Front", self.yards[0])]
                .into_iter()
                .enumerate()
            {
                let top = r.y + s.s2 + i as f32 * s.s6;
                let width = s.s8 * 3.;
                let tag = Rect::new(r.center().x - width * 0.65, top, width, s.s5);
                let pin = f.at(gx - 4., gy + (2. * i as f32 - 1.) * 10.);
                f.c.draw_line(
                    Point::new(tag.right(), tag.center().y),
                    pin,
                    t.border_width(),
                    t.palette.surface,
                );
                f.c.fill_circle(pin, s.s0_5, t.palette.surface);
                label(f.c, t, tag, &format!("{name}  {yd}"));
            }
            let mid = f.at((end.0 + gx) * 0.5, (end.1 + gy) * 0.5);
            let w = s.s8 * 3. + s.s2;
            let left = (mid.x - w * 0.5).clamp(r.x, (r.right() - w).max(r.x));
            let ball = f.at(end.0, end.1);
            let near = ball.x >= left - s.s5 && ball.x <= left + w + s.s5;
            let mut top = mid.y + s.s5;
            if near {
                top = top.max(ball.y + s.s5);
            }
            let tag = Rect::new(left, top.min(r.bottom() - s.s6 - s.s1), w, s.s6);
            f.c.draw_line(
                mid,
                Point::new(mid.x, tag.y),
                t.border_width(),
                t.palette.surface,
            );
            f.c.fill_circle(mid, s.s0_5, t.palette.surface);
            label(f.c, t, tag, &format!("Middle  {} yd", self.yards[1]));
        }
    }
}
