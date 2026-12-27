//! Coffee by hand: the recipe as a staircase, the scale as a line that climbs it.
use super::daily_parts::{clock, label, sound};
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, eases, is_small, live_card, paint_news, part, steam,
    story_button,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*, theme_presets::data_color};

/// One pour of a [`PourOver`].
#[derive(Clone, Debug, PartialEq)]
pub struct PourStep {
    /// What it is called: "Bloom".
    pub name: String,
    /// The second at which it begins.
    pub from: f32,
    /// The second at which its water is in.
    pub until: f32,
    /// What the scale says then, in grams.
    pub grams: f32,
}
impl PourStep {
    /// A name, from which second to which, and the grams on the scale at its end.
    pub fn new(name: impl Into<String>, from: f32, until: f32, grams: f32) -> Self {
        let from = sound(from, 0.).max(0.);
        Self {
            name: name.into(),
            from,
            until: sound(until, from).max(from),
            grams: sound(grams, 0.).max(0.),
        }
    }
}

/// What happened in a [`PourOver`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PourEvent {
    /// A person began or went on, or stopped.
    Running(bool),
    /// The pour with this number begins. A good moment for a sound.
    Pour(usize),
    /// The coffee is ready.
    Finished,
}

/// The words of a [`PourOver`].
#[derive(Clone, Debug)]
pub struct PourWords {
    /// Before it begins, between two pours, and at the end.
    pub stages: [String; 3],
    /// Names of the button: start, and pause.
    pub buttons: [String; 2],
    /// Below the facts: time, weight, and grams in a second.
    pub facts: [String; 3],
    /// A pour and its goal: "Bloom to 50 g".
    pub pour: fn(&str, f32) -> String,
    /// What comes then: "Second pour in 0:12".
    pub next: fn(&str, &str) -> String,
    /// The time that is left: "0:12 left".
    pub left: fn(&str) -> String,
    /// A weight: "148 g".
    pub grams: fn(f32) -> String,
}
impl Default for PourWords {
    fn default() -> Self {
        Self {
            stages: ["Ready", "Let it drain", "Enjoy"].map(Into::into),
            buttons: ["Start", "Pause"].map(Into::into),
            facts: ["Time", "Poured", "g per second"].map(Into::into),
            pour: |name, grams| format!("{name} to {grams:.0} g"),
            next: |name, time| format!("{name} in {time}"),
            left: |time| format!("{time} left"),
            grams: |g| format!("{g:.0} g"),
        }
    }
}

/// A recipe for coffee by hand, with the weight on the scale against it. The card counts the
/// time by itself; a scale is welcome and not needed.
///
/// ```
/// use rusty_gui::{PourEvent, PourOver, PourStep};
/// let mut brew = PourOver::new("Morning cup", 180., [
///     PourStep::new("Bloom", 0., 12., 50.),
///     PourStep::new("Second pour", 45., 75., 150.),
/// ]);
/// brew.set_running(true);
/// brew.set_poured(Some(18.));
/// for event in brew.take_events() {
///     if let PourEvent::Pour(_) = event {
///         // Play a sound.
///     }
/// }
/// ```
#[derive(Debug)]
pub struct PourOver {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The stream of water, and the weight.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    steps: Vec<PourStep>,
    /// Seconds until it has run through.
    whole: f32,
    gone: f32,
    running: bool,
    poured: Option<f32>,
    /// The second and the weight, as the scale said them.
    trace: Vec<(f32, f32)>,
    events: Vec<PourEvent>,
    words: PourWords,
    places: Story,
}
/// Seconds between two marks of the scale.
const APART: f32 = 0.5;

impl PourOver {
    const EASES: usize = 2;
    /// A name, the second at which the coffee is ready, and the pours in their order.
    pub fn new(
        name: impl Into<String>,
        whole: f32,
        steps: impl IntoIterator<Item = PourStep>,
    ) -> Self {
        let steps: Vec<_> = steps.into_iter().collect();
        let last = steps.last().map_or(1., |s| s.until);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            steps,
            whole: sound(whole, last).max(last).max(1.),
            gone: 0.,
            running: false,
            poured: None,
            trace: Vec::new(),
            events: Vec::new(),
            words: PourWords::default(),
            places: Story::default(),
        }
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: PourWords) -> Self {
        self.words = words;
        self
    }
    /// The seconds since the start.
    #[must_use]
    pub fn with_elapsed(mut self, seconds: f32) -> Self {
        self.set_elapsed(seconds);
        self
    }
    /// What the scale said until now: seconds and grams.
    #[must_use]
    pub fn with_trace(mut self, trace: impl IntoIterator<Item = (f32, f32)>) -> Self {
        let fine = |(t, g): &(f32, f32)| t.is_finite() && g.is_finite();
        self.trace = trace.into_iter().filter(fine).collect();
        self.poured = self.trace.last().map(|m| m.1);
        self
    }
    /// The seconds since the start.
    pub fn set_elapsed(&mut self, seconds: f32) {
        self.gone = sound(seconds, 0.).clamp(0., self.whole);
    }
    /// Starts it, goes on or pauses.
    pub fn set_running(&mut self, on: bool) {
        self.running = on && !self.is_finished();
    }
    /// Whether the time runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }
    /// Whether the coffee is ready.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.gone >= self.whole
    }
    /// The grams on the scale, or `None` without one. Then the picture follows the recipe.
    pub fn set_poured(&mut self, grams: Option<f32>) {
        self.poured = grams.map(|g| sound(g, 0.).max(0.));
        if let (Some(g), true) = (self.poured, self.running) {
            match self.trace.last_mut() {
                Some(last) if self.gone - last.0 < APART => last.1 = g,
                _ => self.trace.push((self.gone, g)),
            }
        }
    }
    /// What happened since the last call.
    pub fn take_events(&mut self) -> Vec<PourEvent> {
        std::mem::take(&mut self.events)
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    /// The weight that the recipe asks for at a second.
    fn target(&self, at: f32) -> f32 {
        let mut before = 0.;
        for step in &self.steps {
            if at < step.from {
                return before;
            }
            if at < step.until {
                let k = (at - step.from) / (step.until - step.from);
                return before + (step.grams - before) * k;
            }
            before = step.grams;
        }
        before
    }
    fn goal(&self) -> f32 {
        self.steps.last().map_or(1., |s| s.grams).max(1.)
    }
    fn weight(&self) -> f32 {
        self.poured.unwrap_or_else(|| self.target(self.gone))
    }
    /// The pour of now: its number, and whether its water still runs.
    fn step(&self) -> Option<(usize, bool)> {
        let i = self.steps.iter().rposition(|s| s.from <= self.gone)?;
        Some((i, self.gone < self.steps[i].until))
    }
    /// Grams in a second, over the last two seconds.
    fn flow(&self) -> f32 {
        if !self.running {
            return 0.;
        }
        let Some(last) = self.trace.last().filter(|_| self.poured.is_some()) else {
            return (self.target(self.gone + 0.5) - self.target(self.gone - 0.5)).max(0.);
        };
        let first = self.trace.iter().rev().find(|m| last.0 - m.0 >= 2.);
        first.map_or(0., |m| ((last.1 - m.1) / (last.0 - m.0)).max(0.))
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [part(self.flow() / 3.), self.weight()]
    }
    fn runs(&self) -> Option<f32> {
        (self.running && self.card.state().is_live()).then_some(if self.beat.lively {
            40.
        } else {
            500.
        })
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
        let before = self.gone;
        self.gone = (self.gone + seconds).min(self.whole);
        for (i, step) in self.steps.iter().enumerate() {
            if step.from > before && step.from <= self.gone {
                self.events.push(PourEvent::Pour(i));
            }
        }
        if self.is_finished() {
            self.running = false;
            self.events.push(PourEvent::Finished);
        }
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(BUTTON) = act {
            if self.is_finished() {
                self.gone = 0.;
                self.trace.clear();
                self.poured = self.poured.map(|_| 0.);
            }
            let begins = self.gone == 0. && !self.running;
            self.running = !self.running;
            self.events.push(PourEvent::Running(self.running));
            if begins && self.steps.first().is_some_and(|s| s.from <= 0.) {
                self.events.push(PourEvent::Pour(0));
            }
        }
    }
    /// What to do now, and until when.
    fn says(&self) -> [String; 2] {
        let [ready, drain, done] = &self.words.stages;
        let words = &self.words;
        if !self.known() {
            return [self.name.clone(), String::new()];
        }
        if self.is_finished() {
            return [done.clone(), (words.grams)(self.weight())];
        }
        if self.gone == 0. && !self.running {
            let all = format!("{}  ·  {}", clock(self.whole), (words.grams)(self.goal()));
            return [ready.clone(), all];
        }
        let left = |until: f32| clock((until - self.gone).ceil());
        match self.step() {
            Some((i, true)) => {
                let step = &self.steps[i];
                let pour = (words.pour)(&step.name, step.grams);
                [pour, (words.left)(&left(step.until))]
            }
            other => {
                let next = other.map_or(0, |(i, _)| i + 1);
                let then = match self.steps.get(next) {
                    Some(step) => (words.next)(&step.name, &left(step.from)),
                    None => (words.left)(&left(self.whole)),
                };
                [drain.clone(), then]
            }
        }
    }
    fn aloud(&self) -> String {
        if self.running || self.is_finished() {
            self.says()[0].clone()
        } else {
            String::new()
        }
    }
    fn summary(&self) -> String {
        super::spoken([self.name.as_str(), &self.says()[0]])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            beside: Some(0.),
            ..Wants::default()
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let usable = self.usable() && !self.steps.is_empty();
        let name = &self.words.buttons[usize::from(self.running)];
        let room = button_room(&self.places, ctx);
        self.controls.add(BUTTON, room, name, Deed::Press, usable);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let r = self.card.drawn(PICTURE);
        let ink = Tones::new(t, &self.card);
        if is_small(&self.card) {
            self.paint_tools(c, r, &ink);
        } else {
            let large = self.card.size() == GlanceSize::Large;
            let left = (r.width * if large { 0.42 } else { 0.46 }).round();
            self.paint_tools(c, Rect::new(r.x, r.y, left, r.height), &ink);
            let chart = Rect::new(r.x + left, r.y, r.width - left, r.height);
            self.paint_stairs(c, chart, &ink, seen);
        }
        let [what, until] = self.says();
        let known = self.known();
        let time = if known {
            clock(self.gone)
        } else {
            "–".into()
        };
        let mut told = Told {
            name: what.clone(),
            value: time.clone(),
            short: what.clone(),
            more: String::new(),
            detail: until,
        };
        if self.card.size() == GlanceSize::Medium {
            told.name.clone_from(&self.name);
            // The words of a pour may need two lines.
            paint_news(c, &self.card, &self.places, (&mut told, &what), t, seen);
        } else {
            self.places.paint(c, &self.card, &told, t, seen);
        }
        let icon = if self.running {
            IconName::Pause
        } else {
            IconName::Play
        };
        let tone = Some(t.palette.accent);
        let parts = (&self.card, &self.controls, self.id);
        story_button(c, parts, icon, tone, ctx);
        if known {
            let [a, b, d] = &self.words.facts;
            let facts = [
                (time, a.as_str()),
                ((self.words.grams)(self.weight()), b.as_str()),
                (format!("{:.1}", self.flow()), d.as_str()),
            ];
            self.places.paint_facts(c, &self.card, &facts, t, seen);
        }
    }

    fn paint_stairs(&self, c: &mut Canvas<'_>, r: Rect, ink: &Tones<'_>, seen: f32) {
        let t = ink.t;
        let (p, s) = (&t.palette, t.spacing);
        let large = self.card.size() == GlanceSize::Large;
        let foot = if large { s.s6 } else { s.s2 };
        let r = Rect::new(r.x + s.s2, r.y, r.width - s.s4, r.height - foot);
        let most = self.goal() * 1.16;
        let at = |sec: f32, g: f32| {
            let (x, y) = (sec / self.whole, g / most);
            Point::new(r.x + r.width * x.min(1.), r.bottom() - r.height * y.min(1.))
        };
        // The recipe: a soft staircase.
        let mut line = vec![at(0., 0.)];
        let mut before = 0.;
        for step in &self.steps {
            line.push(at(step.from, before));
            line.push(at(step.until, step.grams));
            before = step.grams;
        }
        line.push(at(self.whole, before));
        let mut area = line.clone();
        area.push(Point::new(r.right(), r.bottom()));
        area.push(Point::new(r.x, r.bottom()));
        let water = ink.state.tint(data_color(t, 0), t);
        c.fill_polygon(&area, water.with_alpha(if ink.dark { 0.16 } else { 0.12 }));
        crate::widgets::fields::draw_way(c, &line, 1.5, water.with_alpha(0.55));
        c.fill_rect(Rect::new(r.x, r.bottom(), r.width, 1.), p.border);
        let font = (t.type_scale.meta, FontWeight::Medium);
        for step in &self.steps {
            let o = at(step.until, step.grams);
            let words = format!("{:.0}", step.grams);
            let muted = p.muted.with_alpha(seen);
            label(c, Point::new(o.x - s.s2, o.y - s.s2), &words, font, muted);
            if large {
                let o = at(step.from, 0.);
                let time = clock(step.from);
                let half = crate::font::measure_text(&time, font.0, font.1).width * 0.5;
                let o = Point::new(o.x.max(r.x + half), o.y + foot * 0.5);
                label(c, o, &time, font, muted);
            }
        }
        if !self.known() || self.gone == 0. {
            return;
        }
        // What the scale says, or the recipe up to now without one.
        let coffee = ink.of(1, [0.52, 0.7], 0.11);
        let mut way: Vec<_> = self.trace.iter().map(|m| at(m.0, m.1)).collect();
        if self.poured.is_none() {
            way = (0..=60)
                .map(|i| self.gone * i as f32 / 60.)
                .map(|sec| at(sec, self.target(sec)))
                .collect();
        }
        let head = at(
            self.gone,
            if self.poured.is_some() {
                self.now()[1]
            } else {
                self.weight()
            },
        );
        way.push(head);
        crate::widgets::fields::draw_way(c, &way, 3., coffee);
        c.fill_circle(head, 6., p.surface);
        c.fill_circle(head, 4.5, coffee);
    }

    /// The dripper on its carafe, with the stream of water.
    fn paint_tools(&self, c: &mut Canvas<'_>, r: Rect, ink: &Tones<'_>) {
        let known = self.known();
        let [stream, weight] = if known { self.now() } else { [0.; 2] };
        let full = part(weight / self.goal());
        // What has run through lags behind what is poured.
        let end = part(self.gone / self.whole);
        let through = full * (0.62 + 0.38 * end) * part(self.gone / 14.);
        let wet = (full - through).max(0.) * 2.2;
        let begun = known && self.gone > 0.;
        let clock = self.beat.clock;
        let paper = ink.of(1, [0.93, 0.8], 0.035);
        let pot = [ink.steel(0.98), ink.steel(0.72)];
        let mut f = Field::new(c, r, 100.);
        let glass = ink.steel(0.86);
        // The carafe: a flask with a round belly.
        const BELLY: &str = "M-10 47H10L10.6 53C11.6 58 22.5 66 24 80C24.8 88 22 94 16 94H-16C-22 \
             94 -24.8 88 -24 80C-22.5 66 -11.6 58 -10.6 53Z";
        f.c.draw_elevation_shadow(
            f.area(-20., 88., 40., 6.),
            CornerRadii::all(4.),
            2,
            ink.t.mode,
        );
        f.fill(BELLY, glass.with_alpha(if ink.dark { 0.24 } else { 0.5 }));
        // The coffee in it, up to its level.
        let up = 92. - 26. * part(through);
        if through > 0.01 {
            let mut side = Vec::new();
            for i in 0..=16 {
                let y = up + (92. - up) * i as f32 / 16.;
                side.push((Self::belly(y) - 1.6, y));
            }
            let mut pool = side.clone();
            pool.extend(side.iter().rev().map(|(x, y)| (-x, *y)));
            let coffee = ink.of(1, [0.36, 0.42], 0.075);
            f.poly(&pool, coffee);
            // The surface, seen from a little above.
            let half = Self::belly(up) - 1.6;
            let (o, wide) = (f.at(0., up), half * f.scale);
            super::time_parts::oval(f.c, o, wide, 0.12, coffee.mix(ink.white(), 0.22));
        }
        // Shine on the glass, and marks for the cups.
        let shine = ink.white().with_alpha(0.5);
        f.ribbon(
            &[(-18.8, 72.), (-20.6, 78.), (-20.6, 85.), (-19., 89.)],
            [1.6, 1.2],
            shine,
        );
        for y in [72., 79., 86.] {
            f.line((6., y), (13., y), 0.7, ink.night().with_alpha(0.3));
        }
        f.rect([-11.5, 45.6, 23., 2.6], 1.2, ink.steel(0.5));
        // A drop, or a thin stream, from the dripper into the carafe.
        if begun && !self.is_finished() && through < 0.99 {
            let coffee = ink.of(1, [0.36, 0.5], 0.08);
            if wet > 0.12 {
                f.line((0., 46.), (0., up), 1.1, coffee);
            } else {
                let fall = (clock * 1.7).fract();
                f.dot(0., 48. + (up - 48.) * fall * fall, 1.1, coffee);
            }
        }
        // The dripper: a cone of white clay with paper in it. Its front is open to look in.
        f.fill("M-25.6 10.6H25.6L7.6 41H-7.6Z", paper);
        if known {
            let bed = ink.of(1, [0.34, 0.36], 0.06);
            let half = |y: f32| 23.4 * (41. - y) / 30.4 + 3.6 * (y - 10.6) / 30.4;
            // Wet grounds, and the water above them.
            let top = 27.;
            let level = top - 11. * part(wet);
            if wet > 0.02 {
                let brew = ink.of(1, [0.5, 0.5], 0.09);
                let pool = [
                    (-half(level), level),
                    (half(level), level),
                    (half(top), top),
                    (-half(top), top),
                ];
                f.poly(&pool, brew);
                let foam = brew.mix(ink.white(), 0.4);
                f.line((-half(level), level), (half(level), level), 1.4, foam);
            }
            f.poly(
                &[(-half(top), top), (half(top), top), (3.6, 41.), (-3.6, 41.)],
                bed,
            );
            for i in 0..14 {
                let y = top + 1.5 + 10. * super::time_parts::chance(i, 5);
                let x = (super::time_parts::chance(i, 6) * 2. - 1.) * (half(y) - 1.5);
                f.dot(x, y, 0.7, bed.mix(ink.white(), 0.2));
            }
        }
        // The two walls of the cone, its foot and its handle.
        f.fill("M-28 11H-23.4L-5.4 41.4H-9.6Z", pot[0]);
        f.fill("M28 11H23.4L5.4 41.4H9.6Z", pot[1]);
        f.ribbon(
            &[(23.5, 18.), (31., 17.), (33.6, 22.), (30., 28.), (18., 30.)],
            [3., 2.4],
            pot[1],
        );
        f.rect([-15., 41., 30., 3.6], 1.6, pot[0].mix(pot[1], 0.4));
        f.rect([-15., 43.2, 30., 1.4], 0.7, pot[1].mix(ink.night(), 0.18));
        if stream > 0.02 {
            let water = ink.of(0, [0.72, 0.78], 0.09);
            let end = 27. - 11. * part(wet);
            let sway = (clock * 2.2).sin() * 7.;
            let flow: Vec<_> = (0..=10)
                .map(|i| {
                    let k = i as f32 / 10.;
                    (sway * (0.7 + 0.3 * k), -2. + (end + 2.) * k)
                })
                .collect();
            let wide = 1.1 + 1.5 * stream;
            f.ribbon(&flow, [wide, wide * 0.7], water);
            let (x, y) = (sway, end);
            let o = f.at(x, y);
            super::time_parts::oval(f.c, o, 4. * f.scale, 0.3, ink.white().with_alpha(0.45));
        }
        if begun && self.card.state().is_live() && !is_small(&self.card) {
            let air = ink.steel(0.8).with_alpha(if ink.dark { 0.22 } else { 0.4 });
            steam(&mut f, (-14., 12.), 14., clock, air);
            steam(&mut f, (12., 12.), 13., clock + 1.4, air);
        }
    }
    /// Half the width of the carafe at a height.
    fn belly(y: f32) -> f32 {
        let k = ((y - 53.) / 27.).clamp(0., 1.);
        let wide = 10.6 + 13.4 * super::home_parts::smooth(k.powf(0.8));
        let base = ((y - 86.) / 8.).clamp(0., 1.);
        wide - 7. * base * base
    }
}
live_card!(PourOver);
