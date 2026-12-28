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
        let ink = Tones::new(t, &f.card);
        plate(c, f.area, ink);
        let black = ink.night();
        let white = ink.white();
        let label = ink_on(ink.steel(0.48), t);
        let size = if stacked { t.spacing.s3 } else { t.spacing.s4 };
        for x in [0.034, 0.966] {
            for y in [0.052, 0.948] {
                screw(c, at(f.area, x, y), size * 0.22, ink);
            }
        }
        let screen = |c: &mut Canvas<'_>, r: Rect, source: usize| {
            round(c, r, t.radii.xs, black);
            let rect = section(r, 0.09, 0.18, 0.82, 0.64);
            let color = ink.of(source, [0.8; 2], 0.15);
            let path = std::array::from_fn::<_, 33, _>(|k| {
                let x = k as f32 / 32.;
                let y = match source {
                    0 => (x * TAU * 2.).sin(),
                    1 => {
                        if (k / 8) % 2 == 0 {
                            -1.
                        } else {
                            1.
                        }
                    }
                    _ => {
                        // Stable noise when the panel repaints.
                        let h = (k as u32).wrapping_mul(0x9e3779b9);
                        (h ^ (h >> 13)).wrapping_mul(0x85ebca6b) as f32 / u32::MAX as f32 * 2. - 1.
                    }
                };
                at(rect, x, 0.5 + 0.46 * y)
            });
            if source == 1 {
                for i in 0..4 {
                    let a = path[i * 8];
                    let b = Point::new(path[(i + 1) * 8].x, a.y);
                    c.draw_line(a, b, t.input_border_width(), color);
                    if i < 3 {
                        c.draw_line(b, path[(i + 1) * 8], t.input_border_width(), color);
                    }
                }
            } else {
                for pair in path.windows(2) {
                    c.draw_line(pair[0], pair[1], t.input_border_width(), color);
                }
            }
        };
        for i in 0..n {
            if f.small() {
                if let Some(src) = self.data.0[0] {
                    screen(c, section(f.area, 0.24, 0.09, 0.52, 0.23), src);
                } else {
                    caption(c, section(f.area, 0., 0.04, 1., 0.24), "Connect", t, label);
                }
            } else if stacked {
                caption(
                    c,
                    section(f.rect(i), 0., 0., 1., 0.47),
                    SOURCES[i],
                    t,
                    label,
                );
                caption(
                    c,
                    section(f.rect(i + 3), 0., 0.54, 1., 0.46),
                    INPUTS[i],
                    t,
                    label,
                );
            } else {
                let r = f.rect(i);
                screen(c, section(r, 0.11, 0.24, 0.48, 0.3), i);
                caption(c, section(r, 0., 0.56, 0.7, 0.3), SOURCES[i], t, label);
                let r = f.rect(i + 3);
                let o = at(r, 0.65, 0.36);
                for j in 0..9 {
                    let a = (j as f32 - 4.) * 0.09;
                    c.draw_line(
                        on_ring(o, size * 1.04, a),
                        on_ring(o, size * 1.19, a),
                        t.border_width(),
                        label,
                    );
                }
                hub(c, o, size * 0.93, ink, black);
                let a = self.data.0[i].map_or(-0.36, |k| k as f32 * 0.22 - 0.11);
                c.draw_line(
                    on_ring(o, size * 0.24, a),
                    on_ring(o, size * 0.69, a),
                    t.spacing.s0_5,
                    white,
                );
                caption(c, section(r, 0.3, 0.61, 0.7, 0.32), INPUTS[i], t, label);
            }
            for j in [i, i + 3] {
                let o = jack(j);
                let nut = std::array::from_fn::<_, 6, _>(|k| on_ring(o, size, k as f32 / 6.));
                c.fill_polygon(
                    &nut,
                    if self.data.1 == Some(j) {
                        p.accent
                    } else {
                        white.mix(black, 0.24)
                    },
                );
                hub(c, o, size * 0.8, ink, black);
                if self.data.1 == Some(j) {
                    c.fill_circle(o, size * 0.32, p.accent);
                }
            }
        }
        let cable = |c: &mut Canvas<'_>, a: Point, b: Point, j: usize| {
            let path = std::array::from_fn::<_, 25, _>(|k| {
                let x = k as f32 / 24.;
                let y = x * x * (3. - 2. * x);
                let sag = (x * TAU * 0.5).sin();
                if stacked {
                    Point::new(
                        a.x + (b.x - a.x) * y + sag * size * 0.5,
                        a.y + (b.y - a.y) * x,
                    )
                } else {
                    Point::new(
                        a.x + (b.x - a.x) * x,
                        a.y + (b.y - a.y) * y
                            + sag * f.area.height * if f.small() { 0.36 } else { 0.122 },
                    )
                }
            });
            let col = ink.of(j, [0.68, 0.76], 0.18);
            let w = if stacked {
                t.spacing.s1_5
            } else {
                t.spacing.s2
            };
            ribbon(c, &path, w * 1.28, w * 0.58, black.with_alpha(0.47));
            ribbon(c, &path, w, 0., col.mix(black, 0.48));
            ribbon(c, &path, w * 0.77, -w * 0.09, col);
            ribbon(c, &path, w * 0.18, -w * 0.26, white.with_alpha(0.57));
            for o in [a, b] {
                c.fill_circle(o, w * 1.18, col.mix(black, 0.4));
                c.fill_circle(shift(o, 0., -w * 0.16), w * 0.96, col);
                c.fill_circle(shift(o, -w * 0.26, -w * 0.54), w * 0.23, white);
            }
        };
        for (i, &source) in self.data.0.iter().take(n).enumerate() {
            if let Some(j) = source {
                cable(c, jack(j), jack(i + 3), j);
            }
        }
        if let (Some(cursor), Some(i)) = (self.data.2, f.keys.focused()) {
            cable(c, jack(i), cursor, i);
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
            if f.large() && i > 0 {
                c.draw_line(at(r, 0., 0.), at(r, 1., 0.), t.border_width(), p.border);
            }
            let ink = Tones::new(t, &f.card);
            c.fill_circle(
                shift(o, 0., t.spacing.s0_5),
                radius + t.spacing.s1,
                ink.night().with_alpha(0.24),
            );
            c.fill_circle(o, radius, p.surface_sunken);
            c.fill_circle(o, radius - t.spacing.s1_5, p.surface.mix(col, 0.08));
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
                    t,
                    section(words, 0., 0.31, 1., 0.32),
                    m.word(),
                    (t.type_scale.copy, FontWeight::Medium),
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
