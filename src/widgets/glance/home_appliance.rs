//! A washing machine or an oven at work. The frame of its door is the time: strong for what is
//! left and pale for what is done.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, band, card_access, card_methods,
    cool, ink_on, kept, light, paper, shape, sign_disc, text, tick, warm, well, word_button,
    word_width,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{
    AccessAction, font, prelude::*, scene::ImageData, theme_presets::data_color, widgets::draw_icon,
};
use std::f32::consts::{PI, TAU};

/// What a [`HomeAppliance`] looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplianceKind {
    /// A washing machine or a dryer, with a round door.
    #[default]
    Washer,
    /// An oven, with a wide window.
    Oven,
}

/// What it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplianceRun {
    /// Nothing, and nothing was asked of it.
    #[default]
    Idle,
    /// It works.
    Running,
    /// It waits in the middle of the work.
    Paused,
    /// The work is done.
    Done,
}

/// What a person wants from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ApplianceChange {
    /// Go on or wait.
    Running(bool),
    /// So many minutes more, as given to [`HomeAppliance::with_more_time`].
    MoreTime(f64),
}

/// The words on a [`HomeAppliance`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplianceWords {
    /// It does nothing.
    pub idle: String,
    /// It works, when no step of the program has a name.
    pub running: String,
    /// It waits.
    pub paused: String,
    /// It is done.
    pub done: String,
    /// Below the time that is left.
    pub left: String,
    /// Below the time of day at which it is done.
    pub ready: String,
    /// Names of the button: to go on, and to wait.
    pub button: [String; 2],
}
impl Default for ApplianceWords {
    fn default() -> Self {
        Self {
            idle: "Off".into(),
            running: "Running".into(),
            paused: "Paused".into(),
            done: "Done".into(),
            left: "Left".into(),
            ready: "Ready".into(),
            button: ["Continue", "Pause"].map(Into::into),
        }
    }
}

const MORE: usize = 4;

/// A washing machine or an oven in three sizes.
///
/// Small says how long it still takes. Medium adds the step of the program and the button that
/// makes it wait. Large adds the whole program, and more time for what is not done yet.
///
/// ```
/// use rusty_gui::{HomeAppliance, ApplianceKind, ApplianceRun};
/// let mut washer = HomeAppliance::new(ApplianceKind::Washer, "Washing machine")
///     .with_run(ApplianceRun::Running)
///     .with_program([("Wash", 40.), ("Rinse", 20.), ("Spin", 12.)])
///     .with_left(24.);
/// assert_eq!(washer.step(), Some("Rinse"));
/// washer.set_left(5.);
/// assert_eq!(washer.step(), Some("Spin"));
/// ```
#[derive(Debug)]
pub struct HomeAppliance {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    kind: ApplianceKind,
    name: String,
    run: ApplianceRun,
    left: f64,
    program: Vec<(String, f64)>,
    ready: Option<u16>,
    fact: Option<(String, String)>,
    more: Option<f64>,
    words: ApplianceWords,
    time: fn(f64) -> String,
    change: Option<ApplianceChange>,
    part: Animated<f32>,
    /// From 0 at rest to 1 at work.
    power: Animated<f32>,
    /// Seconds of work that were drawn.
    clock: f32,
    waited: f32,
    lively: bool,
    shown: bool,
    places: Story,
}
impl HomeAppliance {
    /// A machine that is off.
    pub fn new(kind: ApplianceKind, name: impl Into<String>) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            kind,
            name: name.into(),
            run: ApplianceRun::Idle,
            left: 0.,
            program: Vec::new(),
            ready: None,
            fact: None,
            more: None,
            words: ApplianceWords::default(),
            time: |minutes| {
                let minutes = minutes.ceil() as u64;
                match (minutes / 60, minutes % 60) {
                    (0, m) => format!("{m} min"),
                    (h, 0) => format!("{h} h"),
                    (h, m) => format!("{h} h {m} min"),
                }
            },
            change: None,
            part: still(),
            power: still(),
            clock: 0.,
            waited: 0.,
            lively: true,
            shown: false,
            places: Story::default(),
        }
    }
    /// What it does.
    #[must_use]
    pub fn with_run(mut self, run: ApplianceRun) -> Self {
        self.run = run;
        self
    }
    /// Minutes until it is done.
    #[must_use]
    pub fn with_left(mut self, minutes: f64) -> Self {
        self.set_left(minutes);
        self
    }
    /// The steps of the program with their minutes. All of them together are the whole time.
    #[must_use]
    pub fn with_program<N: Into<String>>(
        mut self,
        steps: impl IntoIterator<Item = (N, f64)>,
    ) -> Self {
        let steps = steps.into_iter().map(|(name, m)| (name.into(), sound(m)));
        self.program = steps.filter(|(_, m)| *m > 0.).collect();
        self
    }
    /// The minute of the day at which it is done.
    #[must_use]
    pub fn with_ready(mut self, minute: u16) -> Self {
        self.set_ready(Some(minute));
        self
    }
    /// One more fact with a word for it, such as "180°" and "Heat". Medium shows its value.
    #[must_use]
    pub fn with_fact(mut self, value: impl Into<String>, word: impl Into<String>) -> Self {
        self.fact = Some((value.into(), word.into()));
        self
    }
    /// Adds a button in Large that asks for so many minutes more.
    #[must_use]
    pub fn with_more_time(mut self, minutes: f64) -> Self {
        self.more = Some(sound(minutes)).filter(|m| *m > 0.);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: ApplianceWords) -> Self {
        self.words = words;
        self
    }
    /// How a time in minutes is written, such as "1 h 12 min".
    #[must_use]
    pub fn with_format(mut self, format: fn(f64) -> String) -> Self {
        self.time = format;
        self
    }
    /// What it does.
    #[must_use]
    pub fn run(&self) -> ApplianceRun {
        self.run
    }
    /// Minutes until it is done.
    #[must_use]
    pub fn left(&self) -> f64 {
        self.left
    }
    /// The step of the program it is in.
    #[must_use]
    pub fn step(&self) -> Option<&str> {
        self.at().map(|(i, _)| self.program[i].0.as_str())
    }
    /// Says what it does.
    pub fn set_run(&mut self, run: ApplianceRun) {
        self.run = run;
    }
    /// Sets the minutes until it is done.
    pub fn set_left(&mut self, minutes: f64) {
        self.left = sound(minutes);
    }
    /// Sets the minute of the day at which it is done.
    pub fn set_ready(&mut self, minute: Option<u16>) {
        self.ready = minute.map(|m| m.min(1439));
    }
    /// Sets the value of the fact.
    pub fn set_fact(&mut self, value: impl Into<String>) {
        if let Some(fact) = &mut self.fact {
            fact.0 = value.into();
        }
    }
    /// What a person changed since the last call.
    pub fn take_change(&mut self) -> Option<ApplianceChange> {
        self.change.take()
    }
    card_methods!();

    fn whole(&self) -> f64 {
        self.program
            .iter()
            .map(|(_, m)| m)
            .sum::<f64>()
            .max(self.left)
    }
    fn is_busy(&self) -> bool {
        matches!(self.run, ApplianceRun::Running | ApplianceRun::Paused)
    }
    /// The step of now, and how much of it is done.
    fn at(&self) -> Option<(usize, f32)> {
        if !self.is_busy() {
            return None;
        }
        let mut gone = self.whole() - self.left;
        for (i, (_, minutes)) in self.program.iter().enumerate() {
            if gone < *minutes {
                return Some((i, (gone / minutes) as f32));
            }
            gone -= minutes;
        }
        self.program.len().checked_sub(1).map(|i| (i, 1.))
    }
    /// How much of the work is done.
    fn aims(&self) -> (f32, f32) {
        let known = self.card.state().has_value();
        let part = match self.run {
            _ if !known => 0.,
            ApplianceRun::Idle => 0.,
            ApplianceRun::Done => 1.,
            _ if self.whole() > 0. => (1. - self.left / self.whole()) as f32,
            _ => 0.,
        };
        let works = self.run == ApplianceRun::Running && self.card.state().is_live();
        (part, f32::from(works))
    }
    fn is_running(&self) -> bool {
        self.run == ApplianceRun::Running && self.card.state().is_live()
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(BUTTON) => {
                let on = self.run != ApplianceRun::Running;
                self.run = if on {
                    ApplianceRun::Running
                } else {
                    ApplianceRun::Paused
                };
                self.change = Some(ApplianceChange::Running(on));
            }
            Act::Press(_) => {
                if let Some(minutes) = self.more {
                    self.change = Some(ApplianceChange::MoreTime(minutes));
                }
            }
            _ => {}
        }
    }
    fn status(&self) -> &str {
        let w = &self.words;
        match self.run {
            ApplianceRun::Idle => &w.idle,
            ApplianceRun::Running => self.step().unwrap_or(&w.running),
            ApplianceRun::Paused => &w.paused,
            ApplianceRun::Done => &w.done,
        }
    }
    /// The time that is left, or what it does when there is none.
    fn value(&self) -> String {
        if !self.card.state().has_value() {
            "–".into()
        } else if self.is_busy() {
            (self.time)(self.left)
        } else {
            self.status().to_owned()
        }
    }
    fn clock_time(&self) -> Option<String> {
        let busy = self.run == ApplianceRun::Running && self.card.state().has_value();
        let minute = self.ready.filter(|_| busy)?;
        Some(crate::locale::current().minutes(minute))
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = self.name.clone();
        if self.card.state().has_value() {
            out += &format!(", {}", self.status());
            if self.is_busy() {
                out += &format!(", {} {}", self.value(), self.words.left);
            }
            if let Some(time) = self.clock_time() {
                out += &format!(", {} {time}", self.words.ready);
            }
            if let Some((value, word)) = &self.fact {
                out += &format!(", {word} {value}");
            }
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    fn color(&self, t: &Theme) -> Color {
        let color = match self.kind {
            ApplianceKind::Washer => cool(t, 0.45),
            ApplianceKind::Oven => warm(t, 0.5),
        };
        self.card.state().tint(color, t)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        // The program: a track, and the names below it.
        let bar = if self.program.is_empty() {
            0.
        } else {
            s.s2 + s.s1_5 + font::line_height(a.meta)
        };
        let more = self.more.map(|m| format!("+{}", (self.time)(m)));
        let beside = more
            .as_ref()
            .map_or(0., |words| word_width(false, words, t));
        let p = Story::arrange(
            &mut self.card,
            r,
            ctx,
            Wants {
                bar,
                beside: Some(beside),
                small_button: false,
            },
        );
        self.places = p;
        let usable = self.usable();
        self.controls.start();
        let room = ((ctx.control_height() - p.button.height) * 0.5).max(0.);
        if let (Some(words), false) = (more, p.beside.is_empty()) {
            let place = p.beside.inflate(room);
            let on = usable && self.is_busy();
            self.controls.add(MORE, place, words, Deed::Press, on);
        }
        if !p.button.is_empty() {
            let on = self.run == ApplianceRun::Running;
            let name = &self.words.button[usize::from(on)];
            let place = p.button.inflate(room);
            let can = usable && self.is_busy();
            self.controls.add(BUTTON, place, name, Deed::Press, can);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (part, power) = if t.motion.reduced {
            self.aims()
        } else {
            (self.part.value(), self.power.value())
        };
        let look = Work {
            part,
            power,
            clock: self.clock,
            color: self.color(t),
            small: self.card.size() == GlanceSize::Small,
            done: self.run == ApplianceRun::Done && self.card.state().has_value(),
            state: self.card.state(),
        };
        match self.kind {
            ApplianceKind::Washer => look.washer(c, r, t),
            ApplianceKind::Oven => look.oven(c, r, t),
        }
    }
    /// The steps of the program, as long as they take: pale when done, and strong ahead.
    fn paint_program(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.places.bar;
        if r.is_empty() {
            return;
        }
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let whole: f64 = self.program.iter().map(|(_, m)| m).sum();
        let color = self.color(t);
        let known = self.card.state().has_value();
        let gap = s.s0_5;
        let wide = r.width - gap * (self.program.len() - 1) as f32;
        let track = |x: f32, w: f32| Rect::new(x, r.y, w, s.s2);
        let round = CornerRadii::all(s.s1);
        let now = self.at().filter(|_| known);
        let mut x = r.x;
        let mut free = r.x;
        for (i, (name, minutes)) in self.program.iter().enumerate() {
            let long = wide * (minutes / whole.max(1e-9)) as f32;
            let place = track(x, long);
            let pale = p.surface.mix(color, 0.32);
            let ahead = match (self.run, now) {
                (ApplianceRun::Done, _) if known => 0.,
                (_, Some((at, _))) if i < at => 0.,
                (_, Some((at, part))) if i == at => 1. - part,
                (_, Some(_)) => 1.,
                _ => -1.,
            };
            let base = if ahead < 0. { well(t) } else { pale };
            c.fill_rounded_rect(place, round, base.with_alpha(seen));
            if ahead > 0. {
                let left = (long * ahead).max(place.height);
                let fill = Rect::new(place.right() - left, r.y, left, place.height);
                c.fill_rounded_rect(fill, round, color.with_alpha(seen));
            }
            // A name stands below its step, if the one before leaves the room.
            let here = now.is_some_and(|(at, _)| at == i);
            let weight = if here {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            };
            let width = font::measure_text(name, a.meta, weight).width.ceil() + 1.;
            let from = x.min(r.right() - width);
            if from >= free {
                let y = r.y + s.s2 + s.s1_5;
                let below = Rect::new(from, y, width, r.bottom() - y);
                let ink = if here { p.text } else { p.muted };
                text(
                    c,
                    t,
                    below,
                    name,
                    (a.meta, weight),
                    ink.with_alpha(seen),
                    0.,
                );
                free = from + width + s.s2;
            }
            x += long + gap;
        }
    }
}
fn sound(v: f64) -> f64 {
    if v.is_finite() { v.max(0.) } else { 0. }
}

/// What a picture of a machine shows.
struct Work<'a> {
    part: f32,
    power: f32,
    clock: f32,
    color: Color,
    small: bool,
    done: bool,
    state: &'a GlanceState,
}
impl Work<'_> {
    /// The front of the machine fills the picture, close enough to look into it.
    fn front(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) -> [Color; 3] {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let [front, line, metal] = if dark { [4, 6, 8] } else { [3, 5, 7] }.map(|i| n.step(i));
        c.fill_rect(r, front);
        [front, line, metal]
    }
    fn washer(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let [front, line, metal] = self.front(c, r, t);
        let radius = r.height * if self.small { 0.41 } else { 0.4 };
        let o = r.center();
        if !self.small && r.width > r.height * 1.7 {
            // Drawer and dial beside the door.
            let u = r.height;
            let drawer = Rect::new(r.x + u * 0.1, r.y + u * 0.12, u * 0.36, u * 0.17);
            let round = CornerRadii::all(u * 0.035);
            c.stroke_rounded_rect(drawer, round, u * 0.012, line);
            let grip = Rect::new(
                drawer.x + u * 0.1,
                drawer.bottom() - u * 0.055,
                u * 0.16,
                u * 0.022,
            );
            c.fill_rounded_rect(grip, CornerRadii::all(u * 0.011), metal);
            let dial = Point::new(r.right() - u * 0.21, r.y + u * 0.21);
            c.fill_circle(dial, u * 0.095, line);
            c.fill_circle(
                dial,
                u * 0.075,
                front.mix(paper(t), if dark { 0.12 } else { 0.8 }),
            );
            let turn = 0.12 + self.part * 0.76;
            let (sin, cos) = (TAU * turn).sin_cos();
            let at = |k: f32| Point::new(dial.x + sin * u * k, dial.y - cos * u * k);
            c.draw_line(at(0.03), at(0.06), u * 0.018, self.color);
        }
        // Light from the drum falls on the front.
        let reach = radius * 1.75;
        light(
            c,
            r,
            0.,
            o,
            Point::new(reach, reach),
            self.color,
            0.35 * self.power,
        );
        let ring = radius * 0.13;
        c.fill_circle(
            o,
            radius + ring * 0.9,
            front.mix(paper(t), if dark { 0.1 } else { 0.85 }),
        );
        band(
            c,
            o,
            radius,
            ring,
            [0., 1.],
            front.mix(self.color, if dark { 0.24 } else { 0.22 }),
        );
        if self.part < 1. && !self.done && self.shows_time() {
            band(c, o, radius, ring, [self.part, 1.], self.color);
        }
        // The drum.
        let glass = radius - ring * 1.5;
        let steel = n.step(if dark { 1 } else { 11 });
        let steel = steel.mix(self.color, 0.12 + 0.1 * self.power);
        c.fill_circle(o, glass, steel);
        let swing = (self.clock * 0.55).sin() * 3.4;
        for (count, far) in [(18, 0.86), (13, 0.62), (7, 0.36)] {
            for i in 0..count {
                let (sin, cos) = (TAU * i as f32 / count as f32 + swing).sin_cos();
                let at = Point::new(o.x + sin * glass * far, o.y - cos * glass * far);
                c.fill_circle(at, glass * 0.022, steel.mix(paper(t), 0.2));
            }
        }
        // Water with a wave on it, as long as there is something to do.
        let wet = if self.done || !self.shows_time() {
            0.
        } else {
            1.
        };
        let water = self.color.mix(paper(t), 0.12);
        if wet > 0. {
            self.water(c, o, glass, water.with_alpha(0.5), 0.);
        }
        // Clothes tumble along, each on its own way.
        for (i, (hue, size, start, far)) in CLOTHES.into_iter().enumerate() {
            let turn = start + swing * (0.72 + 0.09 * i as f32);
            // They are carried up at the side and fall back to the bottom.
            let low = PI + (turn * 0.9).sin() * (0.7 + 0.9 * self.power) * 0.9;
            let at = Point::new(o.x + low.sin() * glass * far, o.y - low.cos() * glass * far);
            let cloth = data_color(t, hue).mix(paper(t), if dark { 0.1 } else { 0.34 });
            let cloth = self.state.tint(cloth, t);
            let lean = turn * 1.3;
            let (sin, cos) = lean.sin_cos();
            let scale = glass * size;
            let place = |x: f32, y: f32| {
                Point::new(
                    at.x + (x * cos - y * sin) * scale,
                    at.y + (x * sin + y * cos) * scale,
                )
            };
            for part in shape(CLOTH, place, scale) {
                c.fill_polygon(&part, cloth);
            }
            let fold = cloth.mix(steel, 0.3);
            c.draw_line(place(-0.5, 0.1), place(0.15, 0.32), scale * 0.09, fold);
            c.draw_line(place(0.1, -0.45), place(0.5, -0.05), scale * 0.09, fold);
        }
        if wet > 0. {
            self.water(c, o, glass, water.with_alpha(0.42), 1.9);
            for i in 0..9 {
                let k = i as f32;
                let rise = (k * 0.37 + self.clock * (0.12 + 0.02 * k)).rem_euclid(1.);
                let x = (k * 2.4).sin() * 0.62 + (self.clock + k).sin() * 0.03;
                let y = 0.7 - rise * 0.62;
                if x.hypot(y) < 0.86 {
                    let at = Point::new(o.x + x * glass, o.y + y * glass);
                    let foam = paper(t).with_alpha(0.55 * (1. - rise));
                    c.fill_circle(at, glass * (0.025 + 0.012 * (k * 1.7).sin()), foam);
                }
            }
        }
        // The glass in front of it.
        let shine = paper(t).with_alpha(if dark { 0.12 } else { 0.22 });
        band(c, o, glass * 0.84, glass * 0.07, [0.79, 0.93], shine);
        band(c, o, glass * 0.84, glass * 0.07, [0.955, 0.965], shine);
        if self.done {
            check(c, o, glass * 0.34, self.color, t);
        }
    }
    /// The lower part of a disc, with a wave as its upper edge.
    fn water(&self, c: &mut Canvas<'_>, o: Point, radius: f32, color: Color, start: f32) {
        let calm = 0.16_f32;
        let half = (1. - calm * calm).sqrt();
        let mut points: Vec<Point> = (0..=36)
            .map(|i| {
                let x = -half + 2. * half * i as f32 / 36.;
                let edge = 1. - (x / half).powi(4);
                let high = 0.02 + 0.045 * self.power;
                let wave = (x * 5.2 + self.clock * 2.4 + start).sin() * high
                    + (x * 2.1 - self.clock * 1.5 + start).sin() * high * 0.6;
                Point::new(o.x + x * radius, o.y + (calm + wave * edge) * radius)
            })
            .collect();
        let from = calm.asin();
        points.extend((0..=40).map(|i| {
            let (sin, cos) = (from + (PI - 2. * from) * i as f32 / 40.).sin_cos();
            Point::new(o.x + cos * radius, o.y + sin * radius)
        }));
        c.fill_polygon(&points, color);
    }
    /// Whether the frame of the door shows a time.
    fn shows_time(&self) -> bool {
        self.part > 0. || self.power > 0.
    }

    fn oven(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let [front, _, metal] = self.front(c, r, t);
        let u = r.height;
        let side = if self.small { 0.09 } else { 0.13 } * u;
        let wide = (r.width - side * 2.).min(u * 1.75);
        let top = r.y + u * if self.small { 0.24 } else { 0.27 };
        let door = Rect::new(
            r.center().x - wide * 0.5,
            top,
            wide,
            r.bottom() - side - top,
        );
        // Knobs above, and the bar to open it.
        let row = r.y + (top - r.y) * 0.52;
        let knobs: &[f32] = if wide < u * 1.4 {
            &[-0.36, 0.36]
        } else {
            &[-0.42, -0.3, 0.42]
        };
        for (i, x) in knobs.iter().enumerate() {
            let o = Point::new(r.center().x + wide * x, row);
            c.fill_circle(o, u * 0.058, metal.mix(front, 0.3));
            c.fill_circle(
                o,
                u * 0.046,
                front.mix(paper(t), if dark { 0.14 } else { 0.8 }),
            );
            let turn = [0.1, 0.62, 0.9][i % 3] * TAU;
            let (sin, cos) = turn.sin_cos();
            let at = |k: f32| Point::new(o.x + sin * u * k, o.y - cos * u * k);
            let ink = if self.power > 0.5 { self.color } else { metal };
            c.draw_line(at(0.012), at(0.036), u * 0.014, ink);
        }
        let bar = wide * if self.small { 0.3 } else { 0.36 };
        let bar = Rect::new(r.center().x - bar * 0.5, row - u * 0.017, bar, u * 0.034);
        c.fill_rounded_rect(bar, CornerRadii::all(u * 0.017), metal);
        let reach = Point::new(wide * 0.85, door.height * 1.1);
        light(
            c,
            r,
            0.,
            door.center(),
            reach,
            self.color,
            0.42 * self.power,
        );
        // The frame is the time, clockwise from the middle of the top.
        let ring = u * 0.05;
        let corner = u * 0.12;
        let path = outline(door, corner);
        let rest = front.mix(self.color, if dark { 0.24 } else { 0.22 });
        c.fill_rounded_rect(
            door.inflate(ring),
            CornerRadii::all(corner + ring),
            front.mix(paper(t), if dark { 0.1 } else { 0.85 }),
        );
        stretch(c, &path, [0., 1.], ring, rest);
        if self.shows_time() && !self.done {
            stretch(c, &path, [self.part, 1.], ring, self.color);
        }
        // Inside.
        let room = door.inset(Insets::all(ring * 1.1));
        let round = CornerRadii::all((corner - ring * 1.1).max(0.));
        let night = n.step(if dark { 1 } else { 12 });
        c.fill_rounded_rect(room, round, night);
        let breath = 0.9 + 0.1 * (self.clock * 1.3).sin();
        let heat = self.power * breath;
        if heat > 0.01 {
            self.glow(c, room, round, heat, t);
        }

        let high = room.height;
        let bars = night.mix(paper(t), 0.22).mix(self.color, 0.5 * heat);
        // The coil above and below.
        for y in [0.09, 0.93] {
            let coil = night
                .mix(paper(t), 0.18)
                .mix(self.color.mix(paper(t), 0.25), heat);
            let y = room.y + high * y;
            let (from, to) = (room.x + high * 0.16, room.right() - high * 0.16);
            c.draw_line(Point::new(from, y), Point::new(to, y), high * 0.026, coil);
        }
        let shelf = room.y + high * 0.76;
        for y in [0., high * 0.05] {
            let y = shelf + y;
            let (from, to) = (room.x + high * 0.08, room.right() - high * 0.08);
            c.draw_line(Point::new(from, y), Point::new(to, y), high * 0.014, bars);
        }
        // A loaf on the shelf. It rises and browns while the time goes.
        let grown = 0.78 + 0.22 * self.part.min(1.);
        let scale = high / 100.;
        let o = Point::new(room.center().x, shelf - high * 0.012);
        let place = |x: f32, y: f32| Point::new(o.x + x * scale, o.y + y * scale * grown);
        let dough = paper(t).mix(warm(t, 0.15), 0.38);
        let crust = warm(t, 0.42).mix(night, 0.36);
        let bread = self
            .state
            .tint(dough.mix(crust, 0.25 + 0.75 * self.part), t);
        let bread = bread.mix(
            night,
            0.42 * (1. - self.power) * if self.done { 0.3 } else { 1. },
        );
        for part in shape(LOAF, place, scale) {
            c.fill_polygon(&part, bread);
        }
        let under = bread.mix(night, 0.25);
        for part in shape(LOAF_FOOT, place, scale) {
            c.fill_polygon(&part, under);
        }
        for x in [-24., -4., 16.] {
            let (a, b) = (
                place(x, -34. + (x * 0.05).powi(2) * 4.),
                place(x + 12., -20.),
            );
            c.draw_line(a, b, scale * 3.4, bread.mix(paper(t), 0.42));
        }
        // The glass in front of it.
        let shine = paper(t).with_alpha(if dark { 0.05 } else { 0.08 });
        let glint = |x: f32, w: f32| {
            let lean = high * 0.42;
            [
                Point::new(room.x + x + lean, room.y),
                Point::new(room.x + x + lean + w, room.y),
                Point::new(room.x + x + w, room.bottom()),
                Point::new(room.x + x, room.bottom()),
            ]
        };
        c.fill_polygon(&glint(high * 0.2, high * 0.24), shine);
        c.fill_polygon(&glint(high * 0.52, high * 0.08), shine);
        if self.done {
            check(c, room.center(), high * 0.24, self.color, t);
        }
    }
    /// Heat in the oven: brightest at the coils.
    fn glow(&self, c: &mut Canvas<'_>, r: Rect, round: CornerRadii, heat: f32, t: &Theme) {
        let (w, h) = (24_u32, 32_u32);
        let hot = self.color.mix(paper(t), 0.12);
        let image = kept(("oven", hot.r, hot.g, hot.b), || {
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let y = (y as f32 + 0.5) / h as f32;
                    let x = (x as f32 + 0.5) / w as f32 * 2. - 1.;
                    let near = (1. - y).powi(3) * 0.55 + y.powi(3) * 0.75;
                    let a = (0.34 + near) * (1. - 0.45 * x * x);
                    rgba.extend([hot.r, hot.g, hot.b, (a.min(1.) * 255.) as u8]);
                }
            }
            ImageData::new(w, h, rgba)
        });
        if let Some(image) = image {
            c.draw_shared_image(&image, r, r, round, heat);
        }
    }
}
/// A disc with a check mark: the work is done.
fn check(c: &mut Canvas<'_>, o: Point, radius: f32, color: Color, t: &Theme) {
    c.fill_circle(o, radius * 1.1, t.palette.surface);
    c.fill_circle(o, radius, color);
    let ink = ink_on(color, t);
    let at = |x: f32, y: f32| Point::new(o.x + x * radius, o.y + y * radius);
    c.draw_line(at(-0.4, 0.02), at(-0.12, 0.3), radius * 0.17, ink);
    c.draw_line(at(-0.12, 0.3), at(0.42, -0.28), radius * 0.17, ink);
}
/// A rectangle with round corners as a line, clockwise from the middle of the top.
fn outline(r: Rect, corner: f32) -> Vec<Point> {
    let corner = corner.min(r.width * 0.5).min(r.height * 0.5);
    let mut out = vec![Point::new(r.center().x, r.y)];
    let centers = [
        (r.right() - corner, r.y + corner),
        (r.right() - corner, r.bottom() - corner),
        (r.x + corner, r.bottom() - corner),
        (r.x + corner, r.y + corner),
    ];
    for (i, (x, y)) in centers.into_iter().enumerate() {
        out.extend((0..=8).map(|k| {
            let (sin, cos) = (PI * 0.5 * (i as f32 + k as f32 / 8.)).sin_cos();
            Point::new(x + sin * corner, y - cos * corner)
        }));
    }
    out.push(out[0]);
    out
}
/// The part of a line between two shares of its length.
fn stretch(c: &mut Canvas<'_>, path: &[Point], [from, to]: [f32; 2], width: f32, color: Color) {
    let length = |p: &[Point]| (p[1].x - p[0].x).hypot(p[1].y - p[0].y);
    let whole: f32 = path.windows(2).map(length).sum();
    let (from, to) = (from.clamp(0., 1.) * whole, to.clamp(0., 1.) * whole);
    let mut gone = 0.;
    for pair in path.windows(2) {
        let long = length(pair);
        let (a, b) = ((from - gone).max(0.), (to - gone).min(long));
        if a < b && long > 0. {
            let at = |far: f32| {
                let k = far / long;
                Point::new(
                    pair[0].x + (pair[1].x - pair[0].x) * k,
                    pair[0].y + (pair[1].y - pair[0].y) * k,
                )
            };
            c.draw_line(at(a), at(b), width, color);
        }
        gone += long;
    }
}
const CLOTH: &str = "M-0.9 -0.1C-1 -0.6 -0.5 -0.95 -0.05 -0.8C0.35 -1 0.9 -0.75 0.88 -0.25C1.1 0.15 0.75 0.7 0.3 0.68C-0.05 0.95 -0.6 0.85 -0.7 0.45C-0.95 0.35 -1 0.1 -0.9 -0.1Z";
/// Hue, size, where it starts and how far from the middle.
const CLOTHES: [(usize, f32, f32, f32); 6] = [
    (4, 0.3, 0.4, 0.6),
    (3, 0.27, 1.9, 0.62),
    (6, 0.31, 3.1, 0.5),
    (2, 0.25, 4.3, 0.64),
    (1, 0.24, 5.2, 0.55),
    (5, 0.22, 2.6, 0.34),
];
const LOAF: &str = "M-46 0C-54 -8 -52 -24 -38 -31C-24 -42 22 -42 37 -31C52 -24 54 -8 46 0Z";
const LOAF_FOOT: &str =
    "M-46 0C-49.5 -3.5 -51 -7 -50.6 -11C-40 -5 40 -5 50.6 -11C51 -7 49.5 -3.5 46 0Z";
/// Milliseconds between two pictures of the work.
const FRAME: f32 = 40.;

impl Widget for HomeAppliance {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            let (part, power) = self.aims();
            self.part.snap_to(part);
            self.power.snap_to(power);
        }
        self.lively = !ctx.theme.motion.reduced;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let ready = self.clock_time();
        let ready_words = ready
            .as_ref()
            .map(|time| format!("{} {time}", self.words.ready));
        let status = self.status().to_owned();
        let busy = self.is_busy();
        let detail = match &self.fact {
            Some((value, _)) if busy => format!("{status}  ·  {value}"),
            _ => status.clone(),
        };
        let told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: if busy { status } else { self.name.clone() },
            more: ready_words.unwrap_or_else(|| if busy { detail.clone() } else { String::new() }),
            detail,
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let known = self.card.state().has_value();
        let mut facts = Vec::new();
        if known && busy {
            facts.push((self.value(), self.words.left.as_str()));
        }
        facts.extend(ready.map(|time| (time, self.words.ready.as_str())));
        if let Some((value, word)) = self.fact.as_ref().filter(|_| known) {
            facts.push((value.clone(), word.as_str()));
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        self.paint_program(c, t, seen);
        if let (Some(minutes), false) = (self.more, self.places.beside.is_empty()) {
            let look = self.controls.look(self.id, MORE, ctx);
            let on = self.controls.enabled(MORE);
            let words = format!("+{}", (self.time)(minutes));
            let place = self.places.beside;
            word_button(c, place, (None, &words), (look, None), on, t, seen);
        }
        if !self.places.button.is_empty() {
            let look = self.controls.look(self.id, BUTTON, ctx);
            let on = self.run == ApplianceRun::Running;
            let tone = (on && self.usable()).then(|| self.color(t));
            let can = self.controls.enabled(BUTTON);
            let icon = if on { IconName::Pause } else { IconName::Play };
            sign_disc(
                c,
                self.card.drawn(BUTTON),
                look,
                tone,
                can,
                t,
                |c, r, ink| {
                    draw_icon(c, r, icon, t.input_border_width(), ink);
                },
            );
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || (self.lively && self.is_running())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (!self.moves() && self.is_running()).then_some(FRAME)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.lively && self.is_running() {
                self.waited += dt_ms.max(0.);
                if self.waited >= FRAME - 1. {
                    self.clock += (std::mem::take(&mut self.waited) / 1000.).min(0.1);
                    response.needs_repaint = true;
                }
            }
        }
        let (part, power) = self.aims();
        response = response
            .merge(tick(&mut self.part, part, e, ctx.theme))
            .merge(tick(&mut self.power, power, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl HomeAppliance {
    /// Whether something is on its way to its place.
    fn moves(&self) -> bool {
        let (part, power) = self.aims();
        self.card.is_moving() || self.part.value() != part || self.power.value() != power
    }
}
