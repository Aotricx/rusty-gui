use super::*;

game!(PoolTable,"Aim the cue on a six-pocket pool table. Moves are clockwise degrees from right.",cue:XY, balls:Vec<(u8,f32,f32)>);
impl PoolTable {
    /// Cue and object ball centers are fractions from the top left of the cloth.
    pub fn new(cue: XY, balls: impl IntoIterator<Item = (u8, f32, f32)>) -> Self {
        Self {
            b: Play::new(),
            cue,
            balls: balls.into_iter().collect(),
        }
    }
    /// Replace the position after the shot.
    pub fn set_table(&mut self, cue: XY, balls: impl IntoIterator<Item = (u8, f32, f32)>) {
        self.cue = cue;
        self.balls = balls.into_iter().collect();
        self.b.refresh(360);
    }
    fn spot(&self, w: f32) -> XY {
        table_point(self.cue, w)
    }
}
fn table_point((x, y): XY, w: f32) -> XY {
    ((part(x) * 2. - 1.) * (w - 14.), 14. + 72. * part(y))
}
fn ball(f: &mut Field<'_, '_>, i: Tones<'_>, n: u8, (x, y): XY, r: f32) {
    let fill = match n {
        0 => i.white(),
        8 => i.night(),
        _ => tone(i, [3, 0, 7, 6, 1, 5, 4, 2][(n as usize - 1) % 8], 0.65),
    };
    f.dot(x + 0.7, y + 1., r, i.night().with_alpha(0.45));
    f.dot(x, y, r, fill);
    if n > 8 {
        for sign in [-1., 1.] {
            f.line(
                (x - r * 0.42, y + sign * r * 0.65),
                (x + r * 0.42, y + sign * r * 0.65),
                0.38 * r,
                i.white(),
            );
        }
    }
    if n > 0 {
        f.dot(x, y, r * 0.36, i.white());
    }
    f.dot(
        x - r * 0.37,
        y - r * 0.45,
        r * 0.21,
        i.white().with_alpha(0.8),
    );
}
impl Game for PoolTable {
    const NAME: &'static str = "Cue direction";
    const CAPTION: Caption = Caption::Below;
    fn count(&self) -> usize {
        360
    }
    fn hit(&self, (x, y): XY, w: f32) -> usize {
        let (u, v) = self.spot(w);
        ((y - v).atan2(x - u).to_degrees().round() as i32).rem_euclid(360) as usize
    }
    fn read(&self) -> String {
        format!("Aim  {}°", self.value())
    }
    fn note(&self) -> String {
        format!("{} on table", self.balls.len())
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        let radius = CornerRadii::all(i.t.radii.xxl).inner(GlanceCard::margin(i.t));
        for (d, color) in [
            (0., tone(i, 1, 0.34)),
            (2., tone(i, 1, 0.5)),
            (6., tone(i, 2, 0.28)),
            (9., tone(i, 2, 0.44)),
        ] {
            let r = f.area(-w + d, d, 2. * (w - d), 100. - 2. * d);
            f.c.fill_rounded_rect(r, radius.inner(d * f.scale), color);
        }
        for y in [7., 93.] {
            for x in [-w + 7., 0., w - 7.] {
                f.dot(x, y, 5.5, i.night());
            }
            for j in [-3, -2, -1, 1, 2, 3] {
                f.dot(
                    j as f32 * (w - 7.) / 4.,
                    if y < 50. { 3.5 } else { 96.5 },
                    0.85,
                    i.white(),
                );
            }
        }
        let a = (self.value() as f32).to_radians();
        let o = self.spot(w);
        f.c.push_clip(f.area(9. - w, 9., 2. * w - 18., 82.));
        for n in 1..=(w * 0.45) as usize {
            let (x, y) = polar(o, n as f32 * 5., a);
            if x.abs() > w - 9. || !(9.0..91.).contains(&y) {
                break;
            }
            f.dot(x, y, 0.7, i.white());
        }
        let tip = polar(o, -8., a);
        f.ribbon(&[polar(o, -2. * w, a), tip], [6., 1.8], tone(i, 3, 0.87));
        f.line(tip, polar(o, -10., a), 2., i.white());
        for &(n, x, y) in &self.balls {
            ball(f, i, n, table_point((x, y), w), 4.1);
        }
        ball(f, i, 0, o, 4.1);
        if large {
            ring(f, o, 6., 0.6, i.white());
        }
        f.c.pop_clip();
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        words(
            c,
            section(r, 0., 0.28),
            i.t,
            "On cloth",
            i.t.type_scale.label,
            0.,
        );
        let r = section(r, 0.3, 1.);
        let step = r.width / self.balls.len().max(1) as f32;
        let mut f = Field::new(c, r, r.height);
        for (j, &(n, _, _)) in self.balls.iter().enumerate() {
            let x = step * (j as f32 + 0.5) - r.width / 2.;
            ball(
                &mut f,
                i,
                n,
                (x, r.height / 2.),
                (step * 0.42).min(r.height * 0.32),
            );
        }
    }
}

const SECTORS: [usize; 20] = [
    20, 1, 18, 4, 13, 6, 10, 15, 2, 17, 3, 19, 7, 16, 8, 11, 14, 9, 12, 5,
];
game!(DartBoard,"Mark a throw. Values 0–19 are singles clockwise from 20, then doubles, triples, outer and inner bull.",left:usize,throws:Vec<usize>);
impl DartBoard {
    /// Score remaining before the throw.
    pub fn new(left: usize) -> Self {
        Self {
            b: Play::new(),
            left,
            throws: Vec::new(),
        }
    }
    /// The app's remaining score and the points of earlier throws in this visit.
    pub fn set_visit(&mut self, left: usize, throws: impl IntoIterator<Item = usize>) {
        self.left = left;
        self.throws = throws.into_iter().collect();
    }
    /// Points printed on the marked bed. No bust or checkout policy is applied.
    pub fn points(&self) -> usize {
        match self.value() {
            61 => 50,
            60 => 25,
            n => SECTORS[n % 20] * (1 + n / 20),
        }
    }
}
impl Game for DartBoard {
    const NAME: &'static str = "Dart board";
    const CAPTION: Caption = Caption::Right;
    fn count(&self) -> usize {
        62
    }
    fn hit(&self, (x, y): XY, w: f32) -> usize {
        let y = y - 50.;
        let d = x.hypot(y) / (w.min(50.) / 50.);
        let sector = (x.atan2(-y) * 20. / TAU).round() as i32;
        if d < 2. {
            61
        } else if d < 4.5 {
            60
        } else {
            sector.rem_euclid(20) as usize
                + if d >= 37. {
                    20
                } else if (22.0..25.).contains(&d) {
                    40
                } else {
                    0
                }
        }
    }
    fn read(&self) -> String {
        match self.value() {
            61 => "Bull  50".into(),
            60 => "Outer  25".into(),
            n => format!("{} × {}", 1 + n / 20, SECTORS[n % 20]),
        }
    }
    fn note(&self) -> String {
        format!("{} left", self.left)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        let k = w.min(50.) / 50.;
        let o = (0., 50.);
        f.dot(0., 50., 49. * k, i.night());
        let cream = tone(i, 3, 0.9);
        let red = tone(i, 7, 0.6);
        let green = tone(i, 5, 0.56);
        for (j, n) in SECTORS.into_iter().enumerate() {
            let a = j as f32 * TAU / 20. - PI / 2.;
            let even = j % 2 == 0;
            let base = if even { i.steel(0.08) } else { cream };
            let band = if even { red } else { green };
            for (r, color) in [(40., band), (37., base), (25., band), (22., base)] {
                f.poly(
                    &[
                        o,
                        polar(o, r * k, a - PI / 20.),
                        polar(o, r * k, a),
                        polar(o, r * k, a + PI / 20.),
                    ],
                    color,
                );
            }
            let (x, y) = polar(o, 44.5 * k, a);
            if large && f.scale * k >= 1.9 {
                text(
                    f.c,
                    i.t,
                    f.area(x - 5., y - 5., 10., 10.),
                    &n.to_string(),
                    (i.t.type_scale.label, FontWeight::SemiBold),
                    i.white(),
                    0.5,
                );
            } else {
                f.dot(x, y, if j % 5 == 0 { 1.7 } else { 0.7 }, cream);
            }
        }
        f.dot(0., 50., 4.5 * k, green);
        f.dot(0., 50., 2. * k, red);
        let v = self.value();
        let at = polar(
            o,
            [31., 38.5, 23.5, if v == 61 { 0. } else { 3.3 }][v / 20] * k,
            (v % 20) as f32 * TAU / 20. - PI / 2.,
        );
        let tail = (
            at.0 + if at.0 > 0. { -14. } else { 14. },
            at.1 + if at.1 < 30. { 17. } else { -17. },
        );
        f.line(at, tail, 2., i.night());
        f.line(at, tail, 1., i.white());
        ring(f, at, 3., 1.3, i.night());
        ring(f, at, 2.7, 0.8, i.white());
        f.stamp(
            "M0 0 L-4 -5 L-3 -10 L0 -8 L3 -10 L4 -5 Z",
            tail,
            [(tail.0 - at.0).atan2(at.1 - tail.1), 0.86],
            tone(i, 3, 0.84),
        );
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        for j in 0..3 {
            let v = self
                .throws
                .get(j)
                .map_or_else(|| "—".into(), usize::to_string);
            fact(
                c,
                section(r, j as f32 / 4., (j + 1) as f32 / 4.),
                i.t,
                &format!("Dart {}", j + 1),
                &v,
            );
        }
        fact(
            c,
            section(r, 0.75, 1.),
            i.t,
            "Marked",
            &self.points().to_string(),
        );
    }
}

game!(BowlingLane,"Line up a bowling shot on boards 1 through 39. The move is the zero-based board from the left.",pins:[bool;10]);
impl BowlingLane {
    /// Standing pins in standard pin number order, head pin first.
    pub fn new(pins: [bool; 10]) -> Self {
        let mut b = Play::new();
        b.value = 19;
        Self { b, pins }
    }
    /// Replace the leave after a roll.
    pub fn set_pins(&mut self, pins: [bool; 10]) {
        self.pins = pins;
    }
}
fn lane(w: f32, y: f32) -> f32 {
    (w - 4.) * (0.35 + 0.0065 * y)
}
impl Game for BowlingLane {
    const NAME: &'static str = "Bowling lane";
    const CAPTION: Caption = Caption::Pins;
    fn count(&self) -> usize {
        39
    }
    fn hit(&self, (x, y): XY, w: f32) -> usize {
        ((x / lane(w, y) + 1.) * 19.5) as usize
    }
    fn read(&self) -> String {
        format!("Board {}", self.value() + 1)
    }
    fn note(&self) -> String {
        format!("{} standing", self.pins.iter().filter(|v| **v).count())
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        f.rect([-w, 0., 2. * w, 100.], 0., i.of(0, [0.23; 2], 0.07));
        for side in [-1., 1.] {
            f.line(
                (side * lane(w, 0.), 0.),
                (side * lane(w, 100.), 100.),
                7.,
                i.night(),
            );
            f.line(
                (side * (lane(w, 0.) + 4.), 0.),
                (side * (lane(w, 100.) + 4.), 100.),
                1.,
                tone(i, 6, 0.78),
            );
        }
        for j in 0..13 {
            let x = 2. * j as f32 / 13. - 1.;
            let u = x + 2. / 13.;
            f.poly(
                &[
                    (lane(w, 0.) * x, 0.),
                    (lane(w, 0.) * u, 0.),
                    (lane(w, 100.) * u, 100.),
                    (lane(w, 100.) * x, 100.),
                ],
                i.of(1, [0.76 + 0.035 * (j % 3) as f32; 2], 0.105),
            );
        }
        // Reflections from the overhead light strips and the approach marks.
        for side in [-1., 1.] {
            for j in 0..3 {
                let k = side * (0.75 + 0.06 * j as f32);
                f.ribbon(
                    &[(k * lane(w, 28.), 28.), (k * lane(w, 86.), 86.)],
                    [0.4, 2.4],
                    i.white().with_alpha(0.25),
                );
            }
            for j in 1..=4 {
                f.dot(
                    side * lane(w, 64.) * j as f32 / 5.,
                    64.,
                    0.86,
                    tone(i, 1, 0.41),
                );
            }
        }
        for j in -3i32..=3 {
            let y = 39. + j.abs() as f32 * 3.;
            let x = lane(w, y) * j as f32 / 4.;
            f.poly(
                &[(x, y), (x - 1.5, y + 4.), (x, y + 3.), (x + 1.5, y + 4.)],
                tone(i, 1, 0.38),
            );
        }
        for row in (0..4).rev() {
            for col in 0..=row {
                if !self.pins[row * (row + 1) / 2 + col] {
                    continue;
                }
                let y = 35. - row as f32 * 4.;
                let x = (col as f32 - row as f32 / 2.) * lane(w, y) * 0.47;
                let k = (w / 65.).min(0.88);
                f.line((x, y), (x + 3., y + 3.), 3. * k, i.night().with_alpha(0.35));
                f.stamp("M-2 0 Q-5 -3 -2 -8 Q0 -12 -2 -15 Q-3 -20 0 -20 Q3 -20 2 -15 Q0 -12 2 -8 Q5 -3 2 0 Z",(x,y),[0.,k],i.white());
                for dy in [11., 13.] {
                    f.line(
                        (x - 1.1 * k, y - dy * k),
                        (x + 1.1 * k, y - dy * k),
                        1.2 * k,
                        tone(i, 7, 0.53),
                    );
                }
            }
        }
        let x = (self.value() as f32 - 19.) / 19.5;
        f.line(
            (x * lane(w, 36.), 36.),
            (x * lane(w, 82.), 82.),
            1.,
            i.night(),
        );
        let x = x * lane(w, 82.);
        let x = x.clamp(-(w - 12.).max(0.), (w - 12.).max(0.));
        f.dot(x + 1., 84., 11., i.night().with_alpha(0.4));
        f.dot(x, 82., 11., tone(i, 6, 0.47));
        f.dot(x - 2., 79., 7., tone(i, 6, 0.57));
        f.stamp(
            "M-9 1 Q-10 -8 -2 -9 Q-8 -6 -9 1 Z",
            (x, 82.),
            [0., 1.],
            i.white().with_alpha(0.8),
        );
        for (u, v) in [(-4., -3.), (1., -5.), (2., 1.)] {
            f.dot(x + u, 82. + v, 1.5, i.night());
        }
        if large {
            f.line((-w, 96.), (w, 96.), 1., tone(i, 1, 0.4));
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let t = i.t;
        words(c, row(r, 0., 0.1), t, "Pins", t.type_scale.label, 0.5);
        for (j, &up) in self.pins.iter().enumerate() {
            let start = 0.1 + j as f32 * 0.09;
            let band = row(r, start, start + 0.09);
            words(
                c,
                section(band, 0.08, 0.52),
                t,
                &(j + 1).to_string(),
                t.type_scale.copy,
                0.5,
            );
            let p = section(band, 0.55, 0.95).center();
            if up {
                let mut f = Field::new(c, section(band, 0.55, 0.95), 24.);
                f.fill(
                    "M-2 21 Q-5 19 -2 13 Q0 9 -2 6 Q-3 2 0 2 Q3 2 2 6 Q0 9 2 13 Q5 19 2 21 Z",
                    t.palette.text,
                );
                f.line((-1., 9.), (1., 9.), 1.5, t.palette.surface);
            } else {
                c.draw_line(
                    Point::new(p.x - t.spacing.s1, p.y),
                    Point::new(p.x + t.spacing.s1, p.y),
                    t.border_width(),
                    t.palette.muted,
                );
            }
        }
    }
}
