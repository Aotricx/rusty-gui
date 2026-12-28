//! The next alarm: a clock beside the bed whose dial shows the sleep that is left.
use super::home_parts::{
    Act, BUTTON, Controls, DETAIL, Deed, PICTURE, Story, TITLE, Told, Wants, band, card_access,
    card_methods, cool, light, of_hue, on_ring, paper, sign_disc, smooth, text, tick, warm,
    word_button,
};
use super::time_parts::{for_finger, length, minutes_left, next_minute, oval, wedge};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon};
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};
use std::time::Duration;

/// What an alarm does at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlarmStage {
    /// It will ring at its time.
    #[default]
    Set,
    /// It rings.
    Ringing,
    /// It rings again soon.
    Snoozed,
    /// It leaves this one time out.
    Skipped,
}

/// The alarm of an [`AlarmCard`].
#[derive(Clone, Debug)]
pub struct NextAlarm {
    minute: u16,
    left: Duration,
    name: String,
    bedtime: Option<u16>,
    then: String,
}
impl NextAlarm {
    /// Rings at `minute` after midnight, which is this far away.
    #[must_use]
    pub fn new(minute: u16, left: Duration) -> Self {
        Self {
            minute: minute % DAY,
            left,
            name: String::new(),
            bedtime: None,
            then: String::new(),
        }
    }
    /// What it is for, or its days, such as "Work days".
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// When the person goes to bed, in minutes after midnight. The sleep is what lies between
    /// that and the alarm. Without it the sleep begins now.
    #[must_use]
    pub fn with_bedtime(mut self, minute: u16) -> Self {
        self.bedtime = Some(minute % DAY);
        self
    }
    /// The alarm after this one in your words, such as "Tue 7:00 AM".
    #[must_use]
    pub fn then(mut self, next: impl Into<String>) -> Self {
        self.then = next.into();
        self
    }
    /// The time of day it is now, in minutes after midnight.
    fn now(&self) -> f32 {
        let left = self.left.as_secs_f32() / 60.;
        (f32::from(self.minute) - left).rem_euclid(f32::from(DAY))
    }
    /// How much of the time until it is sleep.
    fn sleep(&self) -> Duration {
        let left = minutes_left(self.left);
        let night = self.bedtime.map_or(left, |bed| {
            let minutes = (self.minute + DAY - bed) % DAY;
            Duration::from_secs(u64::from(minutes) * 60)
        });
        night.min(left)
    }
}

/// What a person wants from an [`AlarmCard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmChange {
    /// Leave this one time out, or do not.
    Skip(bool),
    /// Ring again after a while.
    Snooze,
    /// Be quiet. The person is awake.
    Stop,
}

/// The words of an [`AlarmCard`].
#[derive(Clone, Debug)]
pub struct AlarmWords {
    /// When it rings, when it rings again soon, and when it is left out.
    pub stages: [String; 3],
    /// When there is no alarm.
    pub none: String,
    /// Names of the buttons that leave it out once and take that back.
    pub skip: [String; 2],
    /// Name of the button that lets it ring again later.
    pub snooze: String,
    /// Name of the button that ends it.
    pub stop: String,
    /// In the large layout: below the sleep, below the time to go to bed, and in front of the
    /// alarm after this one.
    pub facts: [String; 3],
    /// How long it is until the alarm: "in 7 h 12 min".
    pub until: fn(Duration) -> String,
    /// A length of sleep: "7 h 12 min".
    pub length: fn(Duration) -> String,
}
impl Default for AlarmWords {
    fn default() -> Self {
        Self {
            stages: ["Ringing", "Snoozed", "Skipped"].map(Into::into),
            none: "No alarm".into(),
            skip: ["Skip once", "Do not skip"].map(Into::into),
            snooze: "Snooze".into(),
            stop: "Stop".into(),
            facts: ["Sleep", "Bedtime", "Then"].map(Into::into),
            until: |d| match d.as_secs() {
                0 => "Now".into(),
                _ => format!("In {}", length(d)),
            },
            length,
        }
    }
}

const DAY: u16 = 1440;
const FIRST: usize = 0;
const SECOND: usize = 1;
/// From one picture of the ringing clock to the next.
const FRAME: f32 = 40.;

/// When the next alarm rings and how much sleep is left until then, with a button to leave it
/// out once or, while it rings, to snooze.
///
/// The card counts on from the time you give it. It never rings by itself: say so with
/// [`Self::set_stage`] when your alarm does.
#[derive(Debug)]
pub struct AlarmCard {
    id: WidgetId,
    card: GlanceCard,
    alarm: Option<NextAlarm>,
    stage: AlarmStage,
    words: AlarmWords,
    change: Option<AlarmChange>,
    controls: Controls,
    story: Story,
    second: Rect,
    /// The cap comes down over the bells of a skipped alarm.
    cap: Animated<f32>,
    /// How loud it looks.
    ring: Animated<f32>,
    lively: bool,
    beat: f32,
    waited: f32,
}
impl AlarmCard {
    /// The alarm that rings next, or `None`.
    pub fn new(alarm: impl Into<Option<NextAlarm>>) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            alarm: alarm.into(),
            stage: AlarmStage::Set,
            words: AlarmWords::default(),
            change: None,
            controls: Controls::default(),
            story: Story::default(),
            second: Rect::ZERO,
            cap: still(),
            ring: still(),
            lively: false,
            beat: 0.,
            waited: 0.,
        }
    }
    /// What it does at the moment.
    #[must_use]
    pub fn with_stage(mut self, stage: AlarmStage) -> Self {
        self.stage = stage;
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: AlarmWords) -> Self {
        self.words = words;
        self
    }
    /// The alarm changed, or it is another one.
    pub fn set_alarm(&mut self, alarm: impl Into<Option<NextAlarm>>) {
        self.alarm = alarm.into();
    }
    /// It rings, or is quiet again.
    pub fn set_stage(&mut self, stage: AlarmStage) {
        self.stage = stage;
    }
    /// What it does at the moment.
    #[must_use]
    pub fn stage(&self) -> AlarmStage {
        self.stage
    }
    /// The time until it rings.
    #[must_use]
    pub fn left(&self) -> Option<Duration> {
        self.alarm.as_ref().map(|a| a.left)
    }
    /// What a person did since the last call.
    pub fn take_change(&mut self) -> Option<AlarmChange> {
        self.change.take()
    }
    card_methods!();

    fn counts(&self) -> bool {
        let on = self.alarm.as_ref().is_some_and(|a| !a.left.is_zero());
        on && self.card.state().is_live()
    }
    fn rings(&self) -> bool {
        self.aims()[1] > 0. && self.card.state().is_live()
    }
    /// Where the cap and the bells are going.
    fn aims(&self) -> [f32; 2] {
        let known = self.alarm.is_some() && self.card.state().has_value();
        [AlarmStage::Skipped, AlarmStage::Ringing]
            .map(|stage| f32::from(known && self.stage == stage))
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else { return };
        let (change, stage) = match (self.stage, key) {
            (AlarmStage::Ringing, FIRST) => (AlarmChange::Snooze, AlarmStage::Snoozed),
            (AlarmStage::Ringing | AlarmStage::Snoozed, _) => (AlarmChange::Stop, AlarmStage::Set),
            (AlarmStage::Set, _) => (AlarmChange::Skip(true), AlarmStage::Skipped),
            (AlarmStage::Skipped, _) => (AlarmChange::Skip(false), AlarmStage::Set),
        };
        self.stage = stage;
        self.change = Some(change);
    }
    /// The names of the buttons, the main one first.
    fn buttons(&self) -> [Option<&str>; 2] {
        let w = &self.words;
        if self.alarm.is_none() || !self.card.state().has_value() {
            return [None, None];
        }
        match self.stage {
            AlarmStage::Ringing => [Some(&w.snooze), Some(&w.stop)],
            AlarmStage::Snoozed => [Some(&w.stop), None],
            AlarmStage::Set => [Some(&w.skip[0]), None],
            AlarmStage::Skipped => [Some(&w.skip[1]), None],
        }
    }

    fn time(&self) -> String {
        match &self.alarm {
            _ if !self.card.state().has_value() => "–".into(),
            Some(alarm) => crate::locale::current().minutes(alarm.minute),
            None => self.words.none.clone(),
        }
    }
    /// What it does, or how long it is until then.
    fn about(&self) -> String {
        let Some(alarm) = self.alarm.as_ref() else {
            return String::new();
        };
        let until = (self.words.until)(minutes_left(alarm.left));
        let [ringing, snoozed, skipped] = &self.words.stages;
        match self.stage {
            AlarmStage::Set => until,
            AlarmStage::Ringing => ringing.clone(),
            AlarmStage::Snoozed => format!("{snoozed} · {until}"),
            AlarmStage::Skipped => skipped.clone(),
        }
    }
    fn told(&self) -> Told {
        let name = self.alarm.as_ref().map_or("", |a| a.name.as_str());
        let about = self.about();
        Told {
            // Large has the time on the wall.
            name: if name.is_empty() {
                self.time()
            } else {
                name.into()
            },
            value: self.time(),
            short: about.clone(),
            more: about.clone(),
            detail: self.detail(),
        }
    }
    /// Below the name in Large, where the wall already says how long it is.
    fn detail(&self) -> String {
        match self.alarm.as_ref() {
            Some(alarm) if !alarm.then.is_empty() => {
                format!("{} {}", self.words.facts[2], alarm.then)
            }
            _ => String::new(),
        }
    }
    fn facts(&self) -> Vec<(String, &str)> {
        let Some(alarm) = &self.alarm else {
            return Vec::new();
        };
        if !self.card.state().has_value() {
            return Vec::new();
        }
        let [sleep, bed, _] = &self.words.facts;
        let mut facts = Vec::new();
        if self.stage != AlarmStage::Set {
            return facts;
        }
        if !alarm.left.is_zero() {
            facts.push(((self.words.length)(alarm.sleep()), sleep.as_str()));
        }
        if let Some(at) = alarm.bedtime {
            facts.push((crate::locale::current().minutes(at), bed.as_str()));
        }
        facts
    }
    fn summary(&self) -> String {
        let mut parts = vec![self.time()];
        if let Some(alarm) = self
            .alarm
            .as_ref()
            .filter(|_| self.card.state().has_value())
        {
            parts.push(alarm.name.clone());
            parts.push(self.about());
            parts.push(self.detail());
        }
        let facts = self.facts();
        parts.extend(facts.iter().map(|(value, word)| format!("{word} {value}")));
        parts.extend(self.card.state().words().map(Into::into));
        parts.retain(|p| !p.is_empty());
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let two = self.buttons()[1].is_some();
        let some = self.buttons()[0].is_some();
        let wants = Wants {
            bar: if some { ctx.control_height() } else { 0. },
            beside: None,
            small_button: some,
        };
        let mut story = Story::arrange(&mut self.card, r, ctx, wants);
        self.second = Rect::ZERO;
        let gap = t.spacing.s2;
        match self.card.size() {
            GlanceSize::Small => {}
            GlanceSize::Medium if two => {
                let gap = if ctx.compact { t.spacing.s4 } else { gap };
                let b = story.button;
                self.second = Rect::new(b.right() + gap, b.y, b.width, b.height);
            }
            GlanceSize::Medium => {}
            GlanceSize::Large => {
                if self.facts().is_empty() {
                    // The picture takes the room of what there is not to say.
                    let more = story.facts.height + t.spacing.s3;
                    for key in [PICTURE, TITLE, DETAIL] {
                        let mut place = story.place(key);
                        if key == PICTURE {
                            place.height += more;
                        } else {
                            place.y += more;
                        }
                        self.card.part(key, place, ctx);
                    }
                }
                story.button = story.bar;
                if two {
                    story.button.width = (story.bar.width - gap) * 0.5;
                    let b = story.button;
                    self.second = Rect::new(b.right() + gap, b.y, b.width, b.height);
                }
                if some {
                    self.card.part(BUTTON, story.button, ctx);
                }
            }
        }
        if !some {
            story.button = Rect::ZERO;
        }
        self.story = story;
        self.controls.start();
        let live = self.usable();
        let names = self.buttons().map(|n| n.map(str::to_owned));
        for (key, place) in [(FIRST, story.button), (SECOND, self.second)] {
            let Some(name) = names[key].clone() else {
                continue;
            };
            let place = if ctx.compact {
                for_finger(place, t.control_heights.touch)
            } else {
                place
            };
            self.controls.add(key, place, name, Deed::Press, live);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let size = self.card.size();
        let night = state.tint(
            of_hue(t, night_hue(t), if dark { 0.14 } else { 0.86 }, 0.04),
            t,
        );
        let wall = n.step(if dark { 1 } else { 3 }).mix(night, 0.8);
        c.fill_rect(r, wall);
        let ring = self.ring.value();
        let floor = r.bottom()
            - r.height
                * if size == GlanceSize::Large {
                    0.13
                } else {
                    0.14
                };
        // Small looks at the clock from close by, and its feet are outside.
        let small = size == GlanceSize::Small;
        let radius = r.height * if small { 0.4 } else { 0.315 };
        let x = match size {
            GlanceSize::Large => r.x + r.width * 0.7,
            _ => r.center().x,
        };
        let floor = if small {
            r.y + r.height * 0.65 + radius * 1.12
        } else {
            floor
        };
        let o = Point::new(x, floor - radius * 1.12);
        // Its own light on the wall: of the night, and warm when it rings.
        let glow = state.tint(cool(t, 0.).mix(warm(t, 0.15), ring), t);
        let strength = if dark { 0.4 } else { 0.22 } + 0.2 * ring;
        let reach = radius * 2.6;
        light(c, r, 0., o, Point::new(reach, reach), glow, strength);
        let top = floor - t.spacing.s2;
        let table = Rect::new(r.x, top, r.width, r.bottom() - top);
        c.fill_rect(table, n.step(if dark { 3 } else { 1 }));
        light(
            c,
            table,
            0.,
            Point::new(x, top),
            Point::new(radius * 2., t.spacing.s5),
            glow,
            strength,
        );
        self.paint_clock(c, o, radius, floor, t);
    }
    fn paint_clock(&self, c: &mut Canvas<'_>, o: Point, r: f32, floor: f32, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let shade = n.step(if dark { 1 } else { 12 });
        let ring = self.ring.value();
        // It trembles, but it does not jump.
        let tilt = (self.beat * 21.).sin() * 0.0055 * ring;
        let at = |turn: f32, far: f32| on_ring(o, r * far, turn + tilt);
        let mut body = data_color(t, 7).to_oklch();
        body.l = if dark { 0.6 } else { 0.68 };
        body.c = body.c.min(0.14);
        let body = state.tint(Color::from_oklch(body), t);
        let pale = body.mix(paper(t), 0.4);
        let deep = body.mix(shade, 0.35);
        let metal = n.step(if dark { 9 } else { 8 });
        oval(
            c,
            Point::new(o.x, floor + r * 0.02),
            r * 0.95,
            0.11,
            shade.with_alpha(if dark { 0.6 } else { 0.16 }),
        );
        // Legs, the handle, the hammer and the bells.
        for side in [-1., 1.] {
            let foot = Point::new(o.x + side * r * 0.72, floor);
            c.draw_line(at(0.5 - side * 0.1, 0.8), foot, r * 0.13, metal);
            c.fill_circle(foot, r * 0.085, metal);
        }
        let handle = at(0., 1.2);
        band(c, handle, r * 0.3, r * 0.07, [-0.27, 0.27], metal);
        let swing = (self.beat * 34.).sin() * 0.035 * ring;
        c.draw_line(at(0., 0.95), at(swing, 1.3), r * 0.06, metal);
        c.fill_circle(at(swing, 1.3), r * 0.085, metal);
        for side in [-1., 1.] {
            let turn = side * (0.108 - 0.048 * self.cap.value());
            c.draw_line(at(turn, 0.95), at(turn, 1.2), r * 0.09, metal);
            let bell = at(turn, 1.1);
            // Half a disc that looks away from the clock.
            let dome = |far: f32| -> Vec<Point> {
                let from = turn + tilt - 0.25;
                let edge = |i: i32| on_ring(bell, r * far, from + i as f32 / 48.);
                (0..=24).map(edge).collect()
            };
            c.fill_polygon(&dome(0.34), deep);
            let points: Vec<_> = dome(0.34)
                .iter()
                .map(|p| Point::new(p.x - r * 0.025, p.y - r * 0.02))
                .collect();
            c.fill_polygon(&points, pale.mix(body, 0.5));
            c.fill_circle(at(turn, 1.46), r * 0.05, metal);
            for i in 0..3 {
                // Waves of sound, which run outwards.
                let k = (self.beat * 0.9 + i as f32 / 3.).fract();
                let far = 0.52 + k * 0.5;
                let seen = ring * (1. - k) * smooth(k * 5.) * 0.8;
                let middle = turn + tilt + side * 0.03;
                let wave = state.tint(warm(t, 0.2), t).with_alpha(seen);
                band(
                    c,
                    bell,
                    r * far,
                    r * 0.045,
                    [middle - 0.08, middle + 0.08],
                    wave,
                );
            }
        }
        // The case and its glass.
        c.fill_circle(Point::new(o.x + r * 0.02, o.y + r * 0.035), r, deep);
        c.fill_circle(o, r, body);
        band(c, o, r * 0.95, r * 0.035, [-0.2, 0.05], pale);
        let face = if dark { n.step(2) } else { paper(t) };
        c.fill_circle(o, r * 0.83, deep);
        c.fill_circle(Point::new(o.x, o.y + r * 0.012), r * 0.81, face);
        self.paint_dial(c, o, r * 0.81, tilt, face, t);
        self.paint_cap(c, o, r, t);
    }
    fn paint_dial(&self, c: &mut Canvas<'_>, o: Point, r: f32, tilt: f32, face: Color, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let half = f32::from(DAY) * 0.5;
        let ink = n.step(if dark { 11 } else { 12 });
        let ink = if state.is_live() {
            ink
        } else {
            ink.mix(face, 0.45)
        };
        let night = state.tint(cool(t, 0.), t);
        let known = self.alarm.as_ref().filter(|_| state.has_value());
        let on = !matches!(self.stage, AlarmStage::Skipped | AlarmStage::Ringing);
        if let Some(alarm) = known.filter(|_| on) {
            // The dial has twelve hours. Of a longer time it shows the last ones.
            let end = f32::from(alarm.minute) / half + tilt;
            let turns = |d: Duration| (d.as_secs_f32() / 60. / half).min(0.985);
            let (all, sleep) = (turns(alarm.left), turns(alarm.sleep().min(alarm.left)));
            wedge(
                c,
                o,
                r * 0.96,
                [end - all, end - sleep],
                night.mix(face, 0.8),
            );
            wedge(c, o, r * 0.96, [end - sleep, end], night.mix(face, 0.25));
        }
        for i in 0..12 {
            let turn = i as f32 / 12. + tilt;
            let long = if i % 3 == 0 { 0.17 } else { 0.08 };
            let (a, b) = (
                on_ring(o, r * 0.92, turn),
                on_ring(o, r * (0.92 - long), turn),
            );
            c.draw_line(a, b, r * if i % 3 == 0 { 0.055 } else { 0.035 }, ink);
        }
        let Some(alarm) = known else {
            return;
        };
        let now = alarm.now();
        let accent = state.tint(warm(t, 0.35), t);
        let end = f32::from(alarm.minute) / half + tilt;
        if self.stage != AlarmStage::Skipped {
            c.draw_line(o, on_ring(o, r * 0.66, end), r * 0.045, accent);
            c.fill_circle(on_ring(o, r * 0.66, end), r * 0.085, accent);
        }
        let hour = now / half + tilt;
        let minute = now / 60. + tilt;
        c.draw_line(o, on_ring(o, r * 0.46, hour), r * 0.1, ink);
        c.draw_line(o, on_ring(o, r * 0.74, minute), r * 0.065, ink);
        c.fill_circle(o, r * 0.09, ink);
        c.fill_circle(o, r * 0.045, accent);
    }
    /// A sleeping cap over the bells: this time it does not ring.
    fn paint_cap(&self, c: &mut Canvas<'_>, o: Point, r: f32, t: &Theme) {
        let k = self.cap.value();
        if k <= 0.01 {
            return;
        }
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let shade = t.palette.neutral_scale.step(if dark { 1 } else { 12 });
        let wool = state.tint(cool(t, 0.1), t);
        let wool = if dark { wool.mix(shade, 0.12) } else { wool };
        let (deep, pale) = (wool.mix(shade, 0.25), wool.mix(paper(t), 0.85));
        let lift = (1. - k) * r * 0.7;
        let at = |x: f32, y: f32| Point::new(o.x + x * r, o.y - y * r - lift);
        let seen = |color: Color| color.with_alpha(smooth(k * 1.6));
        // It covers both bells and falls to the right.
        let cone = super::home_parts::shape(
            "M-0.98 0.62C-1 1.2 -0.74 1.62 -0.05 1.64C0.6 1.66 1.12 1.5 1.42 0.96C1.3 1.02 1.18 1.1 1.06 1.12C1.04 0.95 1.02 0.8 0.98 0.62Z",
            at,
            r,
        );
        for shape in &cone {
            c.fill_polygon(shape, seen(wool));
        }
        let fold = super::home_parts::shape(
            "M0.25 1.62C0.72 1.54 1.02 1.38 1.06 1.12C1.18 1.1 1.3 1.02 1.42 0.96C1.12 1.5 0.72 1.68 0.25 1.62Z",
            at,
            r,
        );
        for shape in &fold {
            c.fill_polygon(shape, seen(deep));
        }
        for (x, y) in [
            (-0.66, 1.08),
            (-0.26, 1.4),
            (0.2, 1.1),
            (0.58, 1.36),
            (-0.24, 0.98),
        ] {
            c.fill_circle(at(x, y), r * 0.055, seen(pale));
        }
        c.fill_circle(at(1.43, 0.88), r * 0.17, seen(pale));
        let brim: Vec<_> = {
            let edge = |i: i32, y: f32| {
                let x = i as f32 / 10. - 1.;
                at(x * 1.06, y + 0.12 * (1. - x * x))
            };
            let below = (0..=20).map(|i| edge(i, 0.5));
            below.chain((0..=20).rev().map(|i| edge(i, 0.74))).collect()
        };
        c.fill_polygon(&brim, seen(pale));
    }
}

/// The hue of a night sky.
fn night_hue(t: &Theme) -> f32 {
    cool(t, 0.).to_oklch().h
}

impl Widget for AlarmCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.lively = !ctx.theme.motion.reduced;
        if self.card.bounds().is_empty() {
            let [cap, ring] = self.aims();
            self.cap.snap_to(cap);
            self.ring.snap_to(ring);
        }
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
        let state = self.card.state();
        self.card.paint_picture(c, picture, None, t, |c, r| {
            self.paint_scene(c, r, t);
            if self.card.size() == GlanceSize::Large {
                let s = t.spacing;
                let high = font::line_height(t.type_scale.display);
                let row = Rect::new(r.x + s.s2, r.y + s.s2, r.width * 0.5, high);
                let ink = state.ink(t).with_alpha(seen);
                let font = (t.type_scale.display, FontWeight::SemiBold);
                text(c, t, row, &self.time(), font, ink, 0.);
                let row = Rect::new(
                    row.x,
                    row.bottom(),
                    row.width,
                    font::line_height(t.type_scale.copy),
                );
                let medium = (t.type_scale.copy, FontWeight::Medium);
                if state.is_live() {
                    text(c, t, row, &self.about(), medium, ink, 0.);
                }
            }
        });
        self.story.paint(c, &self.card, &self.told(), t, seen);
        self.story
            .paint_facts(c, &self.card, &self.facts(), t, seen);
        let live = self.usable();
        let names = self.buttons();
        let width = t.input_border_width();
        let icon = |key: usize| match (self.stage, key) {
            (AlarmStage::Set, _) => IconName::BellOff,
            (AlarmStage::Skipped, _) => IconName::Bell,
            (AlarmStage::Ringing, FIRST) => IconName::Clock,
            _ => IconName::Close,
        };
        // The main button of a ringing alarm is the one strong thing on the card.
        let tone = |key: usize| {
            (self.stage == AlarmStage::Ringing && key == FIRST)
                .then(|| state.tint(warm(t, 0.25), t))
        };
        for (key, place) in [(FIRST, self.card.drawn(BUTTON)), (SECOND, self.second)] {
            let Some(name) = names[key].filter(|_| !place.is_empty()) else {
                continue;
            };
            let look = self.controls.look(self.id, key, ctx);
            if self.card.size() == GlanceSize::Large {
                word_button(c, place, (None, name), (look, tone(key)), live, t, seen);
            } else {
                sign_disc(c, place, look, tone(key), live, t, |c, r, ink| {
                    draw_icon(c, r, icon(key), width, ink);
                });
            }
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || self.counts() || (self.lively && self.rings())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.moves() {
            None
        } else if self.lively && self.rings() {
            Some(FRAME)
        } else {
            self.alarm.as_ref().map(|a| next_minute(a.left))
        }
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
            let ms = dt_ms.max(0.);
            let live = self.counts();
            if let Some(alarm) = self.alarm.as_mut().filter(|_| live) {
                let before = minutes_left(alarm.left);
                let dt = Duration::from_secs_f64(f64::from(ms) / 1000.);
                alarm.left = alarm.left.saturating_sub(dt);
                response.needs_repaint |= before != minutes_left(alarm.left);
            }
            if self.lively && self.rings() {
                self.waited += ms;
                if self.waited >= FRAME - 1. {
                    self.beat += std::mem::take(&mut self.waited).min(100.) / 1000.;
                    response.needs_repaint = true;
                }
            }
        }
        let [cap, ring] = self.aims();
        response = response.merge(tick(&mut self.cap, cap, e, ctx.theme));
        response = response.merge(tick(&mut self.ring, ring, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl AlarmCard {
    fn moves(&self) -> bool {
        let [cap, ring] = self.aims();
        self.card.is_moving() || self.cap.value() != cap || self.ring.value() != ring
    }
}
