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
        let p = &t.palette;
        let f = &self.panel;
        let r = f.rect(2);
        let body = Rect::new(f.area.x, r.y, f.area.width, r.height);
        let wood = glance_color(t, 3);
        round(c, body, t.radii.xl, p.surface.mix(wood, 0.24));
        for i in 1..8 {
            let y = i as f32 / 9.;
            c.draw_line(
                at(body, 0.05, y),
                at(body, 0.95, y),
                t.border_width(),
                wood.with_alpha(0.18),
            );
        }
        if f.large() {
            let o = at(body, 0.5, 0.56);
            for (k, color) in [(0.36, wood), (0.33, p.surface), (0.31, p.text)] {
                c.fill_circle(o, body.height * k, color);
            }
        }
        for y in [0.12, 0.29] {
            round(c, section(body, 0.02, y, 0.96, 0.05), t.radii.sm, p.text);
        }
        for i in 0..5 {
            let k = f.rect(i);
            if k.is_empty() {
                continue;
            }
            let w = (k.width * 0.75).min(t.control_heights.touch);
            let stem = Rect::new(
                k.center().x - w * 0.5,
                k.y + t.spacing.s1,
                w,
                k.height - t.spacing.s2,
            );
            let active = self.data.last == Some(self.pitch(i));
            let col = glance_color(t, i);
            round(c, stem, t.radii.md, if active { col } else { p.field_edge });
            let face = stem.inset(Insets::all(t.spacing.s0_5));
            round(c, face, (t.radii.md - t.spacing.s0_5).max(0.), p.surface);
            round(c, section(face, 0.38, 0.06, 0.24, 0.44), t.radii.xs, col);
            caption(
                c,
                section(face, 0., 0.57, 1., 0.4),
                &note(self.pitch(i)),
                t,
                p.text,
            );
            if active {
                c.fill_circle(at(face, 0.5, 0.56), t.spacing.s1, col);
            }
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
        round(c, r, t.radii.lg, p.surface_sunken);
        for i in 1..24 {
            let k = i as f32 / 24.;
            let col = if i % 12 == 0 { p.field_edge } else { p.border };
            c.draw_line(at(r, k, 0.06), at(r, k, 0.94), t.border_width(), col);
        }
        let o = at(r, x, 1. - v);
        let wave = |k: f32| at(r, k, 0.5 + v * 0.4 * ((k - x) * TAU * (2. + 5. * x)).sin());
        let color = glance_color(t, 2);
        c.push_clip(r);
        for i in 0..96 {
            c.draw_line(
                wave(i as f32 / 96.),
                wave((i + 1) as f32 / 96.),
                t.spacing.s0_5,
                color,
            );
        }
        c.draw_line(
            at(r, 0., 1. - v),
            at(r, 1., 1. - v),
            t.border_width(),
            p.muted,
        );
        c.draw_line(at(r, x, 0.), at(r, x, 1.), t.border_width(), p.text);
        for i in [3., 2., 1.] {
            c.fill_circle(o, t.spacing.s3 * i, color.with_alpha(0.17));
        }
        c.fill_circle(o, t.spacing.s2, p.text);
        if !self.data.gate {
            c.fill_circle(o, t.spacing.s1, p.surface);
        }
        c.pop_clip();
        if !f.small() {
            let level = f.rect(1);
            round(c, level, t.radii.md, p.surface_sunken);
            round(
                c,
                section(level, 0., 0., v, 1.),
                t.radii.md,
                color.with_alpha(0.18),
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
