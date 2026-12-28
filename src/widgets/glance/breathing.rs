//! A guide for calm breathing: rings of water that spread and gather, inside the dial of a breath.
use super::home_parts::{
    Act, Controls, Deed, Look, band, card_access, card_methods, ink_on, on_ring, text, well,
};
use super::{GlanceCard, GlanceSize, GlanceState, glance_color, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};

const ORB: usize = 0;
const WORD: usize = 1;
const DETAIL: usize = 2;
const CHOICE: usize = 10;
const RINGS: usize = 6;
/// The seconds by which each ring of water follows the one inside of it.
const LAG: f32 = 0.11;

/// The four parts of a breath.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BreathPhase {
    /// Air comes in.
    In,
    /// The breath is held after it came in.
    Hold,
    /// Air goes out.
    Out,
    /// A pause before the next breath.
    Rest,
}
impl BreathPhase {
    const ALL: [Self; 4] = [Self::In, Self::Hold, Self::Out, Self::Rest];
}

/// How long each part of a breath takes, with a name to choose it by.
#[derive(Clone, Debug, PartialEq)]
pub struct BreathPattern {
    /// Its name: "Calm".
    pub name: String,
    /// Seconds in, held, out and at rest. A part of 0 is left out.
    pub seconds: [f32; 4],
}
impl BreathPattern {
    /// A pattern of seconds in, held, out and at rest, each up to a minute.
    #[must_use]
    pub fn new(name: impl Into<String>, seconds: [f32; 4]) -> Self {
        let mut seconds = seconds.map(|s| if s.is_finite() { s.clamp(0., 60.) } else { 0. });
        // Without any time there is no breath to guide.
        if seconds[0] + seconds[2] < 1. {
            (seconds[0], seconds[2]) = (4., 4.);
        }
        Self {
            name: name.into(),
            seconds,
        }
    }
    fn length(&self) -> f32 {
        self.seconds.iter().sum()
    }
    /// The part at `at` seconds of a breath, how much of it is over, and the seconds left.
    fn part(&self, at: f32) -> (BreathPhase, f32, f32) {
        let mut left = at.clamp(0., self.length());
        let mut found = (BreathPhase::Out, 1., 0.);
        for (phase, long) in BreathPhase::ALL.into_iter().zip(self.seconds) {
            if long > 0. {
                found = (phase, (left / long).min(1.), (long - left).max(0.));
                if left < long {
                    break;
                }
                left -= long;
            }
        }
        found
    }
    /// How full the lungs are, from 0 to 1.
    fn level(&self, at: f32) -> f32 {
        let (phase, done, _) = self.part(at);
        match phase {
            BreathPhase::In => reading::smooth(done),
            BreathPhase::Hold => 1.,
            BreathPhase::Out => 1. - reading::smooth(done),
            BreathPhase::Rest => 0.,
        }
    }
}

/// What happened on a [`BreathingGuide`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BreathEvent {
    /// A person began.
    Started,
    /// A person stopped before the end.
    Stopped,
    /// All breaths are done.
    Finished,
}

/// The words of [`BreathingGuide`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreathWords {
    /// Name of the card, shown until it begins.
    pub name: String,
    /// The parts of a breath: in, held, out and at rest.
    pub phases: [String; 4],
    /// `{breath}` and `{all}` stand for the numbers.
    pub count: String,
    /// Before it begins. `{all}` stands for the number of breaths.
    pub breaths: String,
    /// After the last breath.
    pub finished: String,
    /// Spoken name of the button that begins.
    pub start: String,
    /// Spoken name of the button that stops.
    pub stop: String,
}
impl Default for BreathWords {
    fn default() -> Self {
        Self {
            name: "Breathe".into(),
            phases: ["Breathe in", "Hold", "Breathe out", "Rest"].map(String::from),
            count: "Breath {breath} of {all}".into(),
            breaths: "{all} breaths".into(),
            finished: "Finished".into(),
            start: "Start".into(),
            stop: "Stop".into(),
        }
    }
}

/// A guide for calm breathing in three sizes. Rings of water spread while you breathe in and gather
/// while you breathe out, and a point goes around the dial, whose parts are as long as those of
/// the breath. Press the water to begin and to stop.
///
/// With reduced motion the water stands still. The word, the seconds and the point on the dial go
/// on, one step each second.
///
/// ```
/// use rusty_gui::{BreathPattern, BreathingGuide};
/// let mut guide = BreathingGuide::new([BreathPattern::new("Calm", [4., 0., 6., 0.])], 6);
/// guide.start();
/// assert!(guide.is_running());
/// ```
pub struct BreathingGuide {
    id: WidgetId,
    card: GlanceCard,
    words: BreathWords,
    patterns: Vec<BreathPattern>,
    chosen: usize,
    breaths: u32,
    /// Seconds since it began.
    time: Option<f32>,
    finished: bool,
    /// Where the water goes after the end.
    calm: Fill,
    controls: Controls,
    event: Option<BreathEvent>,
}
impl BreathingGuide {
    card_methods!();
    /// A guide through `breaths` breaths. Up to three patterns can be chosen in Large.
    #[must_use]
    pub fn new(patterns: impl IntoIterator<Item = BreathPattern>, breaths: u32) -> Self {
        let mut patterns: Vec<_> = patterns.into_iter().take(3).collect();
        if patterns.is_empty() {
            patterns.push(BreathPattern::new("", [4., 0., 6., 0.]));
        }
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: BreathWords::default(),
            patterns,
            chosen: 0,
            breaths: breaths.max(1),
            time: None,
            finished: false,
            calm: Fill::new(0.),
            controls: Controls::default(),
            event: None,
        }
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: BreathWords) -> Self {
        self.words = words;
        self
    }
    /// Chooses a pattern by its place. A guide that runs begins anew.
    pub fn choose(&mut self, pattern: usize) {
        if pattern < self.patterns.len() && pattern != self.chosen {
            self.chosen = pattern;
            self.finished = false;
            self.time = self.time.map(|_| 0.);
        }
    }
    /// The place of the pattern in use.
    #[must_use]
    pub fn chosen(&self) -> usize {
        self.chosen
    }
    /// Begins with the first breath.
    pub fn start(&mut self) {
        self.time = Some(0.);
        self.finished = false;
    }
    /// Stops. The water comes to rest.
    pub fn stop(&mut self) {
        if self.time.is_some() {
            let level = self.level(0.);
            self.time = None;
            self.calm = Fill::new(level);
            self.calm.target = 0.;
        }
    }
    /// Goes to `seconds` after the beginning, for an app that keeps the time of a sound.
    pub fn seek(&mut self, seconds: f32) {
        if seconds.is_finite() {
            self.time = Some(seconds.clamp(0., self.length()));
        }
    }
    /// Whether it guides at the moment.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.time.is_some()
    }
    /// The part of the breath, while it runs.
    #[must_use]
    pub fn phase(&self) -> Option<BreathPhase> {
        self.now().map(|(phase, ..)| phase)
    }
    /// What happened since the last call.
    pub fn take_event(&mut self) -> Option<BreathEvent> {
        self.event.take()
    }

    fn pattern(&self) -> &BreathPattern {
        &self.patterns[self.chosen]
    }
    fn length(&self) -> f32 {
        self.pattern().length() * self.breaths as f32
    }
    fn now(&self) -> Option<(BreathPhase, f32, f32)> {
        let time = self.time?;
        Some(self.pattern().part(time % self.pattern().length()))
    }
    /// How full the lungs were `ago` seconds ago.
    fn level(&self, ago: f32) -> f32 {
        let time = (self.time.unwrap_or(0.) - ago).max(0.);
        self.pattern().level(time % self.pattern().length())
    }
    /// The seconds left in this part, counted down to 1.
    fn count(&self) -> Option<u32> {
        self.now().map(|(.., left)| (left.ceil() as u32).max(1))
    }
    fn word(&self) -> &str {
        match self.phase() {
            Some(phase) => &self.words.phases[phase as usize],
            None if self.finished => &self.words.finished,
            None => &self.words.name,
        }
    }
    fn detail(&self) -> String {
        let all = self.breaths.to_string();
        let Some(time) = self.time else {
            return self.words.breaths.replace("{all}", &all);
        };
        let breath = (time / self.pattern().length()) as u32 + 1;
        let text = self.words.count.replace("{all}", &all);
        text.replace("{breath}", &breath.min(self.breaths).to_string())
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(ORB) if self.is_running() => {
                self.stop();
                self.event = Some(BreathEvent::Stopped);
            }
            Act::Press(ORB) => {
                self.start();
                self.event = Some(BreathEvent::Started);
            }
            Act::Press(key) if key >= CHOICE => self.choose(key - CHOICE),
            _ => {}
        }
    }
    /// Goes on by `dt` seconds. Returns whether there is something new to see.
    fn advance(&mut self, dt: f32, still: bool) -> bool {
        let Some(time) = self.time else {
            return false;
        };
        let before = (self.phase(), self.count());
        let next = time + dt.max(0.);
        self.time = Some(next);
        if next >= self.length() {
            self.time = None;
            self.finished = true;
            self.calm = Fill::new(0.);
            self.event = Some(BreathEvent::Finished);
            return true;
        }
        !still || before != (self.phase(), self.count())
    }

    fn paint_water(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.card.drawn(ORB);
        let (center, half) = (r.center(), r.width * 0.5);
        let line = (half * 0.05).clamp(2., t.spacing.s1);
        let state = self.card.state();
        let deep = state.tint(glance_color(t, 0), t);
        let clear = state.tint(glance_color(t, 2), t);
        let still = t.motion.reduced;
        let level = |ring: usize| match self.time {
            Some(_) if still => 0.5,
            Some(_) => self.level(ring as f32 * LAG),
            None => self.calm.value(t),
        };
        let look = self.controls.look(self.id, ORB, ctx);
        let most = half - line * 3.;
        // The dial has the color of the water, which clears while the breath comes in.
        let core = deep.mix(clear, level(0) * 0.85);
        self.paint_dial(c, (center, half - line), line, core, t);
        for ring in (0..RINGS).rev() {
            let (full, out) = (level(ring), ring as f32 / (RINGS - 1) as f32);
            let near = 0.44 + 0.2 * full;
            let far = 0.62 + 0.38 * full;
            let radius = most * (near + (far - near) * out);
            let ink = deep.mix(clear, (full * 0.85 + out * 0.15).clamp(0., 1.));
            let strength = (1. - out).powf(1.6) * 0.72 + 0.1;
            let ink = if ring == 0 {
                core
            } else {
                p.surface.mix(ink, strength)
            };
            let ink = match look {
                Look { press: true, .. } => ink.mix(p.text, 0.1),
                Look { hover: true, .. } => ink.mix(p.text, 0.05),
                _ => ink,
            };
            c.fill_circle(center, radius, ink);
        }
        let near = most * (0.44 + 0.2 * level(0));
        let ink = ink_on(core, t);
        if let Some(count) = self.count() {
            let size = most * 0.46;
            let row = Rect::new(center.x - near, center.y - size, near * 2., size * 2.);
            let bold = FontWeight::SemiBold;
            text(c, t, row, &count.to_string(), (size, bold), ink, 0.5);
        } else {
            let side = most * 0.15;
            let points = [(-0.72, -1.), (1.08, 0.), (-0.72, 1.)];
            let at = |(x, y)| Point::new(center.x + side * x, center.y + side * y);
            c.fill_polygon(&points.map(at), ink);
        }
        if look.focus {
            let corners = CornerRadii::all(half);
            c.draw_focus_ring(r, corners, t.focus_width, t.focus_offset, p.focus);
        }
    }
    /// The parts of a breath as pieces of a circle, and the point that goes along them.
    fn paint_dial(
        &self,
        c: &mut Canvas<'_>,
        (center, radius): (Point, f32),
        line: f32,
        ink: Color,
        t: &Theme,
    ) {
        let p = &t.palette;
        let pattern = self.pattern();
        let whole = pattern.length();
        let gap = line * 1.6 / (std::f32::consts::TAU * radius);
        let now = self.now();
        let mut from = 0.;
        for (phase, long) in BreathPhase::ALL.into_iter().zip(pattern.seconds) {
            if long <= 0. {
                continue;
            }
            let to = from + long / whole;
            let ends = [from + gap, to - gap];
            let on = now.is_some_and(|n| n.0 == phase);
            let soft = if on { 0.38 } else { 0.18 };
            band(c, center, radius, line, ends, p.surface.mix(ink, soft));
            if let Some((_, done, left)) = now.filter(|_| on) {
                let done = if t.motion.reduced {
                    1. - left.ceil() / long
                } else {
                    done
                };
                let at = ends[0] + (ends[1] - ends[0]) * done.clamp(0., 1.);
                band(c, center, radius, line, [ends[0], at], ink);
                let point = on_ring(center, radius, at);
                c.fill_circle(point, line * 1.25, ink);
                c.fill_circle(point, line * 0.55, p.surface);
            }
            from = to;
        }
    }
    fn paint_choices(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, shown: f32) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let show = |ink: Color| p.surface.mix(ink, shown);
        for (i, pattern) in self.patterns.iter().enumerate() {
            let r = self.controls.rect(CHOICE + i);
            if r.is_empty() {
                continue;
            }
            let look = self.controls.look(self.id, CHOICE + i, ctx);
            let on = self.controls.is_on(CHOICE + i);
            let round = CornerRadii::all(t.radii.md);
            let fill = match look {
                Look { press: true, .. } => Some(p.press),
                _ if on => Some(well(t)),
                Look { hover: true, .. } => Some(p.hover),
                _ => None,
            };
            if let Some(fill) = fill {
                c.fill_rounded_rect(r, round, show(fill));
            }
            let (small, line) = (font::line_height(a.meta), font::line_height(a.copy));
            let top = r.center().y - (small + line) * 0.5;
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let ink = if on { p.text } else { p.muted };
            let row = Rect::new(r.x, top, r.width, line);
            text(c, t, row, &pattern.name, (a.copy, weight), show(ink), 0.5);
            let row = Rect::new(r.x, top + line, r.width, small);
            let font = (a.meta, FontWeight::Regular);
            text(c, t, row, &numbers(pattern), font, show(p.muted), 0.5);
            if look.focus {
                c.draw_focus_ring(r, round, t.focus_width, -t.focus_width, p.focus);
            }
        }
    }
}

/// `4 · 7 · 8`
fn numbers(pattern: &BreathPattern) -> String {
    let parts = pattern.seconds.iter().filter(|s| **s > 0.);
    let parts: Vec<_> = parts
        .map(|s| {
            if s.fract() < 0.05 {
                format!("{s:.0}")
            } else {
                format!("{s:.1}")
            }
        })
        .collect();
    parts.join(" \u{b7} ")
}

impl Widget for BreathingGuide {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.calm.pending() || self.is_running()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let area = self.card.content(t);
        let live = self.card.state().is_live();
        let (first, second) = if size == GlanceSize::Small {
            (font::line_height(a.copy), font::line_height(a.meta))
        } else {
            (font::line_height(a.heading), font::line_height(a.copy))
        };
        self.controls.start();
        let (orb, word, detail) = match size {
            GlanceSize::Small => {
                // One line of words: the part of the breath, or what is wrong.
                let side = (area.height - first - s.s1).min(area.width);
                let orb = Rect::new(area.center().x - side * 0.5, area.y, side, side);
                let row = Rect::new(area.x, area.bottom() - first, area.width, first);
                (orb, row, row)
            }
            GlanceSize::Medium => {
                let side = area.height;
                let orb = Rect::new(area.x, area.y, side, side);
                let left = orb.right() + s.s5;
                let top = area.center().y - (first + second) * 0.5;
                let wide = area.right() - left;
                (
                    orb,
                    Rect::new(left, top, wide, first),
                    Rect::new(left, top + first, wide, second),
                )
            }
            GlanceSize::Large => {
                let high = if self.patterns.len() > 1 {
                    t.control_heights.touch
                } else {
                    0.
                };
                let choices = Rect::new(area.x, area.bottom() - high, area.width, high);
                let foot = if high > 0. {
                    choices.y - s.s3
                } else {
                    area.bottom()
                };
                let detail = Rect::new(area.x, foot - second, area.width, second);
                let word = Rect::new(area.x, detail.y - first, area.width, first);
                let side = (word.y - s.s3 - area.y).min(area.width);
                let orb = Rect::new(area.center().x - side * 0.5, area.y, side, side);
                (orb, word, detail)
            }
        };
        let name = if self.is_running() {
            self.words.stop.clone()
        } else {
            self.words.start.clone()
        };
        self.controls
            .add(ORB, orb, name, Deed::Press, self.usable());
        self.controls.ring(orb.center(), 0., orb.width * 0.5);
        self.card.part(ORB, orb, ctx);
        self.card.part(WORD, word, ctx);
        self.card.part(DETAIL, detail, ctx);
        if size == GlanceSize::Large && self.patterns.len() > 1 {
            let count = self.patterns.len() as f32;
            let gap = if ctx.compact { s.touch_gap } else { s.s1 };
            let wide = (area.width - gap * (count - 1.)) / count;
            let high = t.control_heights.touch;
            for (i, pattern) in self.patterns.iter().enumerate() {
                let left = area.x + (wide + gap) * i as f32;
                let r = Rect::new(left, area.bottom() - high, wide, high);
                let name = format!("{} {}", pattern.name, numbers(pattern));
                let deed = Deed::Pick(i == self.chosen);
                let name = display_text(&name).into_owned();
                self.controls.add(CHOICE + i, r, name, deed, true);
            }
        }
        let name = display_text(&self.words.name).into_owned();
        let mut said = format!("{}, {}", self.word(), self.detail());
        if let Some(words) = self.card.state().words().filter(|_| !live) {
            said = format!("{words}, {said}");
        }
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(display_text(&said)),
            )
            .with_contrast(t.palette.muted, t.palette.surface, true)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.paint_water(c, ctx);
        let (p, a) = (&t.palette, t.type_scale);
        let live = self.card.state().is_live();
        let size = self.card.size();
        let side = if size == GlanceSize::Medium { 0. } else { 0.5 };
        let bold = FontWeight::SemiBold;
        let (word, detail) = (self.card.drawn(WORD), self.card.drawn(DETAIL));
        if size == GlanceSize::Small {
            if live {
                text(c, t, word, self.word(), (a.copy, bold), p.text, side);
            } else {
                self.paint_state(c, detail, a.meta, side, t);
            }
        } else {
            text(c, t, word, self.word(), (a.heading, bold), p.text, side);
            if live {
                let font = (a.copy, FontWeight::Regular);
                text(c, t, detail, &self.detail(), font, p.muted, side);
            } else {
                self.paint_state(c, detail, a.copy, side, t);
            }
        }
        if size == GlanceSize::Large {
            let late = ((self.seen(t) - 0.4) / 0.6).max(0.);
            self.paint_choices(c, ctx, late);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
            response.request_tick |= self.wants_tick();
        }
        if let Event::Tick { dt_ms } = e {
            let motion = &ctx.theme.motion;
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            response.needs_repaint |= self.advance(dt_ms / 1000., motion.reduced);
        }
        response = response.merge(self.calm.tick(e, ctx));
        if matches!(e, Event::Tick { .. }) {
            response.request_tick |= self.wants_tick();
        }
        response
    }
    card_access!();
}
impl BreathingGuide {
    /// The words of a state that is not live, with their sign, at the left or in the middle.
    fn paint_state(&self, c: &mut Canvas<'_>, r: Rect, size: f32, side: f32, t: &Theme) {
        let words = self.card.state().words().unwrap_or_default();
        let wide = font::measure_text(words, size, FontWeight::Regular).width;
        let wide = (wide + size + t.spacing.s1 + 1.).min(r.width);
        let row = Rect::new(r.x + (r.width - wide) * side, r.y, wide, r.height);
        self.card.paint_detail(c, row, "", size, t.palette.muted, t);
    }
}
