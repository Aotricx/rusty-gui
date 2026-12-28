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
    fn play(&mut self, a: Act) {
        let r = self.panel.rect(key(a));
        match key(a) {
            0 => {
                self.data.position = amount(a, self.data.position, 0, 100, |p| {
                    let o = r.center();
                    let d = (o.x - p.x).hypot(o.y - p.y) / (r.width.min(r.height) * 0.48);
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
        let p = &t.palette;
        let r = f.rect(0);
        let o = r.center();
        let rad = r.width.min(r.height) * 0.48;
        let col = glance_color(t, 4);
        // Keep a dark lacquer and a bright reflection in either palette.
        let (vinyl, light) = if p.surface.relative_luminance() > p.text.relative_luminance() {
            (p.text, p.surface)
        } else {
            (p.surface_sunken, p.text)
        };
        c.fill_circle(o, rad + t.spacing.s0_5, p.muted);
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
        let pivot = Point::new(o.x + rad * 0.86, o.y - rad * 0.82);
        let needle = on_ring(o, rad * (0.94 - 0.0055 * self.data.position as f32), 0.27);
        let elbow = Point::new(pivot.x, needle.y - rad * 0.15);
        for (width, color) in [(t.spacing.s2, p.muted), (t.spacing.s1, light)] {
            c.draw_line(pivot, elbow, width, color);
            c.draw_line(elbow, needle, width, color);
        }
        c.fill_circle(pivot, rad * 0.15, p.field_edge);
        c.fill_circle(pivot, rad * 0.08, p.surface);
        c.fill_circle(needle, t.spacing.s2, col);
        c.fill_circle(needle, t.spacing.s1, p.surface);
        if !f.small() {
            let rail = f.rect(1);
            round(c, rail, t.radii.lg, p.surface_sunken);
            for i in 0..=12 {
                let y = 0.1 + 0.8 * i as f32 / 12.;
                c.draw_line(
                    at(rail, if i % 3 == 0 { 0.13 } else { 0.26 }, y),
                    at(rail, 0.87, y),
                    t.border_width(),
                    p.field_edge,
                );
            }
            c.draw_line(at(rail, 0.5, 0.1), at(rail, 0.5, 0.9), t.spacing.s1, p.text);
            let y = 0.5 - self.data.pitch as f32 / 30.;
            let knob = Rect::new(
                rail.x + t.spacing.s1,
                at(rail, 0., y).y - t.spacing.s2,
                rail.width - t.spacing.s2,
                t.spacing.s4,
            );
            round(c, knob, t.radii.xs, col);
            c.draw_line(
                at(knob, 0.1, 0.5),
                at(knob, 0.9, 0.5),
                t.spacing.s0_5,
                ink_on(col, t),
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
        round(c, r, t.radii.lg, p.surface_sunken);
        let amount = self.data.1 as f32 / 100.;
        let rad = (r.width * 0.225).min(r.height * 0.37);
        let tape = glance_color(t, 1).mix(p.text, 0.42);
        for side in [0., 1.] {
            let o = at(r, 0.26 + 0.48 * side, 0.4);
            let spool = rad * (0.1 + 0.62 * if side == 0. { 1. - amount } else { amount }).sqrt();
            let guide = at(r, 0.18 + 0.64 * side, 0.86);
            c.draw_line(
                Point::new(o.x + (2. * side - 1.) * spool, o.y),
                guide,
                t.spacing.s0_5,
                tape,
            );
            c.draw_line(guide, at(r, 0.5, 0.86), t.spacing.s0_5, tape);
            c.fill_circle(guide, rad * 0.09, p.text);
            c.fill_circle(o, rad, p.field_edge);
            c.fill_circle(o, rad * 0.97, p.surface_raised);
            c.fill_circle(o, rad * 0.9, p.surface_sunken);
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
                c.draw_line(o, on_ring(o, rad * 0.77, x), rad * 0.36, p.field_edge);
                c.draw_line(
                    o,
                    on_ring(o, rad * 0.77, x),
                    rad * 0.28,
                    p.muted.mix(p.surface, 0.45),
                );
                c.fill_circle(on_ring(o, rad * 0.68, x), rad * 0.1, p.field_edge);
                c.fill_circle(on_ring(o, rad * 0.68, x), rad * 0.08, p.surface);
            }
            c.fill_circle(o, rad * 0.27, p.muted);
            c.fill_circle(o, rad * 0.23, p.text);
            c.fill_circle(o, rad * 0.12, p.surface);
        }
        round(
            c,
            section(r, 0.38, 0.8, 0.24, 0.14),
            t.radii.xs,
            p.field_edge,
        );
        if f.large() {
            caption(
                c,
                section(r, 0.38, 0.8, 0.24, 0.14),
                &format!("{:03}", self.data.1),
                t,
                ink_on(p.field_edge, t),
            );
        }
        for i in 0..4 {
            if f.keys.has(i + 1) {
                f.button(c, i + 1, NAMES[i], self.data.0 == MODES[i], t);
            }
        }
    }
}
