//! Pool sets and a vocabulary flashcard.
use super::*;

/// A swim interval. Both split and stroke count refer to one length.
#[derive(Clone, Debug)]
pub struct SwimSet {
    /// Pool lane number.
    pub lane: u16,
    /// Stroke or drill name.
    pub stroke: String,
    /// Total lengths in this interval.
    pub lengths: u16,
    /// Finished lengths in this set.
    pub completed: u16,
    /// Percent across the current length from the starting wall.
    pub lap_percent: u8,
    /// Stroke key for hue and lane markings. Reuse for the same stroke.
    pub style: usize,
    /// Distance from wall to wall.
    pub pool_metres: u16,
    /// Average seconds for one length.
    pub split_seconds: u16,
    /// Average strokes for one length.
    pub strokes: u16,
}
impl SwimSet {
    fn distance(&self) -> u64 {
        u64::from(self.pool_metres) * u64::from(self.lengths)
    }
}
fn swimmer(f: &mut Field<'_, '_>, ink: Tones<'_>) {
    let white = ink.white();
    let deep = tone(ink, 0, 0.33);
    // A swimmer and the wake behind the kick.
    for side in [-1., 1.] {
        for i in 0..4 {
            let x = -45. + i as f32 * 11.;
            f.line(
                (x, 50. + side * (10. - i as f32)),
                (x + 6., 50. + side * 7.),
                1.3,
                white,
            );
        }
    }
    let skin = tone(ink, 1, 0.81);
    f.fill(
        "M-19 44 Q-32 41 -43 46 L-54 45 Q-58 47 -54 49 L-21 49 Z",
        skin,
    );
    f.fill(
        "M-21 50 L-38 52 L-48 51 Q-53 54 -49 55 Q-33 59 -19 54 Z",
        skin,
    );
    f.fill("M-24 45 Q-5 39 10 41 L16 51 L5 58 L-25 54 Z", deep);
    f.fill("M-2 43 Q12 32 19 44 L18 55 Q14 65 -4 55 Z", skin);
    f.line((12., 42.), (31., 39.), 5., skin);
    f.line((31., 39.), (47., 42.), 4., skin);
    f.line((12., 57.), (2., 65.), 5., skin);
    f.line((2., 65.), (-14., 61.), 4., skin);
    f.dot(20., 50., 7., white);
}

face!(
    SwimSession,
    SwimSet,
    Browse,
    "Compare sets and follow progress across the current length."
);
impl SwimSession {
    fn best(&self) -> Option<usize> {
        self.readings
            .iter()
            .enumerate()
            .filter(|(_, v)| v.completed > 0 && v.split_seconds > 0 && v.pool_metres > 0)
            .min_by_key(|(_, v)| u64::from(v.split_seconds) * 1000000 / u64::from(v.pool_metres))
            .map(|(i, _)| i)
    }
    fn pool(&self) -> Rect {
        left(self.picture, self.picture.width * 0.65)
    }
    fn lanes(&self, t: &Theme) -> Rect {
        let r = self.picture;
        let h = line(t) * 2.5;
        Rect::new(
            r.x,
            r.y + h,
            r.width,
            (r.height - h - line(t) - t.spacing.s3).clamp(0., r.width * 0.79),
        )
    }
}
impl Face for SwimSession {
    fn summary(&self) -> String {
        let v = &self.readings[self.index];
        let best = self.best().map_or_else(String::new, |i| {
            format!(
                "Best split {} s, {}",
                self.readings[i].split_seconds, self.readings[i].stroke
            )
        });
        format!(
            "{} · Lane {}, {} of {} lengths of {} m, {}% across, {} seconds, {} strokes. {best}",
            v.stroke,
            v.lane,
            v.completed,
            v.lengths,
            v.pool_metres,
            v.lap_percent.min(100),
            v.split_seconds,
            v.strokes
        )
    }
    fn refresh(&mut self) {
        self.state.drag = None;
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        self.picture = room(&self.card, ctx.theme);
        let summary = self.summary();
        let hit = if self.large() {
            self.lanes(ctx.theme)
        } else {
            self.picture
        };
        self.state.track = if self.large() {
            hit
        } else {
            let strip = if self.small() { hit } else { self.pool() };
            let width = strip
                .width
                .min(self.readings.len() as f32 * ctx.theme.spacing.s3);
            Rect::new(
                strip.center().x - width * 0.5,
                hit.bottom() - ctx.theme.control_heights.touch,
                width,
                ctx.theme.control_heights.touch,
            )
        };
        self.state.bind(
            &mut self.controls,
            "Swim set",
            hit,
            (self.index, self.readings.len()),
            summary,
            ctx.theme,
        );
    }
    fn act(&mut self, a: Act) {
        let r = self.controls.rect(0);
        let n = self.readings.len();
        let area = self.state.track;
        let lanes = self.large();
        if let Some(i) = self.state.choice(a, r, self.index, n, |p| {
            if !lanes && !area.contains_half_open(p) {
                return None;
            }
            let fraction = if lanes {
                (p.y - area.y) / area.height
            } else {
                (p.x - area.x) / area.width
            };
            Some((fraction * n as f32) as usize)
        }) {
            self.index = i;
            self.change = Some(i);
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let ink = Tones::new(t, &self.card);
        let l = line(t);
        let r = self.picture;
        let v = &self.readings[self.index];
        let n = self.readings.len();
        let color = |a: &SwimSet| {
            ink.state
                .tint(crate::glance_color(t, [0, 2, 6, 1][a.style % 4]), t)
        };
        if self.large() {
            let lanes = self.lanes(t);
            let total: u64 = self.readings.iter().map(SwimSet::distance).sum();
            let max = self
                .readings
                .iter()
                .map(SwimSet::distance)
                .max()
                .unwrap_or(1)
                .max(1);
            let header = top(r, l * 2.2);
            strong(
                c,
                left(header, r.width * 0.47),
                &format!("{total} m"),
                t,
                0.,
            );
            note(c, right(header, r.width * 0.53), &self.name, t, 1.);
            let best = self.best();
            for (i, set) in self.readings.iter().enumerate() {
                let cell = row(lanes, i, n, 0.);
                let a = color(set);
                if cell.height > l + s.s2 {
                    let head = top(cell, l);
                    text(
                        c,
                        t,
                        left(head, r.width * 0.47),
                        &set.stroke,
                        (t.type_scale.label, FontWeight::SemiBold),
                        p.text,
                        0.,
                    );
                    note(
                        c,
                        right(head, r.width * 0.53),
                        &format!("{} m · {} s", set.distance(), set.split_seconds),
                        t,
                        1.,
                    );
                }
                let y = cell.bottom() - cell.height * 0.32;
                let h = (cell.height * 0.34).min(s.s5);
                let bar = Rect::new(
                    r.x,
                    y - h * 0.5,
                    (r.width - s.s6).max(0.) * set.distance() as f32 / max as f32,
                    h,
                );
                let round = CornerRadii::all(t.radii.sm.min(h / 2.));
                // Pool ropes above and below each set use the same scale.
                if h >= s.s3 {
                    for y in [bar.y, bar.bottom()] {
                        let mut x = r.x + s.s0_5;
                        while x < bar.right() {
                            c.fill_circle(Point::new(x, y), s.s0_5, a);
                            x += s.s2;
                        }
                    }
                }
                c.fill_rounded_rect(bar, round, a);
                let pen = ink_on(a, t);
                let mut x = r.x + s.s2;
                while x + s.s1 < bar.right() {
                    match set.style % 3 {
                        0 => c.draw_line(
                            Point::new(x, y),
                            Point::new(x + s.s1, y),
                            t.input_border_width(),
                            pen,
                        ),
                        1 => c.fill_circle(Point::new(x, y), h * 0.12, pen),
                        _ => c.draw_line(
                            Point::new(x, y + h * 0.22),
                            Point::new(x + s.s1, y - h * 0.22),
                            t.input_border_width(),
                            pen,
                        ),
                    }
                    x += s.s4;
                }
                if i == self.index {
                    c.stroke_rounded_rect(bar, round, t.focus_width, p.text);
                }
                if best == Some(i) && h >= s.s3 {
                    let x = (bar.right() + s.s1).min(r.right() - h);
                    draw_icon(
                        c,
                        Rect::new(x, bar.y, h, h),
                        IconName::Star,
                        t.input_border_width(),
                        p.text,
                    );
                }
            }
            if let Some(i) = best {
                let b = &self.readings[i];
                strong(
                    c,
                    bottom(r, l + s.s2),
                    &format!("Best split  {} · {} s", b.stroke, b.split_seconds),
                    t,
                    0.,
                );
            }
            return;
        }
        let foot = bottom(self.state.track, s.s3);
        dots(c, foot, self.index, n, t);
        let area = top(r, r.height - foot.height);
        let a = color(v);
        if self.small() {
            note(c, top(area, l), &v.stroke, t, 0.5);
            strong(
                c,
                Rect::new(r.x, r.y + l, r.width, (area.height - l) * 0.56),
                &format!("{} / {}", v.completed, v.lengths),
                t,
                0.5,
            );
            let y = area.bottom() - l - s.s2;
            c.draw_line(
                Point::new(r.x, y),
                Point::new(r.right(), y),
                s.s0_5,
                p.muted,
            );
            let pitch = r.width / f32::from(v.lengths.max(1));
            for i in 0..v.lengths {
                let o = Point::new(r.x + pitch * (f32::from(i) + 0.5), y);
                let d = (pitch * 0.43).min(s.s1_5);
                c.fill_circle(o, d, if i < v.completed { a } else { p.muted });
                if i >= v.completed {
                    c.fill_circle(o, d * 0.6, p.surface);
                }
            }
            note(
                c,
                bottom(area, l),
                &format!("{} m lengths", v.pool_metres),
                t,
                0.5,
            );
        } else {
            let head = top(area, l * 1.6);
            value(c, left(head, r.width * 0.51), &v.stroke, t, 0.);
            note(
                c,
                right(head, r.width * 0.49),
                &format!("Lane {}", v.lane),
                t,
                1.,
            );
            let lane = Rect::new(
                r.x,
                head.bottom() + s.s1,
                self.pool().width,
                (area.height - head.height - s.s2).max(0.),
            );
            let pace = right(area, r.width * 0.32);
            let pace = bottom(pace, lane.height);
            strong(
                c,
                top(pace, pace.height * 0.6),
                &format!("{} s", v.split_seconds),
                t,
                0.5,
            );
            note(
                c,
                bottom(pace, pace.height * 0.4),
                &format!("per {} m", v.pool_metres),
                t,
                0.5,
            );
            let progress = if v.completed >= v.lengths {
                1.
            } else {
                f32::from(v.lap_percent.min(100)) / 100.
            };
            let round = CornerRadii::all(t.radii.md);
            c.fill_rounded_rect(lane, round, tone(ink, 0, 0.43));
            c.push_clip(left(lane, lane.width * progress));
            c.fill_rounded_rect(lane, round, tone(ink, 2, 0.63));
            c.pop_clip();
            for y in [lane.y + s.s1, lane.bottom() - s.s1] {
                for i in 0..20 {
                    let x = lane.x + lane.width * (i as f32 + 0.5) / 20.;
                    c.fill_circle(
                        Point::new(x, y),
                        s.s0_5,
                        if i % 2 == 0 { ink.white() } else { a },
                    );
                }
            }
            let scale = (lane.height / 54.).min(lane.width / 220.);
            let x = lane.x + scale * 59. + (lane.width - 110. * scale) * progress;
            swimmer(
                &mut Field {
                    c,
                    scale,
                    o: Point::new(x, lane.center().y - 50. * scale),
                },
                ink,
            );
        }
    }
}

/// A daily prompt. Put the current word first, followed by the rest of this week.
#[derive(Clone, Debug)]
pub struct StudyWord {
    /// Day label.
    pub day: String,
    /// Word in the language being studied.
    pub word: String,
    /// Pronunciation in the caller's preferred notation.
    pub sound: String,
    /// Answer on the reverse.
    pub meaning: String,
    /// A sentence using the word.
    pub example: String,
    /// Consecutive days of study.
    pub streak: u32,
}
#[derive(Default)]
struct Turn {
    back: bool,
    progress: f32,
}
face!(
    DailyWord,
    StudyWord,
    Turn,
    "Practise today's word, turn it over, and revisit this week's vocabulary."
);
impl Face for DailyWord {
    fn summary(&self) -> String {
        let v = &self.readings[self.index];
        let answer = if self.state.back {
            v.meaning.as_str()
        } else {
            ""
        };
        let mut words = spoken([
            &*v.word,
            &v.sound,
            &v.example,
            answer,
            &format!("{} day streak", v.streak),
        ]);
        if self.large() {
            for other in &self.readings {
                words.push_str(&format!(", {} {}", other.day, other.word));
            }
        }
        words
    }
    fn refresh(&mut self) {
        self.state = Turn::default();
    }
    fn moving(&self) -> bool {
        self.state.progress != if self.state.back { 1. } else { 0. }
    }
    fn settle(&mut self) {
        self.state.progress = if self.state.back { 1. } else { 0. };
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.progress = (self.state.progress
            + if self.state.back {
                dt / self.duration
            } else {
                -dt / self.duration
            })
        .clamp(0., 1.);
        true
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        self.picture = room(&self.card, ctx.theme);
        if self.large() {
            self.picture.height *= 0.48;
        }
        self.controls
            .add(0, self.picture, "Turn card", Deed::Press, true);
    }
    fn act(&mut self, a: Act) {
        if matches!(a, Act::Press(0)) {
            self.state.back = !self.state.back;
            if self.duration == 0. {
                self.settle();
            }
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let l = line(t);
        let ink = Tones::new(t, &self.card);
        let v = &self.readings[self.index];
        let r = self.picture;
        let k = (self.state.progress * 2. - 1.).abs();
        let back = self.state.progress >= 0.5;
        let paper = if back {
            tone(ink, 2, 0.65)
        } else {
            tone(ink, 6, 0.72)
        };
        let leaf = r.inset(Insets::symmetric(r.width * (1. - k) * 0.49, 0.));
        if self.large() || back {
            c.fill_rounded_rect(
                leaf,
                CornerRadii::all(t.radii.lg),
                p.surface.mix(paper, 0.13),
            );
        }
        c.push_clip(leaf);
        let small = self.small();
        let r = if self.large() {
            r.inset(Insets::symmetric(0., s.s2))
        } else {
            r
        };
        let info = top(r, l + s.s1);
        let streak = format!("{} days", v.streak);
        if small {
            note(c, info, &self.name, t, 0.5);
        } else {
            let inset = if self.large() {
                info.inset(Insets::symmetric(s.s3, 0.))
            } else {
                info
            };
            note(
                c,
                left(inset, inset.width * 0.55),
                &format!("{} · {}", self.name, v.day),
                t,
                0.,
            );
            note(c, right(inset, inset.width * 0.44), &streak, t, 1.);
        }
        let main = if back { &v.meaning } else { &v.word };
        let foot = if small {
            l + s.s2
        } else if self.large() {
            2. * l + s.s1
        } else {
            2. * l + s.s2
        };
        let middle = Rect::new(
            r.x,
            info.bottom(),
            r.width,
            (r.height - info.height - foot).max(l),
        );
        strong(c, middle, main, t, 0.5);
        if !small {
            let lower = bottom(r, foot);
            note(
                c,
                top(lower, l),
                if back { &v.word } else { &v.sound },
                t,
                0.5,
            );
            text(
                c,
                t,
                Rect::new(r.x, lower.y + l, r.width, l + s.s1),
                &v.example,
                (t.type_scale.copy, FontWeight::Medium),
                p.text,
                0.5,
            );
        } else {
            note(c, bottom(r, l), &streak, t, 0.5);
            let width = r.width.min(s.s4 * 7.);
            let d = width / 7.;
            for day in 0..7 {
                let x = r.center().x - width / 2. + day as f32 * d;
                let y = r.bottom() - l - s.s1;
                c.draw_line(
                    Point::new(x + s.s0_5, y),
                    Point::new(x + d - s.s0_5, y),
                    s.s1,
                    if day < v.streak { paper } else { p.border },
                );
            }
        }
        c.pop_clip();
        if self.large() {
            let whole = room(&self.card, t);
            let caption = Rect::new(whole.x, self.picture.bottom() + s.s1, r.width, l + s.s2);
            note(c, left(caption, r.width * 0.5), "This week", t, 0.);
            note(c, right(caption, r.width * 0.5), "Turn card ↻", t, 1.);
            let rest = bottom(whole, whole.bottom() - caption.bottom());
            let n = self.readings.len();
            let cols = if rest.height / (n as f32) < l { 2 } else { 1 };
            for (i, word) in self.readings.iter().enumerate() {
                let cell = row(
                    column(rest, i % cols, cols, s.s2),
                    i / cols,
                    n.div_ceil(cols),
                    0.,
                );
                let width = cell.width.min(l * 2.3);
                note(c, left(cell, width), &word.day, t, 0.);
                let area = right(cell, cell.width - width);
                text(
                    c,
                    t,
                    area,
                    &word.word,
                    (t.type_scale.copy, FontWeight::SemiBold),
                    if i == self.index {
                        p.accent_ink
                    } else {
                        p.text
                    },
                    0.,
                );
                if i == self.index {
                    draw_icon(
                        c,
                        right(cell, s.s4),
                        IconName::Book,
                        t.input_border_width(),
                        p.text,
                    );
                }
            }
        }
    }
}
