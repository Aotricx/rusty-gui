use super::*;

const SOURCES: [&str; 3] = ["Sine", "Square", "Noise"];
const INPUTS: [&str; 3] = ["Filter", "Pitch", "Level"];
instrument!(
    PatchSynth,
    "Patch synth",
    "Connect oscillator outputs to modulation inputs. Tap a source then a socket. Repeat to remove.",
    ([Option<usize>; 3], Option<usize>, Option<Point>),
    ([None; 3], None, None)
);
impl PatchSynth {
    /// For filter, pitch and level, the chosen source (sine 0, square 1, noise 2).
    pub fn routes(&self) -> [Option<usize>; 3] {
        self.data.0
    }
    /// Connect initial cables. An unknown output leaves a jack open.
    #[must_use]
    pub fn with_routes(mut self, routes: [Option<usize>; 3]) -> Self {
        self.data.0 = routes.map(|v| v.filter(|i| *i < 3));
        self
    }
    fn reading(&self) -> String {
        if self.panel.small() {
            format!("{} → Filter", self.data.0[0].map_or("Off", |n| SOURCES[n]))
        } else if let Some(i) = self.data.1 {
            format!("{} → ?", SOURCES[i])
        } else {
            format!("{} linked", self.data.0.iter().flatten().count())
        }
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let r = f.area;
        if f.small() {
            f.add(6, r, "Cycle filter source", Deed::Press);
            return;
        }
        for (i, &source) in SOURCES.iter().enumerate() {
            let (output, input) = if f.large() {
                let strip = row(r, i, 3, t.spacing.touch_gap);
                (
                    section(strip, 0., 0., 0.32, 1.),
                    section(strip, 0.68, 0., 0.32, 1.),
                )
            } else {
                let strip = column(r, i, 3, t.spacing.touch_gap);
                let seam = (strip.height - 2. * t.control_heights.touch)
                    .clamp(t.spacing.touch_gap, t.spacing.s6);
                (row(strip, 0, 2, seam), row(strip, 1, 2, seam))
            };
            f.add(i, output, source, Deed::Pull);
            let label = self.data.0[i].map_or_else(
                || INPUTS[i].to_string(),
                |j| format!("{} from {}", INPUTS[i], SOURCES[j]),
            );
            f.add(i + 3, input, &label, Deed::Toggle(self.data.0[i].is_some()));
        }
    }
    fn play(&mut self, a: Act) {
        match a {
            Act::Drag(_, point) => self.data.2 = Some(point),
            Act::Drop(i) => match self.data.2.take().and_then(|p| self.panel.keys.at(p)) {
                Some(socket @ 3..=5) => {
                    self.data.1 = Some(i);
                    self.play(Act::Press(socket));
                }
                Some(_) | None if self.before.is_none() => self.play(Act::Press(i)),
                Some(source) if source == i => self.play(Act::Press(i)),
                _ => {}
            },
            Act::Press(i) => match i {
                6 => {
                    self.data.0[0] = match self.data.0[0] {
                        None => Some(0),
                        Some(2) => None,
                        Some(j) => Some(j + 1),
                    }
                }
                0..=2 => {
                    self.data.1 = if self.data.1 == Some(i) {
                        None
                    } else {
                        Some(i)
                    }
                }
                _ => {
                    let source = self.data.1.take();
                    let wire = &mut self.data.0[i - 3];
                    *wire = if *wire == source { None } else { source };
                }
            },
            _ => {}
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let p = &t.palette;
        let n = if f.small() { 1 } else { 3 };
        let stacked = f.card.size() == GlanceSize::Medium;
        let jack = |i: usize| {
            if f.small() {
                at(f.area, if i < 3 { 0.16 } else { 0.84 }, 0.45)
            } else if stacked {
                at(f.rect(i), 0.5, if i < 3 { 0.82 } else { 0.18 })
            } else {
                at(f.rect(i), if i < 3 { 0.84 } else { 0.16 }, 0.5)
            }
        };
        for i in 0..n {
            if !f.small() {
                for j in [i, i + 3] {
                    let r = f.rect(j);
                    let on = self.data.1 == Some(j);
                    round(
                        c,
                        r,
                        t.radii.md,
                        if on { p.selected } else { p.surface_sunken },
                    );
                    if on {
                        c.stroke_rounded_rect(
                            r,
                            CornerRadii::all(t.radii.md),
                            t.focus_width,
                            p.accent_ink,
                        );
                    }
                    if stacked {
                        let words = if j < 3 { SOURCES[i] } else { INPUTS[i] };
                        caption(
                            c,
                            section(r, 0., if j < 3 { 0. } else { 0.5 }, 1., 0.5),
                            words,
                            t,
                            p.text,
                        );
                    } else if j < 3 {
                        let wave = section(r, 0.1, 0.2, 0.5, 0.26);
                        let point = |k: usize| {
                            let x = k as f32 / 20.;
                            let y = match i {
                                0 => (TAU * x).sin(),
                                1 => {
                                    if k < 10 {
                                        1.
                                    } else {
                                        -1.
                                    }
                                }
                                _ => ((k * 37) % 17) as f32 / 8. - 1.,
                            };
                            at(wave, x, 0.5 + y * 0.4)
                        };
                        let wire = glance_color(t, i);
                        for k in 0..20 {
                            c.draw_line(point(k), point(k + 1), t.input_border_width(), wire);
                        }
                        caption(c, section(r, 0., 0.48, 0.7, 0.5), SOURCES[i], t, p.text);
                    } else {
                        caption(c, section(r, 0.3, 0., 0.7, 1.), INPUTS[i], t, p.text);
                    }
                }
            }
            for j in [i, i + 3] {
                let o = jack(j);
                c.fill_circle(o, t.spacing.s3, p.field_edge);
                c.fill_circle(o, t.spacing.s2, p.surface);
                c.fill_circle(o, t.spacing.s1_5, p.text);
            }
        }
        for (i, &source) in self.data.0.iter().take(n).enumerate() {
            if let Some(j) = source {
                let a = jack(j);
                let b = jack(i + 3);
                let col = glance_color(t, j);
                let mut prev = a;
                for k in 1..=28 {
                    let x = k as f32 / 28.;
                    let y = x * x * (3. - 2. * x);
                    let pos = if stacked {
                        Point::new(a.x + (b.x - a.x) * y, a.y + (b.y - a.y) * x)
                    } else {
                        Point::new(
                            a.x + (b.x - a.x) * x,
                            a.y + (b.y - a.y) * y
                                + (x * TAU * 0.5).sin()
                                    * f.area.height
                                    * if f.small() { 0.32 } else { 0.12 },
                        )
                    };
                    c.draw_line(prev, pos, t.spacing.s1_5, col);
                    prev = pos;
                }
                for o in [a, b] {
                    c.fill_circle(o, t.spacing.s2, col);
                    c.fill_circle(o, t.spacing.s0_5, p.surface);
                }
            }
        }
        if let (Some(cursor), Some(i)) = (self.data.2, f.keys.focused()) {
            let col = glance_color(t, i);
            c.draw_line(jack(i), cursor, t.spacing.s1_5, col);
            c.fill_circle(cursor, t.spacing.s2, col);
        }
    }
}

/// What to do with one track on the caller's audio clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    /// No take yet.
    Empty,
    /// Capture the first pass.
    Record,
    /// Repeat the take.
    Play,
    /// Add another layer.
    Overdub,
    /// Keep the take without playing.
    Stop,
}
impl LoopMode {
    fn word(self) -> &'static str {
        match self {
            Self::Empty => "Record",
            Self::Record => "Recording",
            Self::Play => "Playing",
            Self::Overdub => "Layering",
            Self::Stop => "Stopped",
        }
    }
}
instrument!(
    LoopStation,
    "Loop station",
    "Stack three repeated takes. Touch a ring to record, play, layer and play again.",
    ([LoopMode; 3], [u8; 3]),
    ([LoopMode::Empty; 3], [0; 3])
);
impl LoopStation {
    /// Requested state of each loop.
    pub fn tracks(&self) -> [LoopMode; 3] {
        self.data.0
    }
    /// Restore the modes of three takes.
    #[must_use]
    pub fn with_tracks(mut self, tracks: [LoopMode; 3]) -> Self {
        self.data.0 = tracks;
        self
    }
    /// Fractions of each cycle completed, as whole percentages from the host.
    pub fn set_progress(&mut self, percent: [u8; 3]) {
        self.data.1 = percent.map(|v| v.min(100));
    }
    fn reading(&self) -> String {
        if self.panel.small() {
            self.data.0[0].word().into()
        } else {
            format!(
                "{} takes",
                self.data
                    .0
                    .iter()
                    .filter(|v| **v != LoopMode::Empty)
                    .count()
            )
        }
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let gap = t.spacing.touch_gap;
        let visible = if f.small() {
            1
        } else if f.large() {
            3
        } else {
            2
        };
        for (i, &mode) in self.data.0.iter().take(visible).enumerate() {
            let r = if f.large() {
                row(f.area, i, 3, gap)
            } else if f.small() {
                f.area
            } else {
                column(f.area, i, 2, gap)
            };
            let play = if f.large() {
                section(r, 0., 0., 0.68, 1.)
            } else {
                r
            };
            f.add(
                i,
                play,
                &format!("Loop {}", i + 1),
                Deed::Toggle(!matches!(mode, LoopMode::Empty | LoopMode::Stop)),
            );
            if f.large() && mode != LoopMode::Empty {
                let side = Rect::new(
                    play.right() + gap,
                    r.y,
                    r.right() - play.right() - gap,
                    r.height,
                );
                f.add(
                    i + 3,
                    side,
                    &format!(
                        "{} loop {}",
                        if mode == LoopMode::Stop {
                            "Resume"
                        } else {
                            "Stop"
                        },
                        i + 1
                    ),
                    Deed::Press,
                );
            }
        }
    }
    fn play(&mut self, a: Act) {
        use LoopMode::*;
        if let Act::Press(i) = a {
            let m = &mut self.data.0[i % 3];
            *m = if i >= 3 {
                if *m == Stop { Play } else { Stop }
            } else {
                match m {
                    Empty => Record,
                    Record | Overdub | Stop => Play,
                    Play => Overdub,
                }
            };
        }
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let p = &t.palette;
        for (i, m) in self.data.0.iter().copied().enumerate() {
            let r = f.rect(i);
            if r.is_empty() {
                continue;
            }
            let radius = r.width.min(r.height) * 0.42;
            let o = if f.large() {
                Point::new(r.x + r.height * 0.5, r.center().y)
            } else {
                r.center()
            };
            let col = glance_color(t, [1, 2, 4][i]);
            let progress = self.data.1[i] as f32 / 100.;
            if f.large() {
                round(c, r, t.radii.lg, p.surface.mix(col, 0.07));
            }
            c.fill_circle(o, radius, p.surface_sunken);
            band(c, o, radius, t.spacing.s2, [0., 1.], p.border);
            if m != LoopMode::Empty {
                band(c, o, radius, t.spacing.s2, [0., progress], col);
            }
            for j in 0..16 {
                let pos = on_ring(o, radius, j as f32 / 16.);
                c.fill_circle(
                    pos,
                    if j % 4 == 0 {
                        t.spacing.s0_5
                    } else {
                        t.border_width()
                    },
                    p.muted,
                );
            }
            if m != LoopMode::Empty {
                let head = on_ring(o, radius, progress);
                c.fill_circle(head, t.spacing.s1_5, col);
                c.fill_circle(head, t.spacing.s0_5, p.surface);
            }
            if f.large() {
                caption(
                    c,
                    around(o, radius * 1.6),
                    &format!("{}%", self.data.1[i]),
                    t,
                    p.text,
                );
                let words = Rect::new(r.x + r.height, r.y, r.width - r.height, r.height);
                caption(
                    c,
                    section(words, 0., 0.03, 1., 0.3),
                    &format!("Loop {}", i + 1),
                    t,
                    p.muted,
                );
                text(
                    c,
                    section(words, 0., 0.31, 1., 0.32),
                    m.word(),
                    (t.type_scale.copy, FontWeight::SemiBold),
                    p.text,
                    0.5,
                );
                let next = match m {
                    LoopMode::Empty => "Tap to start",
                    LoopMode::Play => "Add layer",
                    LoopMode::Record | LoopMode::Overdub => "Finish take",
                    LoopMode::Stop => "Resume",
                };
                caption(c, section(words, 0., 0.64, 1., 0.3), next, t, p.muted);
                if f.keys.has(i + 3) {
                    f.button(
                        c,
                        i + 3,
                        if m == LoopMode::Stop {
                            "Resume"
                        } else {
                            "Stop"
                        },
                        false,
                        t,
                    );
                }
            } else if f.small() {
                if matches!(m, LoopMode::Play | LoopMode::Stop) {
                    c.fill_polygon(
                        &[
                            on_ring(o, radius * 0.38, 0.25),
                            on_ring(o, radius * 0.38, 0.58),
                            on_ring(o, radius * 0.38, 0.92),
                        ],
                        col,
                    );
                } else {
                    c.fill_circle(o, radius * 0.28, col);
                }
            } else {
                caption(c, around(o, radius * 1.7), m.word(), t, p.text);
            }
        }
    }
}
