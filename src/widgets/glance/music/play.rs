use super::*;

const PITCHES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
fn note(n: u8) -> String {
    format!("{}{}", PITCHES[n as usize % 12], n as i16 / 12 - 1)
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Tines {
    bank: u8,
    last: Option<u8>,
    notes: Vec<u8>,
}
instrument!(
    Kalimba,
    "Kalimba",
    "Pluck the tines individually or sweep across them. Drain notes after each event.",
    Tines,
    Tines {
        bank: 1,
        ..Tines::default()
    }
);
impl Kalimba {
    /// The plucked MIDI notes in order. Each is a separate attack.
    pub fn take_notes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.data.notes)
    }
    fn pitch(&self, i: usize) -> u8 {
        48 + 12 * self.data.bank + [7, 2, 0, 4, 9][i]
    }
    fn reading(&self) -> String {
        let n = self.data.last.unwrap_or_else(|| self.pitch(2));
        format!("♪  {}", note(n))
    }
    fn arrange(&mut self, t: &Theme) {
        let names = std::array::from_fn::<_, 5, _>(|i| note(self.pitch(i)));
        let f = &mut self.panel;
        let gap = t.spacing.touch_gap;
        let (body, foot) = if f.large() {
            bottom(f.area, t.control_heights.touch, gap)
        } else {
            (f.area, Rect::ZERO)
        };
        let n = if f.small() {
            1
        } else if body.width < 5. * t.control_heights.touch + 4. * gap {
            3
        } else {
            5
        };
        for j in 0..n {
            let i = j + (5 - n) / 2;
            let r = column(body, j, n, gap);
            let r = section(r, 0., 0., 1., 1. - i.abs_diff(2) as f32 * 0.1);
            f.add(i, r, &names[i], Deed::Cell(n));
            f.keys.grip(r);
        }
        if f.large() {
            for (i, name) in ["Low", "Middle", "High"].iter().enumerate() {
                f.add(
                    i + 5,
                    column(foot, i, 3, gap),
                    name,
                    Deed::Pick(i == self.data.bank as usize),
                );
            }
        }
    }
    fn play(&mut self, a: Act) {
        if let Act::Press(i) = a {
            if i < 5 {
                let n = self.pitch(i);
                self.data.last = Some(n);
                self.data.notes.push(n);
            } else {
                self.data.bank = (i - 5) as u8;
                self.data.last = None;
            }
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let ink = Tones::new(t, &f.card);
        let dark = ink.night();
        let shine = ink.white();
        let r = f.rect(2);
        let body = Rect::new(f.area.x, r.y, f.area.width, r.height);
        grain(c, body, ink, true);
        let hole = at(body, 0.5, 0.683);
        let rad = body.height * 0.27;
        let brass = ink.of(1, [0.83; 2], 0.11);
        for (scale, tint) in [
            (1., dark),
            (0.97, brass),
            (0.91, dark),
            (0.86, brass),
            (0.84, dark),
        ] {
            c.fill_circle(hole, rad * scale, tint);
        }
        for i in 0..24 {
            c.fill_circle(
                on_ring(hole, rad * 0.936, i as f32 / 24.),
                rad * 0.021,
                dark,
            );
        }
        let bar = body.height * 0.055;
        for y in [0.11, 0.29] {
            c.draw_line(at(body, 0.065, y), at(body, 0.935, y), bar, dark);
            c.draw_line(at(body, 0.065, y), at(body, 0.935, y), bar * 0.58, brass);
        }
        for i in 0..5 {
            if !f.keys.has(i) {
                continue;
            }
            let hit = f.rect(i);
            let w = (hit.width * 0.63).min(body.height * 0.25);
            let active = self.data.last == Some(self.pitch(i));
            let face = Rect::new(
                hit.center().x - w * 0.5,
                hit.y + body.height * 0.046,
                w,
                hit.height - body.height * 0.103,
            );
            let shade = Rect::new(face.x + bar * 0.3, face.y + bar * 0.54, w, face.height);
            round(c, shade, t.radii.sm, dark.with_alpha(0.43));
            let steel = shine.mix(dark, 0.26);
            let tip = if active { brass } else { steel };
            fade(
                c,
                face,
                t.radii.sm,
                &[
                    (0., shine),
                    (0.06, steel),
                    (0.21, ink.steel(0.09)),
                    (0.35, steel),
                    (0.53, shine),
                    (0.73, tip),
                    (0.94, tip),
                    (0.98, shine),
                    (1., dark),
                ],
            );
            c.draw_line(
                at(face, 0.075, 0.06),
                at(face, 0.075, 0.94),
                t.input_border_width(),
                shine,
            );
            c.draw_line(
                at(face, 0.95, 0.05),
                at(face, 0.95, 0.95),
                t.input_border_width(),
                dark.with_alpha(0.4),
            );
            if !f.small() {
                caption(
                    c,
                    section(hit, 0., 0.72, 1., 0.19),
                    &note(self.pitch(i)),
                    t,
                    dark,
                );
            }
            if active || i == 2 {
                let mark = at(face, 0.5, 0.55);
                c.fill_circle(mark, w * 0.15, dark);
                c.fill_circle(
                    mark,
                    w * 0.1,
                    if active { glance_color(t, 1) } else { brass },
                );
            }
        }
        chrome(c, at(body, 0.054, 0.2), at(body, 0.946, 0.2), bar, ink);
        for x in [0.055, 0.945] {
            screw(c, at(body, x, 0.2), bar * 0.72, ink);
        }
        if f.large() {
            for (i, name) in ["Low", "Middle", "High"].iter().enumerate() {
                f.button(c, 5 + i, name, i == self.data.bank as usize, t);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Field {
    pitch: i32,
    level: i32,
    gate: bool,
}
instrument!(
    Theremin,
    "Theremin",
    "Drag across the field for pitch, up for volume. Lift to silence it. Hold latches a keyboard note.",
    Field,
    Field {
        pitch: 6900,
        level: 60,
        gate: false
    }
);
impl Theremin {
    /// Frequency in hertz and linear amplitude in 0..=1, or silence.
    pub fn tone(&self) -> Option<(f32, f32)> {
        self.data
            .gate
            .then(|| (self.hertz(), self.data.level as f32 / 100.))
    }
    fn hertz(&self) -> f32 {
        440. * 2f32.powf((self.data.pitch - 6900) as f32 / 1200.)
    }
    fn reading(&self) -> String {
        format!("{:.1} Hz", self.hertz())
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let gap = t.spacing.touch_gap;
        let a = f.area;
        let side = t.control_heights.touch;
        if f.small() {
            f.add(0, a, "Play note", Deed::Pull);
            return;
        }
        let (r, level, hold) = if f.large() {
            let (body, foot) = bottom(a, side, gap);
            (body, column(foot, 0, 2, gap), column(foot, 1, 2, gap))
        } else {
            let w = t.spacing.s8 * 2.;
            let strip = Rect::new(a.right() - w, a.y, w, a.height);
            (
                Rect::new(a.x, a.y, a.width - w - gap, a.height),
                row(strip, 0, 2, gap),
                row(strip, 1, 2, gap),
            )
        };
        let pitch = self.data.pitch;
        f.value(
            0,
            r,
            "Pitch",
            [pitch, 5700, 8100],
            format!("{:.1} Hz", 440. * 2f32.powf((pitch - 6900) as f32 / 1200.)),
        );
        f.value(
            1,
            level,
            "Volume",
            [self.data.level, 0, 100],
            format!("{}%", self.data.level),
        );
        f.add(2, hold, "Hold", Deed::Toggle(self.data.gate));
    }
    fn play(&mut self, a: Act) {
        let r = self.panel.rect(key(a));
        match a {
            Act::Press(0 | 2) => self.data.gate = !self.data.gate,
            Act::Drop(0) => self.data.gate = self.before.is_none() && !self.data.gate,
            _ if key(a) == 1 => {
                self.data.level = amount(a, self.data.level, 0, 100, |p| (p.x - r.x) / r.width)
            }
            _ => {
                self.data.pitch = amount(a, self.data.pitch, 5700, 8100, |p| (p.x - r.x) / r.width);
                if let Act::Drag(_, p) = a {
                    self.data.level = amount(a, 0, 0, 100, |_| 1. - (p.y - r.y) / r.height);
                    self.data.gate = true;
                }
            }
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let r = f.rect(0);
        let p = &t.palette;
        let x = (self.data.pitch - 5700) as f32 / 2400.;
        let v = self.data.level as f32 / 100.;
        let ink = Tones::new(t, &f.card);
        let color = glance_color(t, 2);
        let wire = r.height * 0.032;
        let o = at(r, x, 1. - v);
        c.push_clip(r);
        // Equipotential lines converge towards the hand between the aerials.
        for j in -5..=5 {
            let k = j as f32 / 5.;
            let path = std::array::from_fn::<_, 35, _>(|i| {
                let u = i as f32 / 34.;
                let a = 0.12 + 0.79 * u;
                let y = 0.57 - 0.21 * u + k * (0.09 + 0.19 * u + 0.16 * (u * TAU * 0.5).sin());
                let pull = 1. / (1. + ((a - x) * 5.).powi(2));
                at(r, a, y + (1. - v - y + 0.078 * k) * pull)
            });
            let tint = color.mix(glance_color(t, 0), 0.5 + 0.5 * k);
            ribbon(
                c,
                &path,
                t.input_border_width(),
                0.,
                tint.with_alpha(0.83 - 0.42 * k.abs()),
            );
        }
        chrome(c, at(r, 0.91, 0.055), at(r, 0.91, 0.86), wire, ink);
        let loop_wire = std::array::from_fn::<_, 33, _>(|i| {
            let a = i as f32 * TAU / 32.;
            at(r, 0.123 + 0.093 * a.cos(), 0.575 + 0.105 * a.sin())
        });
        ribbon(c, &loop_wire, wire, 0., ink.white().mix(ink.night(), 0.64));
        ribbon(c, &loop_wire, wire * 0.4, -wire * 0.15, ink.white());
        chrome(c, at(r, 0.125, 0.68), at(r, 0.125, 0.85), wire, ink);
        grain(c, section(r, 0.05, 0.80, 0.94, 0.19), ink, false);
        for a in [0.125, 0.91] {
            hub(c, at(r, a, 0.88), wire * 2., ink, ink.night());
        }
        for j in 0..10 {
            let a = 0.35 + 0.033 * j as f32;
            c.draw_line(at(r, a, 0.85), at(r, a, 0.93), wire * 0.54, ink.night());
        }
        c.fill_circle(
            at(r, 0.76, 0.89),
            wire,
            if self.data.gate { color } else { ink.night() },
        );
        for i in [4., 3., 2.] {
            c.fill_circle(o, wire * i, color.with_alpha(0.16));
        }
        c.fill_circle(o, t.spacing.s2, p.text);
        if !self.data.gate {
            c.fill_circle(o, t.spacing.s1, p.surface);
        }
        c.pop_clip();
        if !f.small() {
            let level = f.rect(1);
            c.draw_line(
                at(level, 0., 0.88),
                at(level, 1., 0.88),
                t.spacing.s0_5,
                p.border,
            );
            c.draw_line(
                at(level, 0., 0.88),
                at(level, v, 0.88),
                t.spacing.s0_5,
                color,
            );
            let prefix = if f.large() { "Volume " } else { "" };
            caption(
                c,
                level,
                &format!("{prefix}{}%", self.data.level),
                t,
                p.text,
            );
        }
        if !f.small() {
            f.button(
                c,
                2,
                if self.data.gate { "Mute" } else { "Hold" },
                self.data.gate,
                t,
            );
        }
    }
}
