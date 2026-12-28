use super::*;

#[derive(Debug, Default, Clone, PartialEq)]
struct Vinyl {
    pitch: i32,
    position: i32,
    playing: bool,
}
instrument!(
    Turntable,
    "Turntable",
    "Drop the needle by touching a groove. The center is the end of the track.",
    Vinyl,
    Vinyl::default()
);
impl Turntable {
    /// Rate change as a signed percentage.
    pub fn pitch(&self) -> i32 {
        self.data.pitch
    }
    /// Needle position in percent, from rim to label.
    pub fn position(&self) -> i32 {
        self.data.position
    }
    /// Whether the platter should run.
    pub fn playing(&self) -> bool {
        self.data.playing
    }
    /// Follow the audio clock while the person isn't cueing a record.
    pub fn set_position(&mut self, percent: u8) {
        if self.before.is_none() {
            self.data.position = percent.min(100) as i32;
        }
    }
    fn reading(&self) -> String {
        if self.panel.small() {
            format!("Cue {}%", self.data.position)
        } else {
            format!("{}%  {:+}%", self.data.position, self.data.pitch)
        }
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let r = f.area;
        let disc = if f.small() {
            r
        } else {
            let (top, foot) = if f.large() {
                bottom(r, t.control_heights.touch, t.spacing.touch_gap)
            } else {
                (r, Rect::ZERO)
            };
            let pitch = section(top, 0.78, 0., 0.22, 1.);
            f.value(
                1,
                pitch,
                "Pitch percent",
                [self.data.pitch, -12, 12],
                format!("{:+}%", self.data.pitch),
            );
            if f.large() {
                f.add(2, foot, "Run platter", Deed::Toggle(self.data.playing));
            }
            section(top, 0., 0., 0.74, 1.)
        };
        f.value(
            0,
            disc,
            "Needle",
            [self.data.position, 0, 100],
            format!("{}%", self.data.position),
        );
    }
    fn platter(&self) -> (Point, f32) {
        let r = self.panel.rect(0);
        let radius = (r.height * 0.427).min(r.width * 0.425);
        (
            Point::new(
                r.x + radius * 1.13 + (r.width - radius * 2.32) * 0.22,
                r.center().y,
            ),
            radius,
        )
    }
    fn play(&mut self, a: Act) {
        let r = self.panel.rect(key(a));
        match key(a) {
            0 => {
                self.data.position = amount(a, self.data.position, 0, 100, |p| {
                    let (o, rad) = self.platter();
                    let d = (o.x - p.x).hypot(o.y - p.y) / rad;
                    (0.94 - d) / 0.55
                })
            }
            1 => {
                self.data.pitch = amount(a, self.data.pitch, -12, 12, |p| {
                    (0.9 - (p.y - r.y) / r.height) / 0.8
                })
            }
            _ => self.data.playing = !self.data.playing,
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;

        let r = f.rect(0);
        let (o, rad) = self.platter();
        let ink = Tones::new(t, &f.card);
        let col = glance_color(t, 4);
        let (vinyl, light) = (ink.night(), ink.white());
        let base = Rect::new(r.x, r.y, f.area.width, r.height);
        plate(c, base, ink);
        let rim = rad * 1.085;
        c.fill_circle(
            shift(o, 0., rad * 0.045),
            rim * 1.02,
            vinyl.with_alpha(0.64),
        );
        c.fill_circle(o, rim, light);
        c.fill_circle(o, rim - t.border_width(), vinyl.mix(light, 0.2));
        for i in 0..56 {
            let dot = on_ring(o, rad * 1.044, i as f32 / 56.);
            c.fill_circle(dot, rad * if i % 4 == 0 { 0.024 } else { 0.015 }, light);
        }
        c.fill_circle(o, rad, vinyl);
        // Concentric grooves use discs so the web scene stays small.
        for i in (0..9).rev() {
            let radius = rad * (0.4 + i as f32 * 0.065);
            c.fill_circle(
                o,
                radius,
                vinyl.mix(light, if i % 3 == 0 { 0.32 } else { 0.14 }),
            );
            c.fill_circle(o, radius - t.border_width(), vinyl);
        }
        for axis in [0.14, 0.64] {
            for width in [0.058, 0.037, 0.018] {
                c.fill_polygon(
                    &[
                        o,
                        on_ring(o, rad, axis - width),
                        on_ring(o, rad, axis + width),
                    ],
                    light.with_alpha(0.075),
                );
            }
        }
        c.fill_circle(o, rad * 0.37, light);
        c.fill_circle(o, rad * 0.35, col);
        c.fill_circle(o, rad * 0.09, vinyl);
        let phase = if t.motion.reduced {
            0.
        } else {
            self.data.position as f32 / 12.
        };
        c.fill_circle(on_ring(o, rad * 0.23, phase), t.spacing.s1, ink_on(col, t));
        hub(c, o, rad * 0.09, ink, light);
        let mut pivot = at(r, 0.867, 0.25);
        pivot.x = pivot.x.min(o.x + 1.39 * rad);
        // On wide decks there is room for a cue scale beside the arm.
        if r.right() - pivot.x > rad * 0.38 + t.spacing.s8 {
            let scale = Rect::new(
                pivot.x + rad * 0.38,
                r.y + r.height * 0.13,
                r.right() - pivot.x - rad * 0.38,
                r.height * 0.74,
            );
            let glass = section(scale, 0., 0., 1., 0.33);
            round(c, glass, t.radii.xs, vinyl);
            caption(
                c,
                glass,
                &format!("{:03}", self.data.position),
                t,
                ink.of(1, [0.82; 2], 0.16),
            );
            for i in 0..10 {
                let tick = row(section(scale, 0., 0.41, 1., 0.59), 9 - i, 10, 0.);
                let tint = if i as i32 * 10 < self.data.position {
                    col
                } else {
                    vinyl.with_alpha(0.45)
                };
                round(c, section(tick, 0.05, 0., 0.9, 0.6), t.radii.xs, tint);
            }
        }
        let needle = on_ring(o, rad * (0.94 - 0.0055 * self.data.position as f32), 0.32);
        let elbow = shift(needle, rad * 0.22, -rad * 0.16);
        let weight = shift(pivot, (pivot.x - elbow.x) * 0.13, -rad * 0.27);
        let w = rad * 0.066;
        let cast = |p| shift(p, w * 0.75, w * 1.16);
        hub(c, pivot, rad * 0.204, ink, vinyl);
        for (a, b) in [(weight, elbow), (elbow, needle)] {
            c.draw_line(cast(a), cast(b), w * 1.4, vinyl.with_alpha(0.73));
            chrome(c, a, b, w, ink);
        }
        hub(c, weight, rad * 0.126, ink, vinyl.mix(light, 0.3));
        screw(c, pivot, rad * 0.09, ink);
        c.draw_line(elbow, needle, w * 2.12, vinyl);
        c.draw_line(elbow, needle, w * 1.6, light.mix(vinyl, 0.42));
        c.fill_circle(needle, w * 1.06, col);
        let lamp = at(base, 0.08, 0.87);
        hub(
            c,
            lamp,
            rad * 0.077,
            ink,
            if self.data.playing { col } else { vinyl },
        );
        if !f.small() {
            let rail = f.rect(1);
            for i in 0..=12 {
                let y = 0.1 + 0.8 * i as f32 / 12.;
                c.draw_line(
                    at(rail, if i % 3 == 0 { 0.13 } else { 0.26 }, y),
                    at(rail, 0.87, y),
                    t.border_width(),
                    vinyl.with_alpha(0.68),
                );
            }
            c.draw_line(at(rail, 0.5, 0.1), at(rail, 0.5, 0.9), t.spacing.s1, vinyl);
            let y = 0.5 - self.data.pitch as f32 / 30.;
            let knob = Rect::new(
                rail.x + t.spacing.s1,
                at(rail, 0., y).y - t.spacing.s2,
                rail.width - t.spacing.s2,
                t.spacing.s4,
            );
            fade(
                c,
                knob,
                t.radii.xs,
                &[
                    (0., light),
                    (0.25, ink.steel(0.32)),
                    (0.82, vinyl),
                    (1., ink.steel(0.7)),
                ],
            );
            c.draw_line(
                at(knob, 0.1, 0.5),
                at(knob, 0.9, 0.5),
                t.spacing.s0_5,
                light,
            );
        }
        if f.large() {
            f.button(
                c,
                2,
                if self.data.playing {
                    "Pause"
                } else {
                    "Start platter"
                },
                self.data.playing,
                t,
            );
        }
    }
}

/// Requested direction of a reel-to-reel deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeMode {
    /// Hold position.
    Stop,
    /// Read forwards.
    Play,
    /// Wind towards the start.
    Rewind,
    /// Wind towards the end.
    Forward,
}
const MODES: [TapeMode; 4] = [
    TapeMode::Rewind,
    TapeMode::Stop,
    TapeMode::Play,
    TapeMode::Forward,
];
const NAMES: [&str; 4] = ["Rewind", "Stop", "Play", "Forward"];
instrument!(
    TapeDeck,
    "Tape deck",
    "Wind the tape on the reels or use the transport keys. Feed the position back from the player.",
    (TapeMode, u8),
    (TapeMode::Stop, 0)
);
impl TapeDeck {
    /// Current transport request.
    pub fn transport(&self) -> TapeMode {
        self.data.0
    }
    /// Position on the tape, as a percentage.
    pub fn position(&self) -> u8 {
        self.data.1
    }
    /// Update the tape from the host while the reels are free.
    pub fn set_position(&mut self, v: u8) {
        if self.before.is_none() {
            self.data.1 = v.min(100)
        }
    }
    fn reading(&self) -> String {
        let i = MODES.iter().position(|m| *m == self.data.0).unwrap_or(1);
        format!("{}  {}%", NAMES[i], self.data.1)
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let gap = t.spacing.touch_gap;
        let r = f.area;
        let reels = if f.small() {
            r
        } else if f.large() {
            let (body, foot) = bottom(r, t.control_heights.touch, gap);
            for i in 0..4 {
                f.add(
                    i + 1,
                    column(foot, i, 4, gap),
                    NAMES[i],
                    Deed::Toggle(self.data.0 == MODES[i]),
                );
            }
            body
        } else {
            let side = section(r, 0.7, 0., 0.3, 1.);
            for i in 1..3 {
                f.add(
                    i + 1,
                    row(side, i - 1, 2, gap),
                    NAMES[i],
                    Deed::Toggle(self.data.0 == MODES[i]),
                );
            }
            section(r, 0., 0., 0.65, 1.)
        };
        f.value(
            0,
            reels,
            "Tape position",
            [self.data.1 as i32, 0, 100],
            format!("{}%", self.data.1),
        );
    }
    fn play(&mut self, a: Act) {
        if let Act::Press(i) = a {
            self.data.0 = MODES[i - 1];
        } else {
            let r = self.panel.rect(0);
            self.data.1 = amount(a, self.data.1 as i32, 0, 100, |p| (p.x - r.x) / r.width) as u8;
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let p = &t.palette;
        let r = f.rect(0);
        let ink = Tones::new(t, &f.card);
        let dark = ink.night();
        let light = ink.white();
        plate(c, r, ink);
        for x in [0.034, 0.966] {
            for y in [0.06, 0.94] {
                screw(c, at(r, x, y), r.height * 0.021, ink);
            }
        }
        let amount = self.data.1 as f32 / 100.;
        let rad = (r.width * 0.223).min(r.height * 0.325);
        let tape = ink.of(1, [0.33; 2], 0.08);
        for side in [0., 1.] {
            let o = at(r, 0.26 + 0.48 * side, 0.376);
            let spool = rad * (0.1 + 0.62 * if side == 0. { 1. - amount } else { amount }).sqrt();
            let guide = at(r, 0.18 + 0.64 * side, 0.86);
            c.draw_line(
                Point::new(o.x + (2. * side - 1.) * spool, o.y),
                guide,
                t.spacing.s0_5,
                tape,
            );
            c.draw_line(guide, at(r, 0.5, 0.86), t.spacing.s0_5, tape);
            hub(c, guide, rad * 0.127, ink, dark);
            hub(c, at(r, 0.25 + 0.50 * side, 0.785), rad * 0.089, ink, light);
            c.fill_circle(shift(o, 0., rad * 0.06), rad * 1.04, dark.with_alpha(0.57));
            c.fill_circle(o, rad, light);
            c.fill_circle(o, rad * 0.976, ink.steel(0.83));
            c.fill_circle(o, rad * 0.9, dark);
            c.fill_circle(o, spool, tape);
            for winding in [0.94, 0.82, 0.7] {
                c.fill_circle(o, spool * winding, tape.mix(p.surface, 0.2));
                c.fill_circle(o, (spool * winding - t.border_width()).max(0.), tape);
            }
            // The reel carrying less tape winds faster.
            let phase = if t.motion.reduced {
                0.
            } else if side == 0. {
                (0.72f32.sqrt() - spool / rad) * 8.
            } else {
                (spool / rad - 0.1f32.sqrt()) * 8.
            };
            for i in 0..3 {
                let x = i as f32 / 3. + phase;
                c.draw_line(o, on_ring(o, rad * 0.77, x), rad * 0.36, ink.steel(0.92));
                c.draw_line(
                    o,
                    on_ring(o, rad * 0.77, x),
                    rad * 0.28,
                    light.mix(dark, 0.23),
                );
                c.fill_circle(on_ring(o, rad * 0.68, x), rad * 0.1, light);
                c.fill_circle(on_ring(o, rad * 0.68, x), rad * 0.08, dark);
            }
            hub(c, o, rad * 0.28, ink, dark);
            screw(c, o, rad * 0.112, ink);
        }
        // The meter follows tape position, including when scrubbing at rest.
        let meter = section(r, 0.32, 0.706, 0.36, 0.256);
        round(c, meter, t.radii.sm, dark);
        let dial = meter.inset(Insets::all(t.spacing.s0_5));
        let paper = ink.of(1, [0.86; 2], 0.082);
        fade(
            c,
            dial,
            (t.radii.sm - t.spacing.s0_5).max(0.),
            &[
                (0., paper.mix(dark, 0.27)),
                (0.52, paper.mix(light, 0.4)),
                (1., paper),
            ],
        );
        let pivot = at(dial, 0.5, 0.87);
        let tick = |v: f32, k: f32| {
            let a = (v - 0.5) * 1.62;
            shift(
                pivot,
                k * dial.width * 0.59 * a.sin(),
                -k * dial.height * 0.73 * a.cos(),
            )
        };
        for i in 0..=16 {
            let v = i as f32 / 16.;
            c.draw_line(
                tick(v, 1.),
                tick(v, if i % 4 == 0 { 0.7 } else { 0.84 }),
                t.border_width(),
                if i >= 13 {
                    ink.of(7, [0.49; 2], 0.19)
                } else {
                    dark
                },
            );
        }
        c.draw_line(pivot, tick(amount, 0.97), t.input_border_width(), dark);
        c.fill_circle(pivot, dial.height * 0.134, dark);
        for i in 0..4 {
            if f.keys.has(i + 1) {
                f.button(c, i + 1, NAMES[i], self.data.0 == MODES[i], t);
            }
        }
    }
}
