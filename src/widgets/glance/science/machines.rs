use super::*;

instrument!(
    FourStroke,
    "Four-stroke engine cutaway. Turn the flywheel through two revolutions (0–720 crank degrees)."
);
impl FourStroke {
    /// Initial crank angle from the start of intake.
    pub fn new(degrees: usize) -> Self {
        Self {
            bench: Bench::new(degrees, 0, 720),
        }
    }
    fn stroke(&self) -> usize {
        (self.value() / 180) % 4
    }
    fn crank(&self) -> ((f32, f32), f32) {
        let a = (self.value() as f32).to_radians() - PI / 2.;
        let pin = point((0., 76.), 15., a);
        // The connecting rod stays the same length at mid-stroke.
        (pin, pin.1 - (35. * 35. - pin.0 * pin.0).sqrt())
    }
}
const STROKES: [&str; 4] = ["Intake", "Compress", "Power", "Exhaust"];
impl Model for FourStroke {
    const NAME: &'static str = "Crank angle";
    const PANEL: Panel = Panel::Cylinder;
    fn gesture(&self) -> Gesture {
        Gesture::Wind(0., 76., 360.)
    }
    fn reading(&self) -> String {
        format!("{}°", self.value())
    }
    fn caption(&self) -> String {
        STROKES[self.stroke()].into()
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let (pin, y) = self.crank();
        let dark = i.night();
        let steel = i.t.palette.muted;
        let shine = i.white();
        let phase = self.stroke();
        let gas = tone(i, [0, 6, 1, 7][phase], 0.71);
        // Keep the bore round and shorten just the two pipes on a narrow engine.
        let port = if large {
            (self.bench.plan.picture.width / (2. * f.scale) - 5.).clamp(33., 40.)
        } else {
            42.
        };
        // Ports, fins and cylinder liner.
        for sign in [-1., 1.] {
            let x = sign * 12.;
            f.line((x, 19.), (x * 2., 9.), 9., steel);
            f.line((x, 19.), (x * 2., 9.), 5., dark);
            f.line((x * 2., 9.), (sign * port, 9.), 9., steel);
            f.line((x * 2., 9.), (sign * port, 9.), 5., dark);
            let open = phase == if sign < 0. { 0 } else { 3 };
            let lift = if open { 3. } else { 0. };
            if open {
                f.line((sign * port, 9.), (x * 2., 9.), 3., gas);
                f.line((x * 2., 9.), (x, 19.), 3., gas);
            }
            f.line((x, 3. + lift), (x, 17. + lift), 2., i.t.palette.text);
            f.line((x - 4., 17. + lift), (x + 4., 17. + lift), 2., shine);
            f.line((sign * 20., 16.), (sign * 20., 59.), 5., steel);
            for k in 0..8 {
                let h = 23. + 4. * k as f32;
                f.line((sign * 20., h), (sign * 27., h), 2., steel);
            }
        }
        f.rect([-17.5, 18., 35., y - 23.], 0., gas.with_alpha(0.74));
        if phase == 2 {
            for k in -2..=2 {
                let x = k as f32 * 6.;
                f.poly(
                    &[
                        (x - 5., y - 5.),
                        (x, 19. + (y - 24.) * x.abs() / 19.),
                        (x + 5., y - 5.),
                    ],
                    tone(i, 3, 0.88),
                );
            }
        }
        f.rect([-3., 7., 6., 11.], 1., steel);
        f.rect([-1., 15., 2., 5.], 0., shine);
        f.dot(0., 76., 22., dark);
        for k in 0..24 {
            let a = TAU * k as f32 / 24.;
            f.line(
                point((0., 76.), 20., a),
                point((0., 76.), 22., a),
                1.,
                shine,
            );
        }
        ring(f, (0., 76.), 22., 3., steel);
        for k in 0..6 {
            let a = self.value() as f32 * PI / 180. + TAU * k as f32 / 6.;
            f.line((0., 76.), point((0., 76.), 18., a), 4., i.steel(0.3));
        }
        f.line((0., 76.), pin, 10., gas);
        f.dot(0., 76., 4., shine);
        f.line(pin, (0., y), 7., steel);
        f.line(pin, (0., y), 3., i.steel(0.85));
        f.dot(pin.0, pin.1, 5., gas);
        f.dot(pin.0, pin.1, 2., dark);
        f.rect([-17., y - 6., 34., 13.], 2., i.steel(0.9));
        for h in [-4., -2.] {
            f.rect([-17., y + h, 34., 1.], 0., dark);
        }
        f.dot(0., y + 2., 3., dark);
        f.dot(0., y + 2., 1.5, shine);
        if large {
            // Displacement gauge and valve indicators.
            let gauge = port - 3.;
            for k in 0..=10 {
                let h = 26. + 3. * k as f32;
                f.line(
                    (gauge, h),
                    (gauge + if k % 5 == 0 { 6. } else { 3. }, h),
                    0.8,
                    i.t.palette.muted,
                );
            }
            f.poly(
                &[(gauge - 2., y), (gauge + 7., y - 3.), (gauge + 7., y + 3.)],
                gas,
            );
            for (x, open) in [(-port, phase == 0), (port, phase == 3)] {
                ring(f, (x, 9.), 4., 1., i.t.palette.muted);
                if open {
                    f.dot(x, 9., 2.5, gas);
                }
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        for (k, name) in STROKES.iter().enumerate() {
            let part = band(r, k as f32 / 4., (k + 1) as f32 / 4.);
            let on = k == self.stroke();
            let track = Rect::new(
                part.x,
                part.y + t.spacing.s0_5,
                t.spacing.s1,
                part.height - t.spacing.s1,
            );
            let words = slice(part, 0.12, 1.);
            note(c, band(words, 0., 0.48), &format!("{}°", k * 180), t, 0.);
            let part = band(words, 0.48, 1.);
            c.fill_rect(
                track,
                if on {
                    t.palette.accent
                } else {
                    t.palette.border
                },
            );
            if on {
                label(c, part, name, t, t.type_scale.label, 0.);
            } else {
                note(c, part, name, t, 0.);
            }
        }
    }
}

instrument!(
    Clockwork,
    "Turn the brass driver by 0–360 degrees. The medium train repeats the 12- and 18-tooth pair."
);
impl Clockwork {
    /// Initial rotation of the driver.
    pub fn new(degrees: usize) -> Self {
        Self {
            bench: Bench::new(degrees, 0, 360),
        }
    }
}
fn gear(f: &mut Field<'_, '_>, i: Tones<'_>, o: (f32, f32), n: usize, a: f32, hue: usize) {
    let r = n as f32 * 1.3;
    let gold = tone(i, hue, 0.75);
    let shade = tone(i, hue, 0.48);
    let mut edge = Vec::with_capacity(n * 4);
    for j in 0..n {
        for (k, d) in [(-0.35, -2.), (-0.16, 2.), (0.16, 2.), (0.35, -2.)] {
            edge.push(point(o, r + d, a + TAU * (j as f32 + k) / n as f32));
        }
    }
    f.poly(&edge, shade);
    for p in &mut edge {
        p.1 -= 1.3;
    }
    f.poly(&edge, gold);
    let o = (o.0, o.1 - 1.3);
    f.dot(o.0, o.1, r * 0.75, i.night());
    ring(f, o, r * 0.82, 0.9, i.white().with_alpha(0.66));
    for k in 0..6 {
        let b = a + TAU * k as f32 / 6.;
        f.line(o, point(o, r * 0.76, b), r * 0.15, gold);
    }
    f.dot(o.0, o.1, r * 0.32, shade);
    f.dot(o.0, o.1, r * 0.24, gold);
    f.dot(o.0, o.1, r * 0.14, i.night());
    let mark = point(o, r * 0.62, a);
    f.dot(mark.0, mark.1, 2., i.white());
}
impl Model for Clockwork {
    const NAME: &'static str = "Drive wheel";
    const PANEL: Panel = Panel::Gears;
    fn gesture(&self) -> Gesture {
        if self.bench.card.size() == GlanceSize::Medium {
            Gesture::Wind(-78., 50., 360.)
        } else {
            Gesture::Wind(-34., 58., 360.)
        }
    }
    fn reading(&self) -> String {
        format!("{}°", self.value())
    }
    fn caption(&self) -> String {
        "Turn the brass gear".into()
    }
    fn spoken_detail(&self) -> String {
        let a = self.value() as f32;
        format!("12 teeth {:.0}°, 18 teeth {:.0}°", -2. * a, a * 4. / 3.)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let a = (self.value() as f32).to_radians();
        if self.bench.card.size() == GlanceSize::Medium {
            // Pitch radii are 1.3 times the tooth counts. Each neighbouring
            // pair meets at the pitch point with one half-tooth of phase.
            let teeth = [24, 12, 18, 12, 18];
            let mut x = -78.;
            f.line((x, 50.), (85.8, 50.), 13., i.steel(0.24));
            for (k, n) in teeth.into_iter().enumerate() {
                let theta = if k % 2 == 0 { 24. * a } else { PI - 24. * a };
                gear(f, i, (x, 50.), n, theta / n as f32, [3, 2, 1, 2, 1][k]);
                if let Some(next) = teeth.get(k + 1) {
                    x += 1.3 * (n + next) as f32;
                }
            }
            return;
        }
        let p = (-34., 58.);
        let q = point(p, 46.8, -PI / 6.);
        let h = point(q, 39., PI / 6.);
        for (u, v) in [(p, q), (q, h)] {
            f.line(u, v, 21., i.t.palette.surface_sunken);
            f.line(u, v, 13., i.steel(0.24));
        }
        if large {
            f.line((-33., 86.), (42., 86.), 6., i.steel(0.38));
            f.line(h, (42., 86.), 6., i.steel(0.38));
            for x in [-32., 41.] {
                f.dot(x, 86., 4., i.steel(0.8));
                f.line((x - 2., 87.), (x + 2., 85.), 1., i.night());
            }
        }
        gear(f, i, p, 24, a, 3);
        gear(f, i, q, 12, PI / 12. - a * 2., 2);
        gear(f, i, h, 18, a * 4. / 3. + PI / 6., 1);
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let a = self.value() as f32;
        for (j, (name, v)) in [
            ("24 teeth", a),
            ("12 teeth", -2. * a),
            ("18 teeth", a * 4. / 3.),
        ]
        .into_iter()
        .enumerate()
        {
            pair(
                c,
                slice(r, j as f32 / 3., (j + 1) as f32 / 3.),
                name,
                &format!("{v:.0}°"),
                t,
            );
        }
    }
}

instrument!(
    BridgeCrane,
    "A travelling hoist. Move the load between eleven bays numbered 0–10."
);
impl BridgeCrane {
    /// Initial bay.
    pub fn new(bay: usize) -> Self {
        Self {
            bench: Bench::new(bay, 0, 10),
        }
    }

    // Allow for the half width of the load and the columns at either end.
    fn travel(&self) -> f32 {
        let plan = &self.bench.plan;
        (plan.picture.width / (2. * plan.scale) - 22.).max(50.)
    }
}
impl Model for BridgeCrane {
    const NAME: &'static str = "Trolley";
    const PANEL: Panel = Panel::Wide;
    fn gesture(&self) -> Gesture {
        Gesture::Across(-self.travel(), self.travel())
    }
    fn reading(&self) -> String {
        format!("Bay {}", self.value())
    }
    fn caption(&self) -> String {
        "Move the load".into()
    }
    fn spoken_detail(&self) -> String {
        format!(
            "{} m from west, {} m to east",
            self.value() * 2,
            (10 - self.value()) * 2
        )
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let travel = self.travel();
        let reach = travel + 20.;
        let bay = |j: usize| travel * (j as f32 / 5. - 1.);
        let x = bay(self.value());
        let yellow = tone(i, 3, 0.81);
        let shadow = tone(i, 1, 0.57);
        let steel = i.steel(0.36);
        let dark = i.night();
        let panes = (travel / 19.).round() as i32;
        for k in -panes..=panes {
            let x = k as f32 * 19.;
            f.rect(
                [x - 8., 32., 16., 40.],
                0.,
                i.t.palette.muted.with_alpha(0.08),
            );
            for y in [44., 57.] {
                f.line((x - 8., y), (x + 8., y), 1., i.t.palette.surface);
            }
        }
        for sign in [-1., 1.] {
            let z = sign * (reach - 6.);
            f.line((z, 16.), (z, 88.), 5., steel);
            f.line((z, 39.), (sign * (reach - 25.), 18.), 3., steel);
            f.rect([z - 6., 86., 12., 7.], 1., dark);
        }
        f.rect([-reach, 7., 2. * reach, 14.], 1., shadow);
        let braces = (reach / 5.).round();
        let pitch = 2. * reach / braces;
        for j in 0..braces as usize {
            let x = -reach + pitch * j as f32;
            f.poly(&[(x, 9.), (x + pitch * 0.5, 18.), (x + pitch, 9.)], yellow);
        }
        f.line((1. - reach, 21.), (reach - 1., 21.), 2., dark);
        f.line((-reach, 94.), (reach, 94.), 2., steel);
        for j in 0..11 {
            let z = bay(j);
            f.line((z, 94.), (z, 98.), 1., i.t.palette.muted);
        }
        let h = if large { 60. } else { 65. };
        for dx in [-5., 5.] {
            f.line(
                (x + dx, 22.),
                (x + dx * 0.5, h - 14.),
                1.,
                i.t.palette.muted,
            );
            f.line((x, h - 11.), (x + dx * 2.8, h), 1.4, i.t.palette.text);
        }
        f.rect([x - 10., 4., 20., 22.], 2., dark);
        f.rect([x - 8., 7., 16., 12.], 1., yellow);
        for j in 0..3 {
            let z = x - 6. + j as f32 * 5.;
            f.line((z, 16.), (z + 3., 10.), 2., dark);
        }
        f.dot(x, h - 13., 4., yellow);
        f.dot(x, h - 13., 1.7, dark);
        f.rect([x - 15., h, 30., 18.], 1., tone(i, 0, 0.48));
        for j in 0..7 {
            let z = x - 12. + j as f32 * 4.;
            f.line((z, h + 3.), (z, h + 15.), 2., tone(i, 0, 0.72));
        }
        if large {
            f.poly(&[(x, 80.), (x - 4., 86.), (x + 4., 86.)], i.t.palette.text);
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let right = 10 - self.value();
        pair(
            c,
            slice(r, 0., 0.5),
            "From west",
            &format!("{} m", self.value() * 2),
            t,
        );
        pair(
            c,
            slice(r, 0.5, 1.),
            "To east",
            &format!("{} m", right * 2),
            t,
        );
    }
}

instrument!(
    WindTurbine,
    "A teaching model of a 2 MW turbine. Turn the rotor to vary wind speed between 0 and 30 m/s."
);
impl WindTurbine {
    /// Initial wind speed in metres per second.
    pub fn new(speed: usize) -> Self {
        Self {
            bench: Bench::new(speed, 0, 30),
        }
    }
    /// Simplified cubic ramp from cut-in to rated power, with cut-out at 25 m/s.
    pub fn kilowatts(&self) -> usize {
        Self::output(self.value())
    }
    fn output(speed: usize) -> usize {
        match speed {
            0..=2 | 25.. => 0,
            v => 2000 * (v.min(12).pow(3) - 27) / (1728 - 27),
        }
    }
}
fn rotor(f: &mut Field<'_, '_>, i: Tones<'_>, x: f32, y: f32, s: f32, a: f32) {
    let steel = i.steel(0.66);
    f.poly(
        &[
            (x - 1.3 * s, y),
            (x + 1.3 * s, y),
            (x + 3. * s, y + 52. * s),
            (x - 3. * s, y + 52. * s),
        ],
        steel,
    );
    f.line((x, y), (x - s, y + 51. * s), 1.2 * s, i.white());
    for n in 0..3 {
        let a = a + TAU * n as f32 / 3.;
        f.stamp(
            "M-2 0 L-4 -12 Q-3 -26 0 -41 Q2 -42 2 -37 L3 -10 L2 0 Z",
            (x, y),
            [a, s],
            i.t.palette.muted,
        );
        f.stamp(
            "M0 -2 L0 -41 L2 -36 L3 -10 L2 0 Z",
            (x, y),
            [a, s],
            i.white(),
        );
        f.stamp(
            "M-1 -35 L0 -41 L2 -37 L2 -35 Z",
            (x, y),
            [a, s],
            tone(i, 7, 0.69),
        );
    }
    f.dot(x, y, 5. * s, i.night());
    f.dot(x, y, 3.7 * s, i.white());
    f.dot(x, y, 2. * s, steel);
}
impl Model for WindTurbine {
    const NAME: &'static str = "Wind speed";
    const PANEL: Panel = Panel::Landscape;
    fn gesture(&self) -> Gesture {
        Gesture::Wind(-12., 44., 30.)
    }
    fn reading(&self) -> String {
        format!("{} m/s", self.value())
    }
    fn caption(&self) -> String {
        match self.value() {
            0..=3 => "Below cut-in".into(),
            25.. => "High wind stop".into(),
            _ => format!("{} kW", self.kilowatts()),
        }
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let a = TAU * self.value() as f32 / 30.;
        let sun = tone(i, 3, 0.86);
        for (r, a) in [(29., 0.08), (24., 0.14), (20., 0.22), (16., 1.)] {
            f.dot(37., 27., r, sun.with_alpha(a));
        }
        f.fill(
            "M-72 67 L-45 49 L-37 53 L-22 44 L8 62 L37 46 L72 64 V76 H-72 Z",
            i.of(0, [0.84, 0.38], 0.05),
        );
        for j in 0..4 {
            let y = 14. + j as f32 * 11.;
            let x = -68. + (j * 9 % 16) as f32;
            f.line(
                (x, y),
                (x + 8. + self.value() as f32, y),
                1.2,
                i.of(0, [0.68, 0.79], 0.08),
            );
        }
        f.fill(
            "M-72 76 Q-35 55 0 70 Q36 48 72 65 L72 95 H-72 Z",
            tone(i, 2, 0.66),
        );
        if large {
            rotor(f, i, 54., 51., 0.48, a + 1.);
        }
        rotor(f, i, 29., 50., 0.62, a - 1.);
        f.fill(
            "M-72 74 Q-40 66 10 82 Q45 66 72 76 L72 96 H-72 Z",
            tone(i, 5, 0.58),
        );
        rotor(f, i, -12., 44., 1., a);
        f.fill(
            "M-72 91 Q-26 85 12 94 Q41 86 72 87 V100 H-72 Z",
            tone(i, 2, 0.4),
        );
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let plot = slice(r, 0., 0.6);
        for v in 0..=30 {
            let h = Self::output(v) as f32 / 2000.;
            let bin = slice(plot, v as f32 / 31., (v + 1) as f32 / 31.);
            let on = v == self.value();
            let bar = band(bin, if on { 0. } else { 0.9 - 0.8 * h }, 1.)
                .inset(Insets::symmetric(t.border_width(), 0.));
            c.fill_rect(
                bar,
                if on {
                    t.palette.accent
                } else {
                    t.palette.muted
                },
            );
        }
        pair(c, slice(r, 0.6, 1.), "Rated power", "2 MW", t);
    }
}
