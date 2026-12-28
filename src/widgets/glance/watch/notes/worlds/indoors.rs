//! Still life in the kitchen and by the fire.
use super::*;

/// A starter jar with a band at the original level and a history of the rise.
pub type StarterRise = WorldLog<StarterSample>;
/// One reading since the starter was fed.
#[derive(Clone, Copy, Debug)]
pub struct StarterSample {
    /// Height as a percentage of the freshly fed height (100 at feeding).
    pub height: u16,
    /// Jar temperature in degrees Celsius.
    pub temperature: i16,
}

impl Subject for StarterSample {
    const NAME: &'static str = "Sourdough";
    const METRIC: &'static str = "Starter height";
    fn value(&self) -> String {
        format!("{}%", self.height)
    }
    fn detail(&self) -> String {
        format!("Jar {} °C", self.temperature)
    }
    fn context(&self, log: &StarterRise) -> String {
        format!(
            "{} since feeding, {}",
            elapsed(log.minute()),
            self.trend(log)
        )
    }
    fn track(r: Rect) -> Rect {
        area(r, [55., 34., 39., 47.])
    }
    fn paint(&self, log: &StarterRise, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let size = log.card.size();
        let large = size == GlanceSize::Large;
        let peak = log
            .data
            .iter()
            .map(|(_, v)| v.height)
            .max()
            .unwrap_or(self.height);
        let sky = i.of(2, [0.89, 0.29], 0.047);
        let base = i.of(3, [0.94, 0.34], 0.058);
        let wood = i.of(1, [0.32, 0.28], 0.072);
        let ink = Lettering::new(r, i, sky);
        let shelf = Lettering::new(r, i, wood);
        wash(c, r, sky, base, false);
        let board = area(
            r,
            match size {
                GlanceSize::Small => [0., 72., 100., 28.],
                GlanceSize::Medium => [0., 77., 100., 23.],
                GlanceSize::Large => [0., 86., 100., 14.],
            },
        );
        c.fill_rect(board, wood);
        let jar = area(
            r,
            match size {
                GlanceSize::Small => [0., 1., 100., 75.],
                GlanceSize::Medium => [0., 1., 40., 80.],
                GlanceSize::Large => [1., 17., 49., 70.],
            },
        );
        let unit = 62. / f32::from(peak.max(300));
        c.push_clip(jar);
        self.glass(
            &mut Field::new(c, jar, 100.),
            i,
            unit,
            !large || jar.width > jar.height,
        );
        c.pop_clip();
        let clock = format!("{} since feeding", elapsed(log.minute()));
        let reading = self.value();
        match size {
            GlanceSize::Small => {
                shelf.big(c, [5., 73., 90., 26.], &reading, 0.5);
            }
            GlanceSize::Medium => {
                ink.say(c, [42., 5., 54., 18.], "Starter height", 0.);
                ink.big(c, [42., 23., 54., 34.], &reading, 0.);
                ink.say(c, [42., 55., 54., 19.], self.trend(log), 0.);
                shelf.say(c, [4., 79., 57., 19.], &clock, 0.);
                shelf.say(c, [62., 79., 34., 19.], &self.detail(), 1.);
            }
            GlanceSize::Large => {
                ink.big(c, [5., 3., 47., 14.], &reading, 0.);
                ink.say(c, [53., 4., 42., 6.], self.trend(log), 1.);
                ink.say(c, [53., 10., 42., 6.], &format!("Peak {peak}%"), 1.);
                let t = i.t;
                let track = log.browse.track;
                let y = |amount: u16| jar.y + jar.height * (89. - f32::from(amount) * unit) / 100.;
                let marker = i.of(7, [0.46, 0.82], 0.12);
                let accent = i.of(1, [0.41, 0.86], 0.10);
                let start = jar.center().x + jar.height * 0.28;
                for amount in [100, 200, 300] {
                    let color = if amount == 100 {
                        marker
                    } else {
                        ink.ink.with_alpha(0.28)
                    };
                    c.draw_line(
                        Point::new(start, y(amount)),
                        Point::new(track.right(), y(amount)),
                        t.border_width(),
                        color,
                    );
                }
                let mut previous = None;
                for (j, (_, sample)) in log.data.iter().enumerate() {
                    let point = Point::new(log.x(j), y(sample.height));
                    if let Some(p) = previous {
                        c.draw_line(p, point, t.spacing.s0_5, accent);
                    }
                    c.fill_circle(point, t.spacing.s0_5, accent);
                    previous = Some(point);
                }
                cursor(
                    c,
                    Point::new(log.x(log.index), y(self.height)),
                    t,
                    ink.ink,
                    sky,
                );
                let scale = area(r, [52., 77., 44., 7.]);
                let label = Lettering { r: scale, ..ink };

                label.say(c, [0., 0., 100., 100.], "Band at 100%", 0.5);
                shelf.say(c, [5., 86., 57., 14.], &clock, 0.);
                shelf.say(c, [63., 86., 32., 14.], &self.detail(), 1.);
            }
        }
    }
}
impl StarterSample {
    fn trend(&self, log: &StarterRise) -> &'static str {
        let prior = &log.data[..log.index];
        if prior.iter().any(|(_, v)| v.height > self.height) {
            "Past peak"
        } else if let Some(p) = log.previous() {
            if p.height < self.height {
                "Rising"
            } else {
                "Level"
            }
        } else {
            "First reading"
        }
    }
    fn glass(&self, f: &mut Field<'_, '_>, i: Tones<'_>, unit: f32, wheat: bool) {
        let (cream, amber, brown, glass) = (
            tone(i, 3, 0.96),
            tone(i, 1, 0.77),
            tone(i, 1, 0.39),
            i.of(2, [0.52, 0.84], 0.046),
        );
        if wheat {
            // Two ears of grain leaning towards the jar.
            for (x, sign) in [(-36., -1.), (36., 1.)] {
                for k in 0..2 {
                    let tilt = sign * (0.18 + k as f32 * 0.42);
                    let (a, b) = (-tilt.sin(), tilt.cos());
                    let at = |h: f32| (x - a * h, 84. - b * h);
                    f.line(at(0.), at(62.), 1., amber);
                    for j in 0..6 {
                        for d in [-1., 1.] {
                            f.stamp(
                                "M0 0 Q-5 -6 0 -10 Q5 -6 0 0",
                                at(32. + j as f32 * 5.),
                                [tilt + d * 0.58, 0.92],
                                if d > 0. { cream } else { amber },
                            );
                        }
                    }
                }
            }
        }
        f.rect([-27., 14., 54., 79.], 10., glass);
        f.rect([-25., 16., 50., 75.], 9., i.of(2, [0.72, 0.43], 0.055));
        let h = f32::from(self.height) * unit;
        let y = 89. - h;
        if h > 0. {
            f.rect([-23., y, 46., h], 6., amber);
            f.rect([-23., y, 46., h.min(8.)], 4., cream);
            for j in 0..54 {
                let x = (j * 17 % 39) as f32 - 19.;
                let by = 84. - (j * 31 % 57) as f32;
                if by > y + 9. {
                    let r = 0.7 + (j % 5) as f32 * 0.35;
                    f.dot(x, by, r, brown.with_alpha(0.47));
                    f.dot(x, by + 0.7, r * 0.75, cream.with_alpha(0.52));
                }
            }
        }
        f.rect([-22., 23., 3., 58.], 1.5, i.white().with_alpha(0.58));
        f.rect([19., 26., 1.5, 54.], 0.75, cream.with_alpha(0.5));

        for j in 0..=12 {
            let y = 89. - j as f32 * 25. * unit;
            let len = if j % 4 == 0 { 9. } else { 4. };
            f.line((23. - len, y), (23., y), 0.85, brown);
        }
        f.line((-21., 89.), (21., 89.), 0.85, brown);
        f.rect(
            [-28., 88. - 100. * unit, 56., 2.],
            1.,
            i.of(7, [0.49, 0.51], 0.14),
        );
        f.fill(
            "M-29 19 L-22 6 H22 L29 19 Q23 26 14 21 Q8 26 0 22 Q-9 26 -15 21 Q-22 26 -29 19",
            cream,
        );
        for j in -3..=3 {
            let x = j as f32 * 6.;
            f.line((x, 7.), (x * 1.2, 20.), 2., amber.with_alpha(0.54));
        }
        f.rect([-26., 12., 52., 3.], 1.5, brown);
    }
}

/// A fireplace with flue temperature, flame height and session history.
pub type Hearth = WorldLog<HearthSample>;
/// A fireplace observation.
#[derive(Clone, Copy, Debug)]
pub struct HearthSample {
    /// Flue temperature in degrees Celsius.
    pub temperature: i16,
    /// Visible flame height in centimetres, zero when extinguished.
    pub flame_cm: u16,
}
impl Subject for HearthSample {
    const NAME: &'static str = "Fireplace";
    const METRIC: &'static str = "Flue heat";
    fn value(&self) -> String {
        format!("{} °C", self.temperature)
    }
    fn detail(&self) -> String {
        format!("Flame {} cm", self.flame_cm)
    }
    fn active(&self) -> bool {
        self.flame_cm > 0
    }
    fn context(&self, log: &Hearth) -> String {
        format!(
            "{} into burn, {}, {}",
            elapsed(log.minute()),
            self.condition(log),
            log.reminder()
        )
    }
    fn track(r: Rect) -> Rect {
        area(r, [6., 77., 88., 14.])
    }
    fn paint(&self, log: &Hearth, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let size = log.card.size();
        let large = size == GlanceSize::Large;
        let small = size == GlanceSize::Small;
        let coal = i.night();
        let brick = i.of(7, [0.33, 0.25], 0.074);
        let scarlet = i.of(7, [0.48, 0.42], 0.145);
        let gold = tone(i, 3, 0.94);
        let ember = tone(i, 1, 0.78);
        let strength = (self.flame_cm as f32 / 40.).min(1.);
        let ink = Lettering::new(r, i, coal);
        wash(c, r, coal, brick.mix(scarlet, strength), false);
        let mut f = Field::new(c, r, if large { 168. } else { 100. });
        for j in 0..13 {
            for k in -6..=6 {
                let x = k as f32 * 36. + (j % 2) as f32 * 18.;
                f.rect(
                    [x - 17., j as f32 * 14., 34., 12.],
                    2.,
                    brick.with_alpha(0.39),
                );
            }
        }
        let hearth = area(
            r,
            match size {
                GlanceSize::Large => [14., 20., 86., 49.],
                GlanceSize::Medium => [53., 6., 47., 94.],
                GlanceSize::Small => [9., 26., 91., 74.],
            },
        );
        bloom(
            c,
            area(hearth, [-2., -5., 104., 131.]),
            tone(i, 7, 0.61),
            strength * 0.74,
        );
        c.fill_rect(
            bottom(r, r.bottom() - (hearth.y + hearth.height * 0.84)),
            coal,
        );
        bloom(c, area(hearth, [4., 75., 92., 22.]), ember, strength * 0.52);
        let phase = if log.running() { log.phase } else { 0. };
        c.push_clip(hearth);
        self.burn(&mut Field::new(c, hearth, 100.), i, phase, strength);
        c.pop_clip();
        let temperature = self.value();
        let gauge = area(
            r,
            match size {
                GlanceSize::Large => [7., 27., 5., 34.],
                GlanceSize::Medium => [50., 12., 4., 72.],
                GlanceSize::Small => [9., 32., 6., 54.],
            },
        );
        let (mut low, mut high) = (0., 1.);
        for (_, v) in &log.data {
            low = f32::min(low, v.temperature.into());
            high = f32::max(high, v.temperature.into());
        }
        if let Some((a, b)) = log.flue {
            low = low.min(a.into());
            high = high.max(b.into());
        }
        let y = |v: i16| gauge.bottom() - gauge.height * (f32::from(v) - low) / (high - low);
        let t = i.t;
        let x = gauge.center().x;
        let p = |y| Point::new(x, y);
        c.draw_line(
            p(gauge.y),
            p(gauge.bottom()),
            gauge.width,
            ink.ink.with_alpha(0.35),
        );
        if let Some((a, b)) = log.flue {
            c.draw_line(p(y(a)), p(y(b)), gauge.width, gold);
            for v in [a, b] {
                c.draw_line(
                    Point::new(gauge.x, y(v)),
                    Point::new(gauge.right(), y(v)),
                    t.spacing.s0_5,
                    ink.ink,
                );
            }
        }
        let level = y(self.temperature);
        c.draw_line(p(gauge.bottom()), p(level), gauge.width * 0.40, scarlet);
        c.fill_circle(p(gauge.bottom()), gauge.width * 0.76, ember);
        cursor(c, p(level), t, ink.ink, coal);
        let clock = format!("{} into burn", elapsed(log.minute()));
        let caption = self.condition(log);
        let reminder = log.reminder();
        if small {
            ink.big(c, [4., 2., 92., 24.], &temperature, 0.5);
        } else if large {
            ink.big(c, [5., 2., 90., 14.], &temperature, 0.5);
            ink.say(c, [5., 16., 90., 7.], &caption, 0.5);
            let track = log.browse.track;
            let pt = |j: usize| {
                let v = f32::from(log.data[j].1.temperature);
                Point::new(
                    log.x(j),
                    track.bottom() - track.height * (v - low) / (high - low),
                )
            };
            for j in 0..log.data.len() {
                let point = pt(j);
                if j > 0 {
                    c.draw_line(pt(j - 1), point, t.spacing.s0_5, ember);
                }
                let mut f = Field {
                    c,
                    o: point,
                    scale: 1.,
                };
                f.light((0., 0.), [t.spacing.s3; 2], ember, 0.8);
                f.dot(0., 0., t.spacing.s0_5, gold);
            }
            cursor(c, pt(log.index), t, ink.ink, coal);
            ink.say(c, [4., 68., 41., 7.], &self.detail(), 0.);
            ink.say(c, [46., 68., 50., 7.], &clock, 1.);
            ink.say(c, [5., 93., 90., 6.], &reminder, 0.5);
        } else {
            ink.big(c, [3., 6., 43., 29.], &temperature, 0.);
            ink.say(c, [3., 37., 43., 16.], &caption, 0.);
            ink.say(c, [3., 55., 43., 16.], &clock, 0.);
            ink.say(
                c,
                [3., 71., 43., 14.],
                &if reminder.is_empty() {
                    self.detail()
                } else {
                    reminder
                },
                0.,
            );
        }
    }
}
impl Hearth {
    /// Set the caller's inclusive flue temperature range in degrees Celsius.
    /// Without a range the display makes no judgement about the temperature.
    #[must_use]
    pub fn with_flue_range(mut self, min: i16, max: i16) -> Self {
        self.flue = (min < max).then_some((min, max));
        self
    }
    /// Set an optional wood reminder, in elapsed minutes from ignition.
    /// Only the current live reading can show a reminder.
    pub fn set_refuel_at(&mut self, minute: Option<u32>) {
        self.refuel = minute;
    }
    fn reminder(&self) -> String {
        if self.minute() != self.now
            || !self.card.state().is_live()
            || !self.data[self.index].1.active()
        {
            return String::new();
        }
        match self.refuel {
            Some(m) if m > self.now => format!("Wood in {}", elapsed(m - self.now)),
            Some(_) => "Add wood".into(),
            None => String::new(),
        }
    }
}
impl HearthSample {
    fn condition(&self, log: &Hearth) -> String {
        match log.flue {
            Some((a, b)) => {
                let state = if self.temperature < a {
                    "Too cold"
                } else if self.temperature > b {
                    "Too hot"
                } else {
                    "In range"
                };
                if log.card.size() == GlanceSize::Large {
                    format!("{state} · {a}–{b} °C")
                } else {
                    state.into()
                }
            }
            None => "Flue heat".into(),
        }
    }
    fn burn(&self, f: &mut Field<'_, '_>, i: Tones<'_>, phase: f32, strength: f32) {
        let (coal, brick, red, orange, gold) = (
            i.night(),
            tone(i, 7, 0.32),
            tone(i, 7, 0.59),
            tone(i, 1, 0.76),
            tone(i, 3, 0.94),
        );
        if self.active() {
            let flame = "M0 0 C-24 -7 -11 -30 -16 -42 Q-8 -41 -7 -30 C-2 -40 -12 -47 1 -65 C-3 -45 17 -41 9 -24 Q17 -28 17 -34 C21 -19 18 -3 0 0";
            for (x, k) in [(-22., 0.6), (22., 0.68), (0., 1.)] {
                let wave = (phase * 2. + x).sin();
                let size = k * (0.28 + strength * 0.82) * (1. + wave * 0.035);
                for (layer, color) in [(1., red), (0.83, orange), (0.56, gold), (0.32, i.white())] {
                    f.stamp(
                        flame,
                        (x, 79.),
                        [wave * 0.08 + x * 0.007, size * layer],
                        color,
                    );
                }
            }
            for j in 0..14 {
                let rise = (j as f32 * 0.37 + phase / TAU).fract();
                let x = (j * 19 % 75) as f32 - 37. + 3. * (phase + j as f32).sin();
                f.dot(x, 73. - rise * 67., 1.2 - rise, gold.with_alpha(1. - rise));
            }
        }
        for (x, y, end) in [(-38., 87., 21.), (35., 86., -24.)] {
            f.line((x, y), (end, 76.), 14., coal);
            f.line((x, y - 6.), (end, 70.), 2., brick.mix(orange, strength));
            for (r, color) in [(7., brick), (5., coal), (3., brick), (1., coal)] {
                f.dot(x, y, r, color);
            }
        }
    }
}
