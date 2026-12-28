use super::*;

const NOTES: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
fn name(n: u8) -> &'static str {
    NOTES[n as usize % 12]
}

instrument!(
    GuitarChords,
    "Guitar",
    "Find a major, minor or dominant seventh guitar shape in standard tuning.",
    (u8, usize),
    (0, 0)
);
impl GuitarChords {
    /// Set the root in semitones above C.
    #[must_use]
    pub fn with_root(mut self, n: u8) -> Self {
        self.data.0 = n % 12;
        self
    }
    /// Frets from low E to high E. Minus one means mute and zero means open.
    pub fn frets(&self) -> [i8; 6] {
        let (root, quality) = self.data;
        if quality == 0 {
            match root {
                0 => return [-1, 3, 2, 0, 1, 0],
                2 => return [-1, -1, 0, 2, 3, 2],
                7 => return [3, 2, 0, 0, 0, 3],
                _ => {}
            }
        }
        let e = (root as i8 + 8) % 12;
        let a = (root as i8 + 3) % 12;
        if a < e {
            [
                -1,
                a,
                a + 2,
                if quality == 2 { a } else { a + 2 },
                if quality == 1 { a + 1 } else { a + 2 },
                a,
            ]
        } else {
            [
                e,
                e + 2,
                if quality == 2 { e } else { e + 2 },
                if quality == 1 { e } else { e + 1 },
                e,
                e,
            ]
        }
    }
    fn reading(&self) -> String {
        format!(
            "{} {}",
            name(self.data.0),
            ["major", "minor", "7"][self.data.1]
        )
    }
    fn arrange(&mut self, t: &Theme) {
        let reading = self.reading();
        let f = &mut self.panel;
        let gap = t.spacing.touch_gap;
        let (board, choices) = if f.small() {
            (f.area, Rect::ZERO)
        } else if f.large() {
            bottom(f.area, t.control_heights.touch, gap)
        } else {
            let r = f.area;
            (section(r, 0., 0., 0.6, 1.), section(r, 0.65, 0., 0.35, 1.))
        };
        f.value(0, board, "Root", [self.data.0 as i32, 0, 11], reading);
        if !f.small() {
            for (i, label) in ["Major", "Minor", "7th"]
                .iter()
                .enumerate()
                .take(if f.large() { 3 } else { 2 })
            {
                let r = if f.large() {
                    column(choices, i, 3, gap)
                } else {
                    row(choices, i, 2, gap)
                };
                f.add(i + 1, r, label, Deed::Pick(i == self.data.1));
            }
        }
    }
    fn play(&mut self, a: Act) {
        if let Act::Press(i) = a {
            self.data.1 = i - 1;
        } else {
            if matches!(a, Act::Drag(..)) {
                self.panel.vibration = 1.;
            }
            let r = self.panel.rect(0);
            self.data.0 = amount(a, self.data.0 as i32, 0, 11, |p| (p.x - r.x) / r.width) as u8;
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let r = f.rect(0);
        let p = &t.palette;
        let frets = self.frets();
        let start = frets
            .iter()
            .copied()
            .filter(|&v| v >= 0)
            .min()
            .unwrap_or(0)
            .max(1);
        let neck = section(r, 0.16, 0.18, 0.76, if f.large() { 0.62 } else { 0.78 });
        let ink = Tones::new(t, &f.card);
        let edge = neck.width * 0.065;
        let board = Rect::new(neck.x - edge, neck.y, neck.width + 2. * edge, neck.height);
        grain(c, board, ink, true);
        round(c, board, t.radii.md, ink.night().with_alpha(0.44));
        for j in 0..4 {
            if matches!(start + j, 3 | 5 | 7 | 9) {
                c.fill_circle(
                    at(neck, 0.5, (j as f32 + 0.5) / 4.),
                    board.height * 0.034,
                    ink.white().with_alpha(0.68),
                );
            }
        }
        for i in 0..=4 {
            let y = i as f32 / 4.;
            chrome(
                c,
                at(board, 0.01, y),
                at(board, 0.99, y),
                if i == 0 && start == 1 {
                    t.spacing.s1_5
                } else {
                    t.spacing.s0_5 + t.border_width()
                },
                ink,
            );
        }
        caption(
            c,
            section(r, 0., 0.17, 0.12, 0.22),
            &start.to_string(),
            t,
            p.text,
        );
        for (i, &n) in frets.iter().enumerate() {
            let x = i as f32 / 5.;
            let w = t.border_width() * (3.2 - 2.2 * x);
            let energy = f.vibration;
            let swing = t.spacing.s1 * energy.powi(2) * ((1. - energy) * TAU * (3. + x * 2.)).sin();
            let point = |y: f32| shift(at(neck, x, y), swing * (y * TAU * 0.5).sin(), 0.);
            let wire = if i < 3 {
                ink.of(1, [0.82; 2], 0.09)
            } else {
                ink.white()
            };
            let count = if energy > 0. { 6 } else { 1 };
            for j in 0..count {
                let a = point(j as f32 / count as f32);
                let b = point((j + 1) as f32 / count as f32);
                c.draw_line(
                    shift(a, w, 0.),
                    shift(b, w, 0.),
                    w * 1.3,
                    ink.night().with_alpha(0.61),
                );
                c.draw_line(a, b, w, wire);
                if i < 3 {
                    c.draw_line(
                        shift(a, -w * 0.21, 0.),
                        shift(b, -w * 0.21, 0.),
                        w * 0.32,
                        ink.white(),
                    );
                }
            }
            let wide = neck.width / 5.;
            let col = if n >= 0 && ([4, 9, 2, 7, 11, 4][i] + n as u8) % 12 == self.data.0 {
                glance_color(t, 2)
            } else {
                glance_color(t, 0)
            };
            if n > 0 {
                let o = at(neck, x, (n as f32 - start as f32 + 0.5) / 4.);
                let rad = (wide.min(neck.height / 4.) * 0.39).min(t.spacing.s4);
                if f.large() {
                    c.fill_circle(
                        Point::new(o.x, o.y + t.spacing.s0_5),
                        rad,
                        ink.night().with_alpha(0.64),
                    );
                }
                c.fill_circle(o, rad + t.border_width(), ink.white());
                c.fill_circle(o, rad, col);
                if f.large() {
                    caption(c, around(o, rad * 2.), &n.to_string(), t, ink_on(col, t));
                }
            } else {
                caption(
                    c,
                    around(Point::new(at(neck, x, 0.).x, at(r, 0., 0.08).y), wide),
                    if n == 0 { "O" } else { "×" },
                    t,
                    p.text,
                );
            }
            if f.large() && n >= 0 {
                let y = at(r, 0., 0.91).y;
                caption(
                    c,
                    around(Point::new(at(neck, x, 0.).x, y), wide),
                    name([4, 9, 2, 7, 11, 4][i] + n as u8),
                    t,
                    p.text,
                );
            }
        }
        for (i, s) in ["Major", "Minor", "7th"].iter().enumerate() {
            if f.keys.has(i + 1) {
                f.button(c, i + 1, s, i == self.data.1, t)
            }
        }
    }
}

instrument!(
    FifthsWheel,
    "Fifths",
    "Spin the circle of fifths to choose a tonic and explore its relative minor.",
    (u8, bool),
    (0, false)
);
impl FifthsWheel {
    /// Chosen tonic as semitones above C.
    pub fn tonic(&self) -> u8 {
        (self.data.0 * 7 + if self.data.1 { 9 } else { 0 }) % 12
    }
    /// Whether the relative minor is selected.
    pub fn minor(&self) -> bool {
        self.data.1
    }
    fn reading(&self) -> String {
        format!(
            "{} {}",
            name(self.tonic()),
            if self.minor() { "minor" } else { "major" }
        )
    }
    fn arrange(&mut self, t: &Theme) {
        let reading = self.reading();
        let f = &mut self.panel;
        let (wheel, other) = if f.small() {
            (f.area, Rect::ZERO)
        } else if f.large() {
            bottom(f.area, t.control_heights.touch, t.spacing.touch_gap)
        } else {
            (
                section(f.area, 0., 0., 0.5, 1.),
                section(f.area, 0.54, 0.25, 0.46, 0.5),
            )
        };
        f.value(
            0,
            wheel,
            "Key signature",
            [self.data.0 as i32, 0, 11],
            reading,
        );
        if !f.small() {
            f.add(1, other, "Relative minor", Deed::Toggle(self.data.1));
        }
    }
    fn play(&mut self, a: Act) {
        match a {
            Act::Press(1) => self.data.1 = !self.data.1,
            Act::Step(_, by) => self.data.0 = (self.data.0 as i32 + by as i32).rem_euclid(12) as u8,
            Act::Drag(_, p) => {
                let offset = self.before.map_or(0, |v| v.0);
                self.data.0 =
                    (offset + (turn_of(self.panel.rect(0).center(), p) * 12.).round() as u8) % 12
            }
            _ => self.data.0 = amount(a, self.data.0 as i32, 0, 11, |_| 0.) as u8,
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let r = f.rect(0);
        let o = r.center();
        let radius = r.width.min(r.height) * 0.49;
        let p = &t.palette;
        let inner = if f.large() { 0.66 } else { 0.52 };
        let ink = Tones::new(t, &f.card);
        c.fill_circle(
            shift(o, 0., t.spacing.s0_5),
            radius,
            ink.night().with_alpha(0.24),
        );
        c.fill_circle(o, radius, p.surface);
        for slot in 0..12 {
            let phase = slot as f32 / 12.;
            let i = (self.data.0 + slot) % 12;
            let color = glance_color(t, [0, 2, 4, 1][i as usize / 3]);
            let wedge = |low: f32, high: f32| {
                std::array::from_fn::<_, 14, _>(|k| {
                    let (index, r) = if k < 7 { (k, high) } else { (13 - k, low) };
                    on_ring(o, radius * r, phase + (index as f32 - 3.) * 0.0133)
                })
            };
            let fill = if slot == 0 {
                color
            } else {
                p.surface.mix(color, 0.21)
            };
            c.fill_polygon(&wedge(inner, 1.), fill);
            caption(
                c,
                around(
                    on_ring(o, radius * (inner + 1.) * 0.5, phase),
                    radius * 0.43,
                ),
                name(i * 7 + if self.minor() { 9 } else { 0 }),
                t,
                ink_on(fill, t),
            );
            if f.large() {
                let fill = p.surface.mix(color, if slot == 0 { 0.28 } else { 0.09 });
                c.fill_polygon(&wedge(0.36, inner - 0.018), fill);
                caption(
                    c,
                    around(on_ring(o, radius * 0.51, phase), radius * 0.29),
                    name(i * 7 + if self.minor() { 0 } else { 9 }),
                    t,
                    ink_on(fill, t),
                );
            }
        }
        let tip = if f.large() { 0.36 } else { 0.52 };
        c.fill_polygon(
            &[
                on_ring(o, radius * tip, 0.),
                on_ring(o, radius * (tip - 0.1), -0.042),
                on_ring(o, radius * (tip - 0.1), 0.042),
            ],
            p.text,
        );
        if f.large() {
            text(
                c,
                t,
                around(o, radius * 0.42),
                name(self.tonic()),
                (t.type_scale.heading, FontWeight::Medium),
                p.text,
                0.5,
            );
        } else {
            caption(c, around(o, radius * 0.4), name(self.tonic()), t, p.text);
        }
        if !f.small() {
            f.button(
                c,
                1,
                &format!(
                    "To {} {}",
                    name(self.data.0 * 7 + if self.minor() { 0 } else { 9 }),
                    if self.minor() { "major" } else { "minor" }
                ),
                self.minor(),
                t,
            );
        }
    }
}
