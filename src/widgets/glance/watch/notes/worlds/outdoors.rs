//! Four habitats. The foreground is drawn in hundredths of the picture height.
use super::*;

/// A clutch, from eggs to hatchlings.
pub type NestBox = WorldLog<NestCheck>;
/// Occupants seen at one inspection.
#[derive(Clone, Copy, Debug)]
pub struct NestCheck {
    /// Unhatched eggs.
    pub eggs: u16,
    /// Chicks present.
    pub chicks: u16,
}
impl Subject for NestCheck {
    const NAME: &'static str = "Nest box";
    const METRIC: &'static str = "Chicks";
    fn value(&self) -> String {
        self.chicks.to_string()
    }
    fn detail(&self) -> String {
        format!(
            "{} {}",
            self.eggs,
            if self.eggs == 1 { "egg" } else { "eggs" }
        )
    }
    fn context(&self, log: &NestBox) -> String {
        format!("{}, {}", day(log.minute()), self.change(log))
    }
    fn when(minute: u32) -> String {
        day(minute)
    }
    fn track(r: Rect) -> Rect {
        area(r, [3., 74., 94., 24.])
    }
    fn pick(log: &NestBox, x: f32) -> usize {
        let now = &log.data[log.index].1;
        let slots = now.slots();
        let slot = (fraction(log.browse.track, x) * slots as f32) as usize;
        now.hatch(log, slot).unwrap_or(log.data.len() - 1)
    }
    fn paint(&self, log: &NestBox, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let sky = i.of(2, [0.91, 0.28], 0.055);
        let glade = i.of(5, [0.79, 0.56], 0.11);
        let paper = i.of(3, [0.97, 0.22], 0.018);
        let ink = Lettering::new(r, i, sky);
        let size = log.card.size();
        let small = size == GlanceSize::Small;
        let medium = size == GlanceSize::Medium;
        wash(c, r, sky, glade, false);
        let nest = area(
            r,
            match size {
                GlanceSize::Large => [0., 17., 100., 55.],
                GlanceSize::Medium => [0., 0., 46., 100.],
                GlanceSize::Small => [0., 24., 100., 76.],
            },
        );
        c.push_clip(nest);
        self.chicks(&mut Field::new(c, nest, 100.), i);
        c.pop_clip();
        let age = day(log.minute());
        let count = format!(
            "{} {}",
            self.chicks,
            if self.chicks == 1 { "chick" } else { "chicks" }
        );
        if small {
            ink.big(c, [5., 2., 90., 22.], &count, 0.5);
        } else if medium {
            let panel = area(r, [46., 0., 54., 100.]);
            c.fill_rect(panel, paper);
            let info = Lettering::new(panel, i, paper);
            info.say(c, [10., 5., 80., 18.], &age, 0.);
            info.big(c, [10., 23., 85., 32.], &count, 0.);
            info.say(
                c,
                [10., 55., 85., 17.],
                &format!("{} left", self.detail()),
                0.,
            );
            info.say(c, [10., 76., 85., 18.], &self.change(log), 0.);
        } else {
            ink.say(c, [4., 5., 23., 8.], &age, 0.);
            ink.big(c, [27., 3., 46., 13.], &count, 0.5);
            ink.say(c, [73., 5., 23., 8.], &self.detail(), 1.);
            c.fill_rect(bottom(r, r.height * 0.28), paper);
            let track = log.browse.track;
            let slots = self.slots();
            let total = usize::from(self.chicks) + usize::from(self.eggs);
            let label = Lettering::new(track, i, paper);
            let shell = i.of(3, [0.82, 0.86], 0.045);
            let blue = tone(i, 0, 0.54);
            if total == 0 {
                label.say(c, [0., 0., 100., 100.], "Empty nest", 0.5);
            }
            for slot in 0..slots {
                let cell = column(track, slot, slots, 0.);
                let info = Lettering { r: cell, ..label };
                if slot == slots - 1 && total > slots {
                    info.say(c, [0., 0., 100., 100.], &format!("+{}", total - slot), 0.5);
                    continue;
                }
                let visit = self.hatch(log, slot);
                let icon = top(cell, cell.height * 0.63);
                let mut f = Field::new(c, icon, 100.);
                if let Some(j) = visit {
                    f.dot(0., 39., 30., blue);
                    for d in [-1., 1.] {
                        f.dot(d * 12., 36., 8., i.white());
                        f.dot(d * 12., 36., 5., i.night());
                    }
                    f.poly(
                        &[(-12., 49.), (0., 44.), (12., 49.), (0., 64.)],
                        tone(i, 1, 0.76),
                    );
                    if j == log.index {
                        f.line((-22., 96.), (22., 96.), 5., info.ink);
                    }
                } else {
                    f.fill("M-31 54 Q-22 8 0 8 Q23 8 31 54 Z", shell);
                    for (x, y) in [(0., 25.), (-12., 35.), (10., 43.)] {
                        f.dot(x, y, 3., i.steel(0.52));
                    }
                }
                f.fill(
                    "M-31 52 L-12 65 L0 55 L13 65 L31 52 C32 98 -33 98 -31 52",
                    shell,
                );
                let word = visit.map_or_else(|| "Egg".into(), |j| day(log.data[j].0));
                info.say(c, [0., 66., 100., 32.], &word, 0.5);
            }
        }
    }
}
impl NestCheck {
    fn slots(&self) -> usize {
        (usize::from(self.chicks) + usize::from(self.eggs)).min(5)
    }
    fn hatch(&self, log: &NestBox, slot: usize) -> Option<usize> {
        if slot >= usize::from(self.chicks) {
            return None;
        }
        log.data[..=log.index]
            .iter()
            .position(|(_, v)| usize::from(v.chicks) > slot)
    }
    fn change(&self, log: &NestBox) -> String {
        match log.previous() {
            Some(v) if self.chicks > v.chicks => format!("{} newly seen", self.chicks - v.chicks),
            Some(v) if self.chicks < v.chicks => format!("{} fewer", v.chicks - self.chicks),
            Some(_) => "No change".into(),
            None => "First visit".into(),
        }
    }
    fn chicks(&self, f: &mut Field<'_, '_>, i: Tones<'_>) {
        let (wood, straw, moss) = (tone(i, 1, 0.36), tone(i, 3, 0.84), tone(i, 5, 0.41));
        for d in [-1., 1.] {
            for j in 0..6 {
                let x = d * (34. + j as f32 * 14.);
                let y = 24. + (j * 29 % 48) as f32;
                f.dot(x, y, 18., moss.with_alpha(0.27));
                f.stamp(
                    "M0 0 Q-29 -9 0 -48 Q25 -16 0 0",
                    (x, 94.),
                    [d * 0.54, 1.25],
                    moss,
                );
                f.line((x, 94.), (x + 22. * d, 58.), 1., straw.with_alpha(0.6));
            }
        }
        f.fill("M-110 100 L-80 74 Q-25 84 0 79 T110 68 L120 100", wood);
        f.fill("M-45 60 Q0 35 45 60 Q37 99 0 96 Q-37 98 -45 60", wood);
        let count = self.chicks.min(5);
        for j in 0..count {
            let k = j as f32 - (count as f32 - 1.) / 2.;
            let x = k * 18.;
            let y = 33. + k.abs() * 7.;
            let blue = tone(i, 0, 0.49 + j as f32 * 0.04);
            f.line((x * 0.78, 64.), (x, y), 21., blue);
            f.dot(x, y, 12., blue);
            f.dot(x, y + 9., 9., straw);
            for d in [-1., 1.] {
                f.dot(x + d * 6., y, 4., i.white());
                f.dot(x + d * 6., y, 2.6, i.night());
                f.dot(x + d * 6. - 0.7, y - 0.9, 0.86, i.white());
            }
            f.poly(
                &[
                    (x - 6., y + 4.),
                    (x, y + 1.),
                    (x + 6., y + 4.),
                    (x, y + 12.),
                ],
                tone(i, 1, 0.76),
            );
            f.poly(&[(x - 4., y + 4.), (x + 4., y + 4.), (x, y + 8.)], wood);
        }
        let egg = i.of(2, [0.91, 0.87], 0.044);
        for j in 0..self.eggs.min(6) {
            let x = if self.chicks > 0 {
                (if j % 2 == 0 { -1. } else { 1. }) * (28. - (j / 2) as f32 * 12.)
            } else {
                (j as f32 - (self.eggs.min(6) as f32 - 1.) * 0.5) * 12.
            };
            f.stamp(
                "M0 0 C-16 0 -6 -26 0 -26 C8 -26 15 0 0 0",
                (x, 72.),
                [x * 0.009, 0.91],
                egg,
            );
            for k in 0..4 {
                f.dot(
                    x * 1.13 + (k * 5 % 8) as f32 - 3.,
                    55. + k as f32 * 3.,
                    0.95,
                    moss,
                );
            }
        }
        f.fill(
            "M-46 59 Q0 81 46 59 Q30 99 0 94 Q-34 95 -46 59",
            tone(i, 1, 0.56),
        );
        for j in 0..34 {
            let x = (j * 23 % 68) as f32 - 34.;
            let y = 73. - x * x / 130. + (j * 7 % 16) as f32;
            f.line(
                (x - 8., y + x / 6.),
                (x + 8., y - x / 6. - 3.),
                1.7,
                if j % 3 == 0 { wood } else { straw },
            );
        }
    }
}

/// A dusk survey of flashes counted in one minute.
pub type Fireflies = WorldLog<FlashCount>;
/// Observations during one minute of a survey.
#[derive(Clone, Copy, Debug)]
pub struct FlashCount {
    /// Number of flashes, not the number of insects.
    pub flashes: u16,
    /// Air temperature in degrees Celsius.
    pub temperature: i16,
}
impl Subject for FlashCount {
    const NAME: &'static str = "Fireflies";
    const METRIC: &'static str = "Flashes / min";
    fn value(&self) -> String {
        self.flashes.to_string()
    }
    fn detail(&self) -> String {
        format!("Air {} °C", self.temperature)
    }
    fn active(&self) -> bool {
        self.flashes > 0
    }
    fn context(&self, log: &Fireflies) -> String {
        format!(
            "{} into survey, {}",
            elapsed(log.minute()),
            self.change(log)
        )
    }
    fn track(r: Rect) -> Rect {
        area(r, [7., 33., 86., 52.])
    }
    fn paint(&self, log: &Fireflies, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let large = log.card.size() == GlanceSize::Large;
        let small = log.card.size() == GlanceSize::Small;
        let dusk = i.of(6, [0.34, 0.36], 0.105);
        let night = i.of(0, [0.22, 0.20], 0.068);
        let reed = i.of(2, [0.18, 0.17], 0.045);
        let pond = i.of(2, [0.52, 0.40], 0.08);
        let lemon = tone(i, 3, 0.97);
        let ink = Lettering::new(r, i, night);
        wash(c, r, dusk, night, true);
        if large {
            bloom(c, area(r, [-42., 24., 112., 65.]), tone(i, 4, 0.68), 0.82);
        }
        let landscape = area(
            r,
            if large {
                [0., 29., 100., 71.]
            } else {
                [0., 18., 100., 82.]
            },
        );
        let mut f = Field::new(c, landscape, 100.);
        let moon = area(
            r,
            if small {
                [10., 8., 16., 16.]
            } else if large {
                [7., 8., 17., 17.]
            } else {
                [45., 9., 9., 17.]
            },
        );
        let radius = moon.width.min(moon.height) * 0.5;
        f.c.fill_circle(moon.center(), radius, lemon);
        Field {
            c: f.c,
            o: moon.center(),
            scale: 1.,
        }
        .light((0., 0.), [23.; 2], lemon, 0.38);
        for j in -24i32..=24 {
            let x = j as f32 * 6.;
            let h = 8. + (j * 47).rem_euclid(21) as f32;
            f.poly(&[(x - 10., 58.), (x, 58. - h), (x + 9., 58.)], reed);
        }
        f.rect([-250., 57., 500., 44.], 0., pond);

        for j in 0..36 {
            let x = (j * 73 % 192) as f32 - 96.;
            let y = 59. + (j * 17 % 38) as f32;
            f.line((x, y), (x + 12., y), 1.1, lemon.with_alpha(0.28));
        }
        for d in [-1., 1.] {
            for j in 0..36 {
                let x = d * (j as f32 * 3. + 7.);
                let y = ((j * 23 % 59) as f32 + 14.) * (x.abs() / 55.).clamp(0.25, 1.);
                f.ribbon(
                    &[(x, 103.), (x + d, 100. - y * 0.5), (x - 4. * d, 100. - y)],
                    [6., 0.],
                    reed,
                );
                if j % 5 == 2 {
                    f.line((x - d, 106. - y), (x - 5. * d, 92. - y), 3., reed);
                }
            }
        }

        f.c.fill_rect(bottom(r, r.height * if large { 0.11 } else { 0.24 }), reed);
        let time = format!("{} into survey", elapsed(log.minute()));
        let count = self.value();
        let phase = if log.running() { log.phase } else { 0. };
        if large {
            ink.big(c, [28., 4., 28., 17.], &count, 1.);
            ink.say(c, [59., 6., 38., 8.], "Flashes / min", 0.);
            ink.say(c, [59., 14., 38., 8.], &self.detail(), 0.);
            ink.say(c, [5., 91., 53., 8.], &time, 0.);
            ink.say(c, [59., 91., 36., 8.], &self.change(log), 1.);
            let track = log.browse.track;
            let max = log
                .data
                .iter()
                .map(|v| v.1.flashes)
                .max()
                .unwrap_or(0)
                .max(1) as f32;
            let width = (track.width / log.data.len() as f32 * 0.42).min(i.t.spacing.s4);
            for (j, (_, v)) in log.data.iter().enumerate() {
                let x = log.x(j);
                let height = f32::from(v.flashes) / max * track.height;
                if j == log.index {
                    c.draw_line(
                        Point::new(x, track.y),
                        Point::new(x, track.bottom()),
                        i.t.border_width(),
                        lemon.with_alpha(0.52),
                    );
                    cursor(c, Point::new(x, track.bottom()), i.t, lemon, reed);
                } else {
                    c.fill_circle(Point::new(x, track.bottom()), i.t.spacing.s0_5, lemon);
                }
                for k in 0..v.flashes.min(48) {
                    let u = (f32::from(k) + 0.5) / f32::from(v.flashes.min(48));
                    let dx = (f32::from(k) * 2.4 + j as f32).sin() * width;
                    let y = track.bottom() - i.t.spacing.s2 - u * (height - i.t.spacing.s2).max(0.);
                    let glow = if j == log.index {
                        0.86 + 0.14 * (phase + f32::from(k)).sin()
                    } else {
                        0.66
                    };
                    let mut fly = Field {
                        c,
                        o: Point::new(x + dx, y),
                        scale: 1.,
                    };
                    fly.light((0., 0.), [8.; 2], lemon, glow * 0.66);
                    fly.dot(0., 0., 2.2 * glow, lemon);
                }
            }
        } else {
            if small {
                ink.big(c, [30., 3., 64., 24.], &count, 0.5);
                ink.say(c, [4., 78., 92., 20.], "Flashes / min", 0.5);
            } else {
                ink.big(c, [4., 2., 37., 27.], &count, 0.);
                ink.say(c, [4., 29., 38., 14.], "Flashes / min", 0.);
                ink.say(c, [56., 6., 40., 16.], &self.change(log), 1.);
                ink.say(c, [58., 24., 38., 18.], &self.detail(), 1.);
                ink.say(c, [5., 79., 90., 19.], &time, 0.5);
            }
            let zone = area(
                r,
                if small {
                    [10., 35., 80., 34.]
                } else {
                    [13., 47., 74., 24.]
                },
            );
            for j in 0..self.flashes.min(48) {
                let (sin, cos) = (j as f32 * 2.399_963).sin_cos();
                let radius = ((j as f32 + 0.5) / f32::from(self.flashes.min(48))).sqrt() * 0.5;
                let x = zone.center().x + cos * radius * zone.width;
                let y = zone.center().y + sin * radius * zone.height;
                let glow = 0.76 + 0.23 * (phase + j as f32 * 2.4).sin();
                let mut fly = Field {
                    c,
                    o: Point::new(x, y),
                    scale: 1.,
                };
                fly.light((0., 0.), [9.; 2], lemon, glow);
                fly.dot(0., 0., 2.3 * glow, lemon);
            }
        }
    }
}
impl FlashCount {
    fn change(&self, log: &Fireflies) -> String {
        match log.previous() {
            Some(v) if v.flashes < self.flashes => format!("+{} / min", self.flashes - v.flashes),
            Some(v) if v.flashes > self.flashes => format!("−{} / min", v.flashes - self.flashes),
            Some(_) => "Steady".into(),
            None => "First count".into(),
        }
    }
}
/// Plume above the vent and tremors in the past hour.
pub type Volcano = WorldLog<PlumeCheck>;
/// A volcano observation.
#[derive(Clone, Copy, Debug)]
pub struct PlumeCheck {
    /// Height of the plume above the vent in metres.
    pub metres: u16,
    /// Recorded tremors in the preceding hour.
    pub tremors: u16,
}
impl Subject for PlumeCheck {
    const NAME: &'static str = "Volcano";
    const METRIC: &'static str = "Plume";
    fn value(&self) -> String {
        format!("{} m", self.metres)
    }
    fn detail(&self) -> String {
        format!("{} tremors / h", self.tremors)
    }
    fn context(&self, log: &Volcano) -> String {
        format!("{} into watch, {}", elapsed(log.minute()), self.change(log))
    }
    fn track(r: Rect) -> Rect {
        area(r, [6., 80., 88., 10.])
    }
    fn paint(&self, log: &Volcano, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let small = log.card.size() == GlanceSize::Small;
        let large = log.card.size() == GlanceSize::Large;
        let sky = i.of(4, [0.85, 0.31], 0.082);
        let horizon = i.of(1, [0.94, 0.51], 0.102);
        let shade = i.of(6, [0.22, 0.18], 0.07);
        let ink = Lettering::new(r, i, sky);
        let foot = Lettering::new(r, i, shade);
        wash(c, r, sky, horizon, false);
        let scene = if large {
            top(r, r.height * 0.78)
        } else if small {
            bottom(r, r.height * 0.77)
        } else {
            r
        };
        let max = log
            .data
            .iter()
            .map(|v| u32::from(v.1.metres))
            .max()
            .unwrap_or(0);
        let step = if max <= 100 {
            10
        } else if max <= 1000 {
            100
        } else {
            1000
        };
        let ceiling = max.max(1).div_ceil(step) * step;
        let k = f32::from(self.metres) / ceiling as f32;
        let mut f = Field::new(c, scene, 100.);
        if !small && !large {
            f.o.x = r.x + r.width * 0.70;
        }
        let (rock, dusk, ridge, sun) = (
            tone(i, 6, 0.26),
            tone(i, 4, 0.52),
            tone(i, 6, 0.41),
            tone(i, 1, 0.91),
        );
        f.dot(-26., 24., 10., sun);
        if self.metres > 0 {
            for j in 0..40 {
                let u = j as f32 / 39.;
                let x = 26. * u * u * k + 2. * (u * 14.).sin();
                let radius = (3. + u * 8. + (u * 32.).sin() * 1.5) * k;
                let y = 45. - 39. * k * (1. - (1. - u).powi(3)) + radius;
                f.dot(x, y, radius, ridge);
                f.dot(
                    x - radius * 0.34,
                    y - radius * 0.21,
                    radius * 0.76,
                    dusk.mix(sun, 0.4),
                );
            }
        }
        for j in -5..=5 {
            let x = j as f32 * 28.;
            let y = 52. + (j as f32 * 5.).sin() * 12.;
            f.poly(&[(x - 39., 85.), (x, y), (x + 49., 85.)], dusk);
        }
        f.fill(
            "M-128 98 L-42 70 L-11 45 H10 L31 64 L100 94 L130 110 H-140",
            rock,
        );
        f.fill("M-90 91 L-42 70 L-11 45 H-2 L-28 79 L-20 62 L-48 82", ridge);
        f.fill("M-75 81 L-41 69 L-11 45 H-6 L-31 66 L-25 56", dusk);
        f.fill("M3 47 L21 78 L18 65 L51 83 L23 61 L10 46", ridge);
        f.line((-10., 45.), (9., 45.), 2., sun);
        f.fill(
            "M-190 62 L-47 82 L-23 78 L6 95 L49 76 L71 80 L186 55 V110 H-190",
            i.night(),
        );
        let clock = format!("{} into watch", elapsed(log.minute()));
        let reading = self.value();
        if large {
            let scale = area(scene, [6., 6., 22., 39.]);
            let p = |v: f32| Point::new(scale.x, scale.bottom() - v * scale.height);
            c.draw_line(p(0.), p(1.), i.t.border_width(), ink.ink);
            for mark in 0..=8 {
                let at = p(mark as f32 / 8.);
                let tick = if mark % 4 == 0 {
                    i.t.spacing.s3
                } else {
                    i.t.spacing.s1
                };
                c.draw_line(
                    at,
                    Point::new(at.x + tick, at.y),
                    i.t.border_width(),
                    ink.ink,
                );
            }
            let at = p(k);
            let end = Point::new(r.center().x + 0.26 * k * scene.height, at.y);
            if k > 0.21 && k < 0.9 {
                c.draw_line(at, end, i.t.border_width(), ink.ink.with_alpha(0.55));
            }
            cursor(c, at, i.t, ink.ink, sky);
            ink.say(c, [12., 1., 32., 7.], &format!("{ceiling} m"), 0.);
            ink.say(c, [12., 29., 28., 6.], "Vent", 0.);
            let base = bottom(r, r.height * 0.40);
            c.fill_rect(base, shade);
            foot.big(c, [5., 61., 50., 14.], &reading, 0.);
            foot.say(c, [55., 62., 40., 7.], "Plume height", 1.);
            foot.say(c, [54., 69., 41., 7.], &self.change(log), 1.);
            let track = log.browse.track;
            let high = log
                .data
                .iter()
                .map(|v| v.1.tremors)
                .max()
                .unwrap_or(0)
                .max(1);
            let pt = |j: usize| {
                Point::new(
                    log.x(j),
                    track.bottom()
                        - track.height * f32::from(log.data[j].1.tremors) / f32::from(high),
                )
            };
            let trace = tone(i, 1, 0.86);
            for j in 0..log.data.len() {
                if j > 0 {
                    c.draw_line(pt(j - 1), pt(j), i.t.spacing.s0_5, trace);
                }
                c.fill_circle(pt(j), i.t.spacing.s0_5, trace);
            }
            cursor(c, pt(log.index), i.t, foot.ink, shade);
            foot.say(c, [5., 92., 39., 7.], &self.detail(), 0.);
            foot.say(c, [45., 92., 50., 7.], &clock, 1.);
        } else if small {
            ink.big(c, [6., 2., 88., 22.], &reading, 0.5);
        } else {
            let panel = left(r, r.width * 0.42);
            c.fill_rect(panel, shade);
            foot.big(c, [4., 9., 36., 27.], &reading, 0.);
            foot.say(c, [4., 39., 36., 16.], &self.change(log), 0.);
            foot.say(c, [4., 57., 36., 17.], &self.detail(), 0.);
            let since = elapsed(log.minute());
            foot.say_or(
                c,
                [4., 76., 36., 18.],
                &format!("After {since}"),
                &since,
                0.,
            );
        }
    }
}
impl PlumeCheck {
    fn change(&self, log: &Volcano) -> String {
        match log.previous() {
            Some(v) if v.metres > self.metres => format!("Down {} m", v.metres - self.metres),
            Some(v) if v.metres < self.metres => format!("Up {} m", self.metres - v.metres),
            Some(_) => "Steady".into(),
            None => "First reading".into(),
        }
    }
}
/// A butterfly house during emergence.
pub type ButterflyHouse = WorldLog<ButterflyCount>;
/// A count in one enclosure.
#[derive(Clone, Copy, Debug)]
pub struct ButterflyCount {
    /// Butterflies that have emerged.
    pub adults: u16,
    /// Remaining pupae.
    pub pupae: u16,
}
impl Subject for ButterflyCount {
    const NAME: &'static str = "Butterfly house";
    const METRIC: &'static str = "Emerged";
    fn value(&self) -> String {
        self.adults.to_string()
    }
    fn detail(&self) -> String {
        format!(
            "{} {}",
            self.pupae,
            if self.pupae == 1 { "pupa" } else { "pupae" }
        )
    }
    fn context(&self, log: &ButterflyHouse) -> String {
        format!("{}, {}", day(log.minute()), self.change(log))
    }
    fn when(minute: u32) -> String {
        day(minute)
    }
    fn track(r: Rect) -> Rect {
        area(r, [3., 1., 94., 21.])
    }
    fn pick(log: &ButterflyHouse, x: f32) -> usize {
        let (start, end) = Self::days(log);
        let slot = (fraction(log.browse.track, x) * (end - start + 1) as f32).floor() as u32;
        let selected = (start + slot).min(end);
        log.data
            .partition_point(|(at, _)| at / 1440 <= selected)
            .saturating_sub(1)
    }
    fn paint(&self, log: &ButterflyHouse, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let size = log.card.size();
        let large = size == GlanceSize::Large;
        let small = size == GlanceSize::Small;
        let leaf = i.of(2, [0.22, 0.19], 0.063);
        let gold = tone(i, 3, 0.87);
        let vein = tone(i, 5, 0.67);
        let sun = i.of(3, [0.92, 0.82], 0.098);
        let garden = i.of(5, [0.81, 0.66], 0.10);
        wash(c, r, sun, garden, false);
        let ink = Lettering::new(r, i, sun);
        let mist = Lettering::new(r, i, leaf);
        let garden_floor = area(
            r,
            if large {
                [0., 32., 100., 68.]
            } else {
                [0., 47., 100., 53.]
            },
        );
        let mut f = Field::new(c, garden_floor, 100.);
        for j in -8..=8 {
            let x = j as f32 * 17.;
            let angle = (x * 0.23).sin();
            f.stamp(
                "M0 0 Q-32 -30 0 -65 Q28 -34 0 0",
                (x, 118.),
                [angle, 1.],
                leaf,
            );
            f.line(
                (x, 118.),
                (x + 56. * angle.sin(), 118. - 56. * angle.cos()),
                1.,
                vein,
            );
        }
        let adults = self.adults.min(match size {
            GlanceSize::Small => 1,
            GlanceSize::Medium => 4,
            GlanceSize::Large => 9,
        });
        let perch = area(
            r,
            match size {
                GlanceSize::Small => [0., 5., 100., 20.],
                GlanceSize::Medium => [0., 5., 46., 22.],
                GlanceSize::Large => [0., 24., 100., 12.],
            },
        );
        let twig =
            |x: f32| Point::new(perch.x + x * perch.width, perch.y + x * perch.height * 0.18);
        c.draw_line(twig(0.), twig(1.), i.t.spacing.s1, leaf);
        let hanging = self.pupae.min(if small { 4 } else { 8 });
        for j in 0..hanging {
            let x = 0.08 + f32::from(j) * if small { 0.13 } else { 0.08 };
            let mut f = Field {
                c,
                o: twig(x),
                scale: (perch.width * 0.009).min(perch.height / 21.),
            };
            f.fill("M0 0 C-4 6 -7 16 0 19 C8 19 4 7 0 0", leaf);
            f.dot(0., 13., 3., vein);
            f.line((-3., 10.), (3., 10.), 1.3, gold);
        }
        if self.pupae > hanging {
            Lettering { r: perch, ..ink }.say(
                c,
                if small {
                    [61., 42., 36., 76.]
                } else {
                    [67., 22., 30., 73.]
                },
                &format!("+{}", self.pupae - hanging),
                0.5,
            );
        }
        let hero = area(
            r,
            match size {
                GlanceSize::Small => [4., 24., 70., 50.],
                GlanceSize::Medium => [1., 24., 33., 50.],
                GlanceSize::Large => [27., 40., 46., 34.],
            },
        );
        if adults > 0 {
            Self::butterfly(c, hero, i);
        }
        let satellites = [
            [16., 43.],
            [76., 39.],
            [10., 58.],
            [83., 53.],
            [21., 69.],
            [78., 68.],
            [39., 76.],
            [57., 76.],
        ];
        for j in 1..adults {
            let place = if large {
                let [x, y] = satellites[usize::from(j) - 1];
                [x - 6., y - 5., 13., 10.]
            } else {
                [35., 26. + f32::from(j - 1) * 15., 12., 15.]
            };
            Self::butterfly(c, area(r, place), i);
        }
        if self.adults > adults && size != GlanceSize::Medium {
            // The branch above can already have its own overflow count.
            let label = if large {
                [84., 38., 15., 8.]
            } else {
                [69., 36., 30., 24.]
            };
            ink.say(c, label, &format!("+{}", self.adults - adults), 0.5);
        }
        let count = format!("{} emerged", self.adults);
        if large {
            let track = log.browse.track;
            let (start, end) = Self::days(log);
            let slots = (end - start + 1) as usize;
            let y = track.center().y;
            c.draw_line(
                Point::new(r.x, y),
                Point::new(r.right(), y),
                i.t.spacing.s0_5,
                leaf,
            );
            for j in 0..slots {
                let d = start + j as u32;
                let cell = column(track, j, slots, 0.);
                let note = Lettering { r: cell, ..ink };
                note.say(c, [0., 5., 100., 32.], &format!("Day {d}"), 0.5);
                let n = log.data.partition_point(|(at, _)| at / 1440 <= d);
                if let Some((at, v)) = log.data.get(n.saturating_sub(1)) {
                    if at / 1440 == d {
                        let selected = d == log.minute() / 1440;
                        let total = if selected { self.adults } else { v.adults };
                        note.say(c, [0., 62., 100., 33.], &total.to_string(), 0.5);
                        if selected {
                            cursor(c, cell.center(), i.t, leaf, sun);
                        } else {
                            c.fill_circle(cell.center(), i.t.spacing.s1, leaf);
                        }
                    }
                }
            }
            c.fill_rect(bottom(r, r.height * 0.16), leaf);
            mist.big(c, [4., 85., 56., 13.], &count, 0.);
            mist.say(c, [61., 86., 35., 11.], &self.detail(), 1.);
        } else if small {
            c.fill_rect(bottom(r, r.height * 0.28), leaf);
            mist.big(c, [6., 75., 88., 21.], &count, 0.5);
        } else {
            ink.say(c, [54., 8., 42., 16.], &day(log.minute()), 1.);
            ink.big(c, [52., 25., 44., 26.], &count, 1.);
            ink.say(c, [52., 52., 44., 15.], &self.detail(), 1.);
            c.fill_rect(bottom(r, r.height * 0.25), leaf);
            if self.adults > adults {
                mist.say(
                    c,
                    [4., 77., 41., 20.],
                    &format!("+{} more", self.adults - adults),
                    0.,
                );
            }
            mist.say(c, [47., 77., 49., 20.], &self.change(log), 1.);
        }
    }
}
impl ButterflyCount {
    fn change(&self, log: &ButterflyHouse) -> String {
        match log.previous() {
            Some(v) if self.adults > v.adults => format!("+{} since check", self.adults - v.adults),
            Some(v) if self.adults < v.adults => format!("{} fewer", v.adults - self.adults),
            Some(_) => "No change".into(),
            None => "First count".into(),
        }
    }
    fn days(log: &ButterflyHouse) -> (u32, u32) {
        let first = log.data[0].0 / 1440;
        let last = log.data[log.data.len() - 1].0 / 1440;
        let start = (log.minute() / 1440)
            .saturating_sub(2)
            .min(last.saturating_sub(4))
            .max(first);
        (start, (start + 4).min(last))
    }
    fn butterfly(c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let scale = (r.width / 86.).min(r.height / 67.);
        let f = &mut Field {
            c,
            o: Point::new(r.center().x, r.center().y - scale * 55.),
            scale,
        };
        let gold = tone(i, 3, 0.87);
        let dark = i.night();
        let orange = tone(i, 1, 0.74);
        for d in [-1., 1.] {
            let wing = |f: &mut Field<'_, '_>, path: &str, color: Color| {
                for part in
                    crate::widgets::glance::home_parts::shape(path, |x, y| f.at(d * x, y), f.scale)
                {
                    f.c.fill_polygon(&part, color);
                }
            };
            wing(f, "M0 56 C45 2 52 28 31 59 C46 78 12 98 0 62", dark);
            wing(
                f,
                "M3 56 Q45 8 30 53 L19 58 Z M4 60 Q40 52 26 73 Q10 86 4 60",
                orange,
            );
            wing(f, "M5 58 L32 37 L16 55 Z M7 61 L29 60 L16 68 Z", gold);
            for (x, y) in [(35., 36.), (34., 47.), (29., 69.), (19., 78.)] {
                f.ribbon(
                    &[(5. * d, 59.), (x * 0.57 * d, (y + 59.) * 0.5), (x * d, y)],
                    [1.5, 0.5],
                    dark,
                );
            }
            for (x, y) in [
                (37., 32.),
                (36., 39.),
                (34., 46.),
                (32., 52.),
                (31., 66.),
                (29., 73.),
                (24., 78.),
                (18., 80.),
            ] {
                f.dot(x * d, y, 1.25, i.white());
            }
            f.line((2. * d, 49.), (8. * d, 39.), 1., dark);
            f.dot(8. * d, 39., 1.5, dark);
        }
        f.line((0., 50.), (0., 69.), 5., dark);
        f.dot(0., 49., 3.3, dark);
    }
}
