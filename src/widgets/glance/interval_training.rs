//! Interval training as a road: the hard and the easy parts come towards you.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, smooth,
    text, tick, word_button, word_width,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, eases, is_small, live_card, story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};
use std::time::Duration;

/// How hard a part of an [`IntervalTraining`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Effort {
    /// To get your breath back.
    #[default]
    Rest,
    /// Easy, such as to warm up.
    Easy,
    /// Steady.
    Steady,
    /// All you have.
    Hard,
}
impl Effort {
    /// Blue, green, orange and red.
    const fn hue(self) -> usize {
        match self {
            Self::Rest => 0,
            Self::Easy => 5,
            Self::Steady => 1,
            Self::Hard => 7,
        }
    }
    const fn high(self) -> f32 {
        match self {
            Self::Rest => 0.34,
            Self::Easy => 0.5,
            Self::Steady => 0.74,
            Self::Hard => 1.,
        }
    }
}

/// One part of an [`IntervalTraining`].
#[derive(Clone, Debug, PartialEq)]
pub struct IntervalPart {
    name: String,
    long: f64,
    effort: Effort,
}
impl IntervalPart {
    /// Its name, how long it takes and how hard it is.
    pub fn new(name: impl Into<String>, long: Duration, effort: Effort) -> Self {
        Self {
            name: name.into(),
            long: long.as_secs_f64().max(1.),
            effort,
        }
    }
}

/// What happened in an [`IntervalTraining`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntervalEvent {
    /// A person began or went on, or took a break.
    Running(bool),
    /// The part with this number began. A good moment for a sound.
    Part(usize),
    /// All is done.
    Finished,
}

/// The words of an [`IntervalTraining`].
#[derive(Clone, Debug)]
pub struct IntervalWords {
    /// Before it begins, in a break and at the end.
    pub stages: [String; 3],
    /// Names of the buttons: start, pause, next part.
    pub buttons: [String; 3],
    /// Below the facts: the round, what is left of all, and what comes then.
    pub facts: [String; 3],
    /// The hard part and how many there are: "3 of 8".
    pub round: fn(usize, usize) -> String,
    /// What comes then: "Then Rest".
    pub then: fn(&str) -> String,
}
impl Default for IntervalWords {
    fn default() -> Self {
        Self {
            stages: ["Ready", "Paused", "Done"].map(Into::into),
            buttons: ["Start", "Pause", "Next"].map(Into::into),
            facts: ["Round", "Left", "Then"].map(Into::into),
            round: |n, all| format!("{n} of {all}"),
            then: |name| format!("Then {name}"),
        }
    }
}

/// Hard parts and rests, one after the other, with the time that is left in each.
///
/// The card keeps the time by itself. Ask [`Self::take_events`] to play a sound when a part
/// begins.
///
/// ```
/// use rusty_gui::{IntervalEvent, IntervalTraining};
/// use std::time::Duration;
/// let s = Duration::from_secs;
/// let mut run = IntervalTraining::rounds("Sprints", 8, ("Sprint", s(40)), ("Rest", s(20)));
/// run.set_running(true);
/// for event in run.take_events() {
///     if let IntervalEvent::Part(_) = event {
///         // Play a sound.
///     }
/// }
/// ```
#[derive(Debug)]
pub struct IntervalTraining {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The colors of the sky: from one effort to the next.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    parts: Vec<IntervalPart>,
    /// Seconds since the start, without breaks.
    gone: f64,
    running: bool,
    words: IntervalWords,
    events: Vec<IntervalEvent>,
    places: Story,
}
const NEXT: usize = 4;
/// Milliseconds between two pictures of the road.
const FRAME: f32 = 33.;

impl IntervalTraining {
    const EASES: usize = 1;
    /// A name and the parts in their order.
    pub fn new(name: impl Into<String>, parts: impl IntoIterator<Item = IntervalPart>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            parts: parts.into_iter().collect(),
            gone: 0.,
            running: false,
            words: IntervalWords::default(),
            events: Vec::new(),
            places: Story::default(),
        }
    }
    /// So many rounds of a hard part and a rest. The last rest is left out.
    pub fn rounds(
        name: impl Into<String>,
        count: usize,
        (hard, long): (&str, Duration),
        (rest, pause): (&str, Duration),
    ) -> Self {
        let round = |i| {
            let part = IntervalPart::new(hard, long, Effort::Hard);
            let after = IntervalPart::new(rest, pause, Effort::Rest);
            [Some(part), (i + 1 < count).then_some(after)]
        };
        Self::new(name, (0..count).flat_map(round).flatten())
    }
    /// The time since the start, without breaks.
    #[must_use]
    pub fn with_elapsed(mut self, gone: Duration) -> Self {
        self.set_elapsed(gone);
        self
    }
    /// Whether it runs.
    #[must_use]
    pub fn with_running(mut self, on: bool) -> Self {
        self.set_running(on);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: IntervalWords) -> Self {
        self.words = words;
        self
    }
    /// The time since the start, without breaks.
    pub fn set_elapsed(&mut self, gone: Duration) {
        self.gone = gone.as_secs_f64().min(self.whole());
    }
    /// Starts it, goes on or takes a break.
    pub fn set_running(&mut self, on: bool) {
        self.running = on && !self.is_finished();
    }
    /// Whether it runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }
    /// Whether all parts are done.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.gone >= self.whole()
    }
    /// The number of the part it is in.
    #[must_use]
    pub fn part(&self) -> Option<usize> {
        self.at().map(|(i, _)| i)
    }
    /// The time since the start, without breaks.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        Duration::from_secs_f64(self.gone.max(0.))
    }
    /// What happened since the last call, in order.
    pub fn take_events(&mut self) -> Vec<IntervalEvent> {
        std::mem::take(&mut self.events)
    }
    card_methods!();

    fn whole(&self) -> f64 {
        self.parts.iter().map(|p| p.long).sum()
    }
    /// The part of now and the seconds that are left in it.
    fn at(&self) -> Option<(usize, f64)> {
        let mut end = 0.;
        for (i, part) in self.parts.iter().enumerate() {
            end += part.long;
            if self.gone < end {
                return Some((i, end - self.gone));
            }
        }
        None
    }
    fn effort(&self) -> Effort {
        self.at()
            .map_or(Effort::Easy, |(i, _)| self.parts[i].effort)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.at().map_or(self.parts.len(), |(i, _)| i) as f32]
    }
    fn runs(&self) -> Option<f32> {
        if !self.running || !self.card.state().is_live() {
            return None;
        }
        // The time goes on without a picture that moves.
        Some(if self.beat.lively { FRAME } else { 200. })
    }
    fn pass(&mut self, seconds: f32) {
        self.go(self.gone + f64::from(seconds));
        self.beat.clock += seconds.min(0.1);
    }
    /// Goes on to a time and notes what began on the way.
    fn go(&mut self, to: f64) {
        let before = self.at().map(|(i, _)| i);
        self.gone = to.min(self.whole());
        match (before, self.at().map(|(i, _)| i)) {
            (Some(a), Some(b)) => self.events.extend((a + 1..=b).map(IntervalEvent::Part)),
            (Some(_), None) => {
                self.running = false;
                self.events.push(IntervalEvent::Finished);
            }
            _ => {}
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(BUTTON) => {
                if self.is_finished() {
                    self.gone = 0.;
                }
                let begins = self.gone == 0. && !self.running;
                self.running = !self.running;
                self.events.push(IntervalEvent::Running(self.running));
                if begins {
                    self.events.push(IntervalEvent::Part(0));
                }
            }
            Act::Press(_) => {
                if let Some((_, left)) = self.at() {
                    self.go(self.gone + left);
                }
            }
            _ => {}
        }
    }
    /// Minutes and seconds, rounded up, so that a part ends at 0:00.
    fn time(seconds: f64) -> String {
        let s = seconds.max(0.).ceil() as u64;
        match (s / 3600, s / 60 % 60, s % 60) {
            (0, m, s) => format!("{m}:{s:02}"),
            (h, m, s) => format!("{h}:{m:02}:{s:02}"),
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    /// What it does when it is not in the middle of a part.
    fn stage(&self) -> Option<&str> {
        let [ready, paused, done] = &self.words.stages;
        if self.is_finished() {
            Some(done)
        } else if self.running {
            None
        } else if self.gone == 0. {
            Some(ready)
        } else {
            Some(paused)
        }
    }
    fn part_name(&self) -> &str {
        self.at().map_or("", |(i, _)| self.parts[i].name.as_str())
    }
    /// The hard part of now, or the one that comes, and how many there are.
    fn round(&self) -> Option<String> {
        let top = self
            .parts
            .iter()
            .map(|p| p.effort.high())
            .fold(0., f32::max);
        let is_hard = |p: &&IntervalPart| p.effort.high() >= top;
        let all = self.parts.iter().filter(is_hard).count();
        let (i, _) = self.at()?;
        let now = self.parts[..=i].iter().filter(is_hard).count().max(1);
        (all > 1).then(|| (self.words.round)(now, all))
    }
    fn next(&self) -> Option<&IntervalPart> {
        self.at().and_then(|(i, _)| self.parts.get(i + 1))
    }
    fn value(&self) -> String {
        match self.at() {
            _ if !self.known() => "–".into(),
            Some(_) if self.gone == 0. && !self.running => Self::time(self.whole()),
            Some((_, left)) => Self::time(left),
            None => self.words.stages[2].clone(),
        }
    }
    fn aloud(&self) -> String {
        match (self.running, self.is_finished()) {
            (true, _) => super::spoken([self.part_name(), &self.round().unwrap_or_default()]),
            (_, true) => self.words.stages[2].clone(),
            _ => String::new(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        // The seconds are left out, or a screen reader would never be silent.
        super::spoken([
            self.name.as_str(),
            self.stage().unwrap_or_default(),
            self.part_name(),
            &self.round().unwrap_or_default(),
            &self
                .next()
                .map(|p| (self.words.then)(&p.name))
                .unwrap_or_default(),
        ])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let next = &self.words.buttons[2];
        let wants = Wants {
            bar: t.spacing.s8,
            beside: Some(word_width(false, next, t)),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let usable = self.usable() && !self.parts.is_empty();
        if !self.places.beside.is_empty() {
            let more = ((ctx.control_height() - self.places.beside.height) * 0.5).max(0.);
            let place = self.places.beside.inflate(more);
            let can = usable && !self.is_finished();
            self.controls.add(NEXT, place, next, Deed::Press, can);
        }
        let place = button_room(&self.places, ctx);
        let name = &self.words.buttons[usize::from(self.running)];
        self.controls.add(BUTTON, place, name, Deed::Press, usable);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let a = t.type_scale;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t, seen));
        let known = self.known();
        let round = self.round().filter(|_| known).unwrap_or_default();
        let then = self.next().map(|p| (self.words.then)(&p.name));
        let doing = self.stage().unwrap_or_else(|| self.part_name());
        let begun = self.gone > 0.;
        let joined = if round.is_empty() || !begun {
            doing.to_owned()
        } else {
            format!("{doing}  ·  {round}")
        };
        let told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: if self.is_finished() {
                self.name.clone()
            } else {
                joined
            },
            more: match self.stage() {
                Some(stage) if !self.is_finished() => stage.into(),
                _ => then.unwrap_or_default(),
            },
            // The round stands among the facts.
            detail: match self.stage() {
                Some(stage) if begun && !self.is_finished() => {
                    format!("{stage}  ·  {}", self.part_name())
                }
                _ => doing.to_owned(),
            },
        };
        let mut told = told;
        if self.card.size() == GlanceSize::Medium && known && !self.is_finished() {
            told.name = self.part_name().to_owned();
        }
        self.places.paint(c, &self.card, &told, t, seen);
        let [round_word, left_word, then_word] = &self.words.facts;
        let mut facts = Vec::new();
        if known && !self.is_finished() {
            if !round.is_empty() {
                facts.push((round, round_word.as_str()));
            }
            facts.push((Self::time(self.whole() - self.gone), left_word.as_str()));
            if let Some(next) = self.next() {
                let words = format!("{} {}", next.name, Self::time(next.long));
                facts.push((words, then_word.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        self.paint_plan(c, t, seen);
        if self.controls.has(NEXT) {
            let look = self.controls.look(self.id, NEXT, ctx);
            let can = self.controls.enabled(NEXT);
            let words = &self.words.buttons[2];
            let place = self.places.beside;
            word_button(c, place, (None, words), (look, None), can, t, seen);
        }
        let ink = Tones::new(t, &self.card);
        let tone = self
            .running
            .then(|| ink.of(self.effort().hue(), [0.64, 0.74], 0.16));
        let icon = if self.running {
            IconName::Pause
        } else {
            IconName::Play
        };
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, icon, tone, ctx);
        // In the large layout the time stands in the sky.
        if self.card.size() == GlanceSize::Large && known {
            let size = a.display * 1.25;
            let place = Rect::new(
                picture.x + t.spacing.s2,
                picture.y + t.spacing.s1_5,
                picture.width - t.spacing.s4,
                font::line_height(size),
            );
            let words = self.value();
            let bold = (size, FontWeight::SemiBold);
            let ink = self.card.state().ink(t).with_alpha(seen);
            text(c, t, place, &words, bold, ink, 0.);
        }
    }
    /// The whole training from the start to the end, as high as each part is hard.
    fn paint_plan(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.places.bar;
        if r.is_empty() || self.parts.is_empty() {
            return;
        }
        let ink = Tones::new(t, &self.card);
        let whole = self.whole().max(1.);
        let (known, gone) = (self.known(), self.gone / whole);
        let x = |k: f64| r.x + r.width * k as f32;
        let gap = if self.parts.len() > 40 { 0.6 } else { 1.6 };
        let mut from = 0.;
        for part in &self.parts {
            let to = from + part.long / whole;
            let high = (r.height * part.effort.high()).round();
            let wide = (x(to) - x(from) - gap).max(0.8);
            let place = Rect::new(x(from), r.bottom() - high, wide, high);
            let color = ink.of(part.effort.hue(), [0.66, 0.74], 0.15);
            let round = CornerRadii::all((wide * 0.5).min(3.));
            let pale = t.palette.surface.mix(color, 0.3).with_alpha(seen);
            c.fill_rounded_rect(place, round, pale);
            if known {
                // What is still to come is strong.
                let cut = x(gone.clamp(from, to));
                if cut < place.right() {
                    let ahead = Rect::new(cut, place.y, place.right() - cut, place.height);
                    c.push_clip(ahead);
                    c.fill_rounded_rect(place, round, color.with_alpha(seen));
                    c.pop_clip();
                }
            }
            from = to;
        }
        if known && gone > 0. && gone < 1. {
            let mark = Rect::new(x(gone) - 1., r.y - 3., 2., r.height + 3.);
            let ink = t.palette.text.with_alpha(seen);
            c.fill_rounded_rect(mark, CornerRadii::all(1.), ink);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let ink = Tones::new(t, &self.card);
        let [at] = self.now();
        let small = is_small(&self.card);
        // The sky takes the color of what you do, and goes over to the next.
        let effort = |i: usize| {
            let part = self.parts.get(i);
            part.map_or(Effort::Easy, |p| p.effort)
        };
        let (a, b) = (effort(at.floor() as usize), effort(at.ceil() as usize));
        let k = smooth(at.fract());
        let of = |light: [f32; 2], chroma: f32| {
            ink.of(a.hue(), light, chroma)
                .mix(ink.of(b.hue(), light, chroma), k)
        };
        let line = if small { 40. } else { 46. };
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let sky = f.area(-half, 0., half * 2., line + 1.);
        let colors = [
            (0., of([0.87, 0.15], 0.055)),
            (0.6, of([0.91, 0.27], 0.075)),
            (1., of([0.93, 0.44], 0.11)),
        ];
        fade(f.c, sky, 0., &colors);
        // A low sun at the end of the road.
        let glow = of([0.82, 0.74], 0.15);
        f.c.push_clip(sky);
        f.light(
            (0., line),
            [58., 40.],
            glow,
            if ink.dark { 0.75 } else { 0.9 },
        );
        f.dot(0., line - 1., 8., of([0.97, 0.88], 0.06));
        f.c.pop_clip();
        for (seed, high, color) in [
            (0.4, 9., of([0.8, 0.3], 0.07)),
            (2.6, 5.5, of([0.7, 0.22], 0.06)),
        ] {
            let mut points: Vec<_> = (0..=36)
                .map(|i| {
                    let x = i as f32 / 36. * 2. - 1.;
                    // The road goes through where they are low.
                    let side = (x.abs() * 1.3).min(1.);
                    let y = (0.5 + 0.5 * (x * 6. + seed).sin()) * high * side;
                    (x * half, line - y - 0.4)
                })
                .collect();
            points.extend([(half, line + 1.), (-half, line + 1.)]);
            f.poly(&points, color);
        }
        let land = f.area(-half, line, half * 2., 100. - line);
        let colors = [(0., of([0.72, 0.24], 0.06)), (1., of([0.6, 0.13], 0.05))];
        fade(f.c, land, 0., &colors);

        // What lies `ahead` seconds away, on the screen: its height and how large it is there.
        let near = 7.;
        let floor = 104. - line;
        let place = |ahead: f32| {
            let k = near / (near + ahead.max(-near * 0.4));
            (line + floor * k, k)
        };
        let wide = if small { 44. } else { 40. };
        let gone = self.gone as f32;
        let whole = self.whole() as f32;
        let road = |f: &mut Field<'_, '_>, [from, to]: [f32; 2], wide: [f32; 2], color: Color| {
            let ((y0, k0), (y1, k1)) = (place(from), place(to));
            let [l, r] = wide;
            f.poly(
                &[(l * k0, y0), (r * k0, y0), (r * k1, y1), (l * k1, y1)],
                color,
            );
        };
        // The road goes on behind the last part.
        let asphalt = ink.steel(if ink.dark { 0.1 } else { 0.55 });
        road(
            &mut f,
            [-near * 0.4, 4000.],
            [-wide - 3., wide + 3.],
            ink.white(),
        );
        road(&mut f, [-near * 0.4, 4000.], [-wide, wide], asphalt);
        let mut from = -gone;
        let mut gates = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            let to = from + part.long as f32;
            if to > -near * 0.4 && self.known() {
                let color = ink.of(part.effort.hue(), [0.68, 0.62], 0.16);
                let span = [from.max(-near * 0.4), to];
                road(&mut f, span, [-wide, wide], color);
                // Darker at the sides, and light in the middle.
                let dark = ink.night().with_alpha(0.1);
                road(&mut f, span, [-wide, -wide * 0.6], dark);
                road(&mut f, span, [wide * 0.6, wide], dark);
                if i > 0 && from > 0.2 {
                    gates.push((from, color));
                }
            }
            from = to;
        }
        // Lines across the road every five seconds, and marks between the lanes.
        let paint = ink.white();
        let first = ((gone / 2.5).floor() + 1.) * 2.5 - gone;
        for i in (0..34).rev() {
            let ahead = first + i as f32 * 2.5 - 2.5;
            if ahead < -near * 0.35 {
                continue;
            }
            let (_, k) = place(ahead);
            let strong = (k * 2.2).min(0.85);
            for x in [-wide / 3., wide / 3.] {
                let span = [ahead, ahead + 1.2];
                road(&mut f, span, [x - 0.9, x + 0.9], paint.with_alpha(strong));
            }
            // Posts beside it say how fast it goes.
            if i % 2 == 0 && k > 0.05 {
                let (y, k) = place(ahead);
                for side in [-1., 1.] {
                    let x = side * (wide + 13.) * k;
                    let post = [x - 1.1 * k, y - 12. * k, 2.2 * k, 12. * k];
                    f.rect(post, 0.6 * k, paint.mix(asphalt, 0.2));
                    f.rect([x - 1.1 * k, y - 10. * k, 2.2 * k, 2.6 * k], 0., glow);
                }
            }
        }
        // A gate where another part begins, the far ones first.
        for (ahead, color) in gates.into_iter().rev() {
            let (y, k) = place(ahead);
            if k < 0.045 {
                continue;
            }
            let (x, high) = ((wide + 4.) * k, 52. * k);
            let pole = ink.steel(0.3).mix(color, 0.3);
            for side in [-1., 1.] {
                f.line((side * x, y), (side * x, y - high), 2.4 * k, pole);
            }
            f.rect(
                [-x - 1.2 * k, y - high, (x + 1.2 * k) * 2., 11. * k],
                2. * k,
                color,
            );
            for i in 0..9 {
                let x = -x + (i as f32 + 0.5) * x * 2. / 9.;
                let line = paint.with_alpha(0.5);
                f.line(
                    (x - 2. * k, y - high + 8. * k),
                    (x, y - high + 3. * k),
                    1.4 * k,
                    line,
                );
                f.line(
                    (x, y - high + 3. * k),
                    (x + 2. * k, y - high + 8. * k),
                    1.4 * k,
                    line,
                );
            }
        }
        // The finish: a checkered band over the road.
        let ahead = (whole - gone).max(0.);
        let finish = if self.is_finished() { 4.5 } else { ahead };
        let (y, k) = place(finish);
        if self.known() && k > 0.045 && !self.parts.is_empty() {
            let (x, high) = ((wide + 4.) * k, 52. * k);
            let night = ink.night();
            for side in [-1., 1.] {
                f.line((side * x, y), (side * x, y - high), 2.6 * k, ink.steel(0.3));
            }
            let (count, tall) = (18, 6. * k);
            let step = x * 2. / count as f32;
            f.rect([-x, y - high, x * 2., tall * 2.], 0., paint);
            for i in 0..count {
                let y = y - high + if i % 2 == 0 { 0. } else { tall };
                f.rect([-x + step * i as f32, y, step, tall], 0., night);
            }
            if self.is_finished() {
                // Paper that has come down around it.
                for i in 0..46 {
                    let at = |of| chance(i, of);
                    let (x, y) = ((at(1) * 2. - 1.) * half, 6. + 88. * at(2));
                    let color = ink.of((at(3) * 8.) as usize, [0.7, 0.76], 0.16);
                    let size = 1.2 + at(4);
                    let turn = at(5) * 3.;
                    f.stamp(
                        "M-1 -.6H1V.6H-1Z",
                        (x, y),
                        [turn, size],
                        color.with_alpha(seen),
                    );
                }
            }
        }
    }
}
live_card!(IntervalTraining);
