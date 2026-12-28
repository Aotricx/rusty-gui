//! The night as one band that runs through the depths of sleep.
use super::scrub::Scrub;
use super::{GlanceCard, GlanceSize, GlanceState, glance_color, line_label, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};

const NIGHT: usize = 0;
const NUMBER: usize = 1;
const DETAIL: usize = 2;
const LEVELS: usize = 4;
const DAY: u32 = 24 * 60;

/// How deep somebody sleeps, from the top of the picture to its bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SleepStage {
    /// Not asleep.
    Awake,
    /// Sleep with dreams, also called REM.
    Dream,
    /// Light sleep.
    Light,
    /// Deep sleep.
    Deep,
}
impl SleepStage {
    /// All of them, from the top to the bottom.
    pub const ALL: [Self; LEVELS] = [Self::Awake, Self::Dream, Self::Light, Self::Deep];
    fn level(self) -> usize {
        self as usize
    }
}

/// The words of [`SleepNight`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SleepWords {
    /// Spoken name of the card.
    pub name: String,
    /// Below the time that was slept.
    pub asleep: String,
    /// Names of [`SleepStage::ALL`] in their order.
    pub stages: [String; 4],
    /// Spoken name of the picture.
    pub phases: String,
    /// Said without a night.
    pub no_reading: String,
    /// After a number of hours.
    pub hours: String,
    /// After a number of minutes.
    pub minutes: String,
}
impl Default for SleepWords {
    fn default() -> Self {
        Self {
            name: "Sleep".into(),
            asleep: "Asleep".into(),
            stages: ["Awake", "Dream", "Light", "Deep"].map(String::from),
            phases: "Phases of the night".into(),
            no_reading: "No reading".into(),
            hours: "h".into(),
            minutes: "m".into(),
        }
    }
}

/// A night in three sizes: how long somebody slept over the shape of the night, the same with the
/// times beside it, or with the length of each phase next to its depth and every phase to look at.
///
/// ```
/// use rusty_gui::{SleepNight, SleepStage::*};
/// let night = SleepNight::new(23 * 60 + 12, [(Light, 40), (Deep, 55), (Awake, 5), (Dream, 80)]);
/// assert_eq!(night.asleep(), 175);
/// ```
pub struct SleepNight {
    id: WidgetId,
    card: GlanceCard,
    words: SleepWords,
    start: u32,
    phases: Vec<(SleepStage, u32)>,
    scrub: Scrub,
    /// The phase that was looked at last, for as long as the others come back.
    last: usize,
    quiet: Fill,
}
impl SleepNight {
    /// A night that starts at minute `start` of the day and goes through `phases`, each with its
    /// length in minutes. It may go past midnight.
    #[must_use]
    pub fn new(start: u16, phases: impl IntoIterator<Item = (SleepStage, u32)>) -> Self {
        let mut new = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: SleepWords::default(),
            start: 0,
            phases: Vec::new(),
            scrub: Scrub::default(),
            last: 0,
            quiet: Fill::new(0.),
        };
        new.set_night(start, phases);
        new
    }
    /// Shows another night. See [`Self::new`].
    pub fn set_night(&mut self, start: u16, phases: impl IntoIterator<Item = (SleepStage, u32)>) {
        self.start = u32::from(start) % DAY;
        self.phases.clear();
        let mut left = DAY;
        for (stage, minutes) in phases {
            let minutes = minutes.min(left);
            left -= minutes;
            match self.phases.last_mut() {
                _ if minutes == 0 => {}
                Some((same, sum)) if *same == stage => *sum += minutes,
                _ => self.phases.push((stage, minutes)),
            }
        }
        self.scrub.at = None;
    }
    /// Always uses this layout instead of the one that fits the rectangle.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Uses this layout, or the one that fits the rectangle. The night moves to its new place.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: SleepWords) -> Self {
        self.words = words;
        self
    }
    /// Says whether the night is the last one. The words are the app's.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.card.set_state(state);
        self
    }
    /// Changes how far the reading can be trusted.
    pub fn set_state(&mut self, state: GlanceState) {
        self.card.set_state(state);
    }
    /// Minutes that were slept: all of the night without the time awake.
    #[must_use]
    pub fn asleep(&self) -> u32 {
        self.total() - self.minutes(SleepStage::Awake)
    }
    /// Minutes in one stage.
    #[must_use]
    pub fn minutes(&self, stage: SleepStage) -> u32 {
        let same = self.phases.iter().filter(|p| p.0 == stage);
        same.map(|p| p.1).sum()
    }
    /// The stage somebody looks at, and the minutes of the day in which it began and ended.
    #[must_use]
    pub fn selected(&self) -> Option<(SleepStage, u16, u16)> {
        let i = self.scrub.at?;
        let (from, to) = self.times(i);
        Some((self.phases.get(i)?.0, from, to))
    }

    fn total(&self) -> u32 {
        self.phases.iter().map(|p| p.1).sum()
    }
    fn has_night(&self) -> bool {
        self.card.state().has_value() && !self.phases.is_empty()
    }
    fn clock(&self, minutes: u32) -> u16 {
        ((self.start + minutes) % DAY) as u16
    }
    fn times(&self, phase: usize) -> (u16, u16) {
        let before: u32 = self.phases.iter().take(phase).map(|p| p.1).sum();
        let own = self.phases.get(phase).map_or(0, |p| p.1);
        (self.clock(before), self.clock(before + own))
    }
    fn span(&self) -> String {
        let end = self.clock(self.total());
        crate::locale::current().time_range(self.start as u16, end)
    }
    fn phase_text(&self, phase: usize) -> String {
        let Some((stage, _)) = self.phases.get(phase) else {
            return self.words.no_reading.clone();
        };
        let (from, to) = self.times(phase);
        let times = crate::locale::current().time_range(from, to);
        format!("{}  {times}", self.words.stages[stage.level()])
    }
    fn duration(&self, minutes: u32) -> String {
        reading::duration(minutes, &self.words.hours, &self.words.minutes)
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        if self.has_night() {
            parts.push(format!(
                "{} {}",
                self.words.asleep,
                self.duration(self.asleep())
            ));
            parts.push(self.span());
            for (name, stage) in self.words.stages.iter().zip(SleepStage::ALL) {
                parts.push(format!("{name} {}", self.duration(self.minutes(stage))));
            }
        } else {
            parts.insert(0, self.words.no_reading.clone());
        }
        display_text(&parts.join(", ")).into_owned()
    }
    /// The colors of the sky from sunset to night.
    fn tones(&self, t: &Theme) -> [Color; LEVELS] {
        [1, 4, 6, 0].map(|i| self.card.state().tint(glance_color(t, i), t))
    }

    /// Where each phase begins, and where the last one ends. A short phase stays wide enough to
    /// be seen; the long ones make room for it.
    fn edges(&self, r: Rect, t: &Theme) -> Vec<f32> {
        let count = self.phases.len();
        let least = (measures(r, t).1 * 0.75).min(r.width / count.max(1) as f32);
        let mut narrow = vec![false; count];
        let mut unit;
        loop {
            let taken = narrow.iter().filter(|n| **n).count() as f32 * least;
            let rest = self.phases.iter().zip(&narrow).filter(|(_, n)| !**n);
            let minutes: u32 = rest.map(|(p, _)| p.1).sum();
            unit = (r.width - taken) / minutes.max(1) as f32;
            let mut done = true;
            for (phase, narrow) in self.phases.iter().zip(&mut narrow) {
                if !*narrow && phase.1 as f32 * unit < least - 0.01 {
                    (*narrow, done) = (true, false);
                }
            }
            if done {
                break;
            }
        }
        let mut x = r.x;
        let mut edges = vec![x];
        for (phase, narrow) in self.phases.iter().zip(&narrow) {
            x += if *narrow {
                least
            } else {
                phase.1 as f32 * unit
            };
            edges.push(x);
        }
        edges
    }
    /// The horizontal place of a minute of the night.
    fn x_at(&self, minute: f32, edges: &[f32]) -> f32 {
        let mut from = 0.;
        for (phase, edge) in self.phases.iter().zip(edges.windows(2)) {
            let long = phase.1 as f32;
            if minute <= from + long {
                return edge[0] + (edge[1] - edge[0]) * (minute - from) / long;
            }
            from += long;
        }
        edges.last().copied().unwrap_or_default()
    }

    /// Paints the night into `r`: a round piece for each phase at its depth, a thread from one to
    /// the next, and below each piece light that gets weaker, as below an aurora.
    fn band(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (row, thick) = measures(r, t);
        let y = |level: f32| r.y + row * (level + 0.5);
        if !self.has_night() {
            // Nobody knows this night: small dots, and no shape that could be taken for one.
            let count = (r.width / t.spacing.s2).floor().max(2.);
            let ink = t.palette.border_strong;
            for i in 0..count as usize {
                let x = r.x + r.width * (i as f32 + 0.5) / count;
                c.fill_circle(Point::new(x, y(1.5)), thick * 0.2, ink);
            }
            return;
        }
        let paper = t.palette.surface;
        let scale = c.scale_factor().max(1.);
        let snap = |v: f32| (v * scale).round() / scale;
        let edges: Vec<f32> = self.edges(r, t).into_iter().map(snap).collect();
        let tones = self.tones(t);
        // While somebody looks at one phase, the others step back, and those of its kind less.
        let looked = self.phases.get(self.last).map(|p| p.0);
        let weight = |i: usize| {
            let back = if i == self.last {
                0.
            } else if Some(self.phases[i].0) == looked {
                0.4
            } else {
                0.75
            };
            1. - back * self.quiet.value(t)
        };
        let glow = if t.mode == ThemeMode::Dark { 0.42 } else { 0.3 };
        for (i, (stage, _)) in self.phases.iter().enumerate() {
            let top = snap(y(stage.level() as f32));
            let below = Rect::new(edges[i], top, edges[i + 1] - edges[i], r.bottom() - top);
            let tint = paper.mix(tones[stage.level()], glow * weight(i));
            reading::light(c, below, paper, tint);
        }
        let thread = snap((thick * 0.25).clamp(1., t.spacing.s0_5));
        for i in 1..self.phases.len() {
            let (from, to) = (self.phases[i - 1].0.level(), self.phases[i].0.level());
            let (high, low) = (from.min(to) as f32, from.max(to) as f32);
            let (top, bottom) = (snap(y(high)), snap(y(low)));
            let x = snap(edges[i] - thread * 0.5);
            let pull = weight(i - 1).min(weight(i));
            let steps = ((bottom - top) / 2.).ceil().max(1.);
            // Keep the original snapped steps, but send the whole thread as one column.
            let rows = ((bottom - top) * scale).round() as usize;
            let piece = Rect::new(x, top, thread, bottom - top);
            let mut step = 0;
            let colors = tones.map(|v| [v.r, v.g, v.b, v.a]);
            let key = (
                colors,
                [paper.r, paper.g, paper.b, paper.a],
                from.min(to),
                from.max(to),
                top.to_bits(),
                bottom.to_bits(),
                scale.to_bits(),
                pull.to_bits(),
            );
            reading::column(c, piece, rows, key, |row| {
                let middle = top + (row as f32 + 0.5) / scale;
                while step + 1 < steps as usize
                    && middle >= snap(top + (bottom - top) * (step + 1) as f32 / steps)
                {
                    step += 1;
                }
                let level = high + (low - high) * (step as f32 + 0.5) / steps;
                let upper = (level.floor() as usize).min(LEVELS - 2);
                let ink = tones[upper].mix(tones[upper + 1], level - upper as f32);
                paper.mix(ink, pull)
            });
        }
        for (i, (stage, _)) in self.phases.iter().enumerate() {
            let level = stage.level();
            let top = y(level as f32) - thick * 0.5;
            let wide = edges[i + 1] - edges[i] + thread;
            let piece = Rect::new(edges[i] - thread * 0.5, top, wide, thick);
            // Round on the outside of a turn, and one with the thread on its inside.
            let round = (wide * 0.5).min(thick * 0.5);
            let above = |other: Option<&(SleepStage, u32)>| other.is_some_and(|o| o.0 < *stage);
            let below = |other: Option<&(SleepStage, u32)>| other.is_some_and(|o| o.0 > *stage);
            let corner = |open: bool| if open { 0. } else { round };
            let (before, after) = (
                i.checked_sub(1).and_then(|b| self.phases.get(b)),
                self.phases.get(i + 1),
            );
            let corners = CornerRadii {
                top_left: corner(above(before)),
                bottom_left: corner(below(before)),
                top_right: corner(above(after)),
                bottom_right: corner(below(after)),
            };
            c.fill_rounded_rect(piece, corners, paper.mix(tones[level], weight(i)));
        }
    }

    /// The names of the depths with their lengths, the hours below, and the phase looked at.
    fn paint_story(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let shown = ((self.card.arrival() - 0.5) * 2.).max(0.);
        let show = |ink: Color| p.surface.mix(ink, shown);
        let r = self.night(t);
        let row = r.height / LEVELS as f32;
        let line = font::line_height(size);
        let left = r.right() + s.s4;
        let wide = self.card.content(t).right() - left;
        let looked = self.scrub.at.and_then(|i| self.phases.get(i)).map(|i| i.0);
        for (name, stage) in self.words.stages.iter().zip(SleepStage::ALL) {
            let middle = r.y + row * (stage.level() as f32 + 0.5);
            let quiet = looked.is_some_and(|l| l != stage);
            let ink = if quiet {
                p.muted
            } else {
                self.card.state().ink(t)
            };
            let first = Rect::new(left, middle - line, wide, line);
            let second = Rect::new(left, middle, wide, line);
            let (normal, bold) = (FontWeight::Regular, FontWeight::SemiBold);
            line_label(c, first, name, size, normal, show(p.muted), false);
            let text = if self.has_night() {
                self.duration(self.minutes(stage))
            } else {
                "\u{2013}".into()
            };
            line_label(c, second, &text, size, bold, show(ink), false);
        }
        if !self.has_night() {
            return;
        }
        let edges = self.edges(r, t);
        let formats = crate::locale::current();
        let mut free = r.x;
        for minute in (0..=self.total()).filter(|m| (self.start + m) % 120 == 0) {
            let hour = (self.clock(minute) / 60) as u8;
            let name = formats.hour(hour);
            let wide = font::measure_text(&name, size, FontWeight::Regular).width;
            let x = self.x_at(minute as f32, &edges) - wide * 0.5;
            if x < free || x + wide > r.right() {
                continue;
            }
            free = x + wide + s.s2;
            let at = Point::new(x, r.bottom() + s.s1);
            c.draw_text(&name, at, size, FontWeight::Regular, show(p.muted));
        }
        if let Some(i) = self.scrub.at.filter(|i| i + 1 < edges.len()) {
            let x = (edges[i] + edges[i + 1]) * 0.5;
            reading::bubble(c, r, self.scrub.area.y, x, &self.phase_text(i), t);
        }
        self.scrub.paint_focus(c, self.id, ctx);
    }

    /// Where the band stands in this layout.
    fn night(&self, t: &Theme) -> Rect {
        let (s, a) = (t.spacing, t.type_scale);
        let (r, words) = (self.card.bounds(), self.card.content(t));
        let line = font::line_height(a.meta);
        let high = reading::height(self.card.size(), t);
        match self.card.size() {
            GlanceSize::Small => {
                let to = words.bottom() - line - high - s.s1;
                Rect::new(words.x, words.y, words.width, to - words.y)
            }
            GlanceSize::Medium => {
                let from = r.x + (r.width * 0.5).round();
                Rect::new(from, words.y, words.right() - from, words.height)
            }
            GlanceSize::Large => {
                let names = self
                    .words
                    .stages
                    .iter()
                    .map(|n| (n.as_str(), FontWeight::Regular));
                let mut column = font::measure_text("88h 88m", a.meta, FontWeight::SemiBold).width;
                for (name, weight) in names {
                    column = column.max(font::measure_text(name, a.meta, weight).width);
                }
                let column = column.min(words.width * 0.3) + s.s4;
                let top = words.y + high + font::line_height(a.copy) + s.s6;
                let bottom = words.bottom() - line - s.s1;
                Rect::new(words.x, top, words.width - column, bottom - top)
            }
        }
    }
}

/// Height of one level of the picture, and of the band.
fn measures(r: Rect, t: &Theme) -> (f32, f32) {
    let row = r.height / LEVELS as f32;
    (row, (row * 0.2).clamp(t.spacing.s1, t.spacing.s2))
}

impl Widget for SleepNight {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.quiet.pending()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let size = self.card.begin(r, ctx);
        let words = self.card.content(t);
        let a = t.type_scale;
        let small = size == GlanceSize::Small;
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let high = reading::height(size, t);
        let top = if size == GlanceSize::Large {
            words.y
        } else {
            words.bottom() - detail - high
        };
        let wide = if small {
            words.width
        } else {
            words.width * 0.44
        };
        let night = self.night(t);
        self.card.part(NIGHT, night, ctx);
        self.card
            .part(NUMBER, Rect::new(words.x, top, wide, high), ctx);
        let line = Rect::new(words.x, top + high, words.width, detail);
        self.card.part(DETAIL, line, ctx);
        let area = if size == GlanceSize::Large && self.has_night() {
            let above = font::line_height(a.meta) + t.spacing.s0_5;
            Rect::new(
                night.x,
                night.y - above,
                night.width,
                words.bottom() - night.y + above,
            )
        } else {
            Rect::ZERO
        };
        self.scrub.place(area, self.phases.len());
        let name = display_text(&self.words.name).into_owned();
        let mut node = LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(self.card.state().ink(t), t.palette.surface, true);
        if !self.scrub.area.is_empty() {
            let what = (self.words.phases.as_str(), self.phases.len());
            let picture = self.scrub.node(self.id, what, |i| self.phase_text(i), t);
            node = node.with_children(vec![picture]);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.band(c, self.card.drawn(NIGHT), t);
        let (p, a) = (&t.palette, t.type_scale);
        let (number, ink) = (self.card.drawn(NUMBER), self.card.state().ink(t));
        let asleep = self.asleep();
        let (hours, minutes) = ((asleep / 60).to_string(), (asleep % 60).to_string());
        let w = &self.words;
        let parts = [(hours.as_str(), w.hours.as_str()), (&minutes, &w.minutes)];
        if !self.has_night() {
            reading::figure(c, number, "\u{2013}", "", ink, t);
        } else {
            let from = usize::from(asleep < 60);
            let quiet = ink.mix(p.muted, 0.6);
            reading::figures(c, number, &parts[from..], [ink, quiet], t);
        }
        let small = self.card.size() == GlanceSize::Small;
        let size = if small { a.meta } else { a.copy };
        let detail = if small || !self.has_night() {
            w.asleep.clone()
        } else {
            self.span()
        };
        let mut row = self.card.drawn(DETAIL);
        if self.card.size() == GlanceSize::Medium {
            row.width = self.card.drawn(NIGHT).x - row.x - t.spacing.s2;
        }
        self.card.paint_detail(c, row, &detail, size, p.muted, t);
        if self.card.size() == GlanceSize::Large {
            self.paint_story(c, ctx);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let t = ctx.theme;
        let r = self.night(t);
        let count = self.phases.len();
        let edges = if matches!(e, Event::Tick { .. }) || self.scrub.area.is_empty() {
            Vec::new()
        } else {
            self.edges(r, t)
        };
        let hit = |x: f32| {
            let at = edges.iter().skip(1).position(|to| x < *to);
            Some(at.unwrap_or(count.saturating_sub(1)))
        };
        let mut scrub = std::mem::take(&mut self.scrub);
        let mut response = scrub.event(e, ctx.is_focused(self.id), count, hit);
        self.scrub = scrub;
        self.look();
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &t.motion);
            response.request_tick |= self.card.is_moving();
        }
        response.merge(self.quiet.tick(e, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        let count = self.phases.len();
        let response = self.scrub.action((self.id, target), action, count);
        self.look();
        EventResponse {
            request_tick: self.quiet.pending(),
            ..response
        }
    }
}
impl SleepNight {
    fn look(&mut self) {
        self.quiet.target = f32::from(u8::from(self.scrub.at.is_some()));
        self.last = self.scrub.at.unwrap_or(self.last);
    }
}
