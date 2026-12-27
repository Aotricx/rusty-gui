//! A run as the ground it went over, cut into its kilometers and colored by the pace.
use super::daily_parts::{clock, label, sound};
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
};
use super::live_parts::{Beat, Tones, eases, is_small, live_card, paint_news, part};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// One kilometer or mile of a [`RunSplits`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunSplit {
    /// How many seconds it took.
    pub seconds: f32,
    /// How high the ground is at its end, in meters or feet.
    pub height: f32,
    /// How long it is. The last one is often a part of a whole one.
    pub length: f32,
}
impl RunSplit {
    /// The seconds for a whole one, and how high the ground is at its end.
    #[must_use]
    pub fn new(seconds: f32, height: f32) -> Self {
        Self {
            seconds: sound(seconds, 0.).max(0.),
            height: sound(height, 0.),
            length: 1.,
        }
    }
    /// Only a part of a whole one, such as 0.4.
    #[must_use]
    pub fn with_length(mut self, length: f32) -> Self {
        self.length = sound(length, 1.).clamp(0.05, 1.);
        self
    }
    /// Seconds for a whole one at this speed.
    #[must_use]
    pub fn pace(&self) -> f32 {
        self.seconds / self.length
    }
}

/// The words of a [`RunSplits`].
#[derive(Clone, Debug)]
pub struct RunWords {
    /// A pace: "5:12 /km".
    pub pace: fn(&str) -> String,
    /// The whole way: "10.4 km".
    pub way: fn(f32) -> String,
    /// One split: "Kilometer 4".
    pub split: fn(usize) -> String,
    /// A climb or a descent: "+14 m".
    pub climb: fn(f32) -> String,
    /// Below the facts of a split: its pace against the average, its climb, and the time so far.
    pub facts: [String; 3],
    /// While there is no split.
    pub empty: String,
}
impl Default for RunWords {
    fn default() -> Self {
        Self {
            pace: |time| format!("{time} /km"),
            way: |km| format!("{km:.1} km"),
            split: |n| format!("Kilometer {n}"),
            climb: |m| match m.round() as i32 {
                0 => "0 m".into(),
                m if m > 0 => format!("+{m} m"),
                m => format!("−{} m", -m),
            },
            facts: ["To average", "Climb", "So far"].map(Into::into),
            empty: "No run yet".into(),
        }
    }
}

/// The splits of a run as slabs of the ground: as high as the hills, and stronger in color the
/// faster it went. A finger or the arrow keys lift one out and say more about it.
///
/// ```
/// use rusty_gui::{RunSplit, RunSplits};
/// let run = RunSplits::new("Morning run", 32., [
///     RunSplit::new(318., 41.),
///     RunSplit::new(305., 38.),
///     RunSplit::new(120., 38.).with_length(0.4),
/// ]);
/// assert_eq!(run.distance(), 2.4);
/// ```
#[derive(Debug)]
pub struct RunSplits {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The slab that is lifted.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    /// How high the ground is at the start.
    start: f32,
    splits: Vec<RunSplit>,
    shown: usize,
    before: Option<usize>,
    words: RunWords,
    places: Story,
}
const SLABS: usize = 10;

impl RunSplits {
    const EASES: usize = 1;
    /// A name, how high the ground is at the start, and the splits. The fastest one is shown.
    pub fn new(
        name: impl Into<String>,
        start: f32,
        splits: impl IntoIterator<Item = RunSplit>,
    ) -> Self {
        let splits: Vec<_> = splits.into_iter().filter(|s| s.seconds > 0.).collect();
        let whole = splits.iter().enumerate().filter(|s| s.1.length >= 1.);
        let fastest = whole.min_by(|a, b| a.1.pace().total_cmp(&b.1.pace()));
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            start: sound(start, 0.),
            shown: fastest.map_or(0, |s| s.0),
            splits,
            before: None,
            words: RunWords::default(),
            places: Story::default(),
        }
    }
    /// Other words, for example for miles.
    #[must_use]
    pub fn with_words(mut self, words: RunWords) -> Self {
        self.words = words;
        self
    }
    /// The whole way.
    #[must_use]
    pub fn distance(&self) -> f32 {
        self.splits.iter().map(|s| s.length).sum()
    }
    /// The whole time in seconds.
    #[must_use]
    pub fn seconds(&self) -> f32 {
        self.splits.iter().map(|s| s.seconds).sum()
    }
    /// The number of the split that is lifted, counted from 0.
    #[must_use]
    pub fn shown(&self) -> usize {
        self.shown
    }
    /// Lifts another split.
    pub fn set_shown(&mut self, i: usize) {
        self.shown = i.min(self.splits.len().saturating_sub(1));
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value() && !self.splits.is_empty()
    }
    fn average(&self) -> f32 {
        self.seconds() / self.distance().max(0.01)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.shown as f32]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    fn act(&mut self, act: Act) {
        let last = self.splits.len().saturating_sub(1);
        match act {
            Act::Drag(_, pos) => {
                self.before.get_or_insert(self.shown);
                let g = self.ground(self.places.place(PICTURE));
                let way = (pos.x - g.left) / g.wide * self.distance();
                let mut sum = 0.;
                let after = self.splits.iter().position(|s| {
                    sum += s.length;
                    way < sum
                });
                self.shown = after.unwrap_or(last);
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => self.shown = self.before.take().unwrap_or(self.shown).min(last),
            Act::Step(_, n) => {
                self.shown = (self.shown as i32 + n as i32).clamp(0, last as i32) as usize;
            }
            Act::End(_, most) => self.shown = if most { last } else { 0 },
            Act::Set(_, to) => self.set_shown((to - 1.).max(0.).round() as usize),
            Act::Press(_) => {}
        }
    }
    fn pace(&self, seconds: f32) -> String {
        (self.words.pace)(&clock(seconds))
    }
    fn way(&self) -> String {
        if self.known() {
            (self.words.way)(self.distance())
        } else {
            "–".into()
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return super::spoken([self.name.as_str(), &self.words.empty]);
        }
        let time = clock(self.seconds());
        super::spoken([
            self.name.as_str(),
            &self.way(),
            &time,
            &self.pace(self.average()),
        ])
    }
    /// How high the ground is before a split.
    fn before(&self, i: usize) -> f32 {
        i.checked_sub(1)
            .and_then(|i| self.splits.get(i))
            .map_or(self.start, |s| s.height)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.places = Story::arrange(&mut self.card, r, ctx, Wants::default());
        self.controls.start();
        if self.card.size() == GlanceSize::Small || !self.known() {
            return;
        }
        let split = self.splits[self.shown];
        let words = super::spoken([
            (self.words.split)(self.shown + 1).as_str(),
            &self.pace(split.pace()),
            &(self.words.climb)(split.height - self.before(self.shown)),
        ]);
        let all = self.splits.len() as f64;
        let deed = Deed::Turn([self.shown as f64 + 1., 1., all, 1.], words);
        let place = self.places.place(PICTURE);
        if all > 1. {
            self.controls.add(SLABS, place, &self.name, deed, true);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_ground(c, self.card.drawn(PICTURE), ctx, seen);
        let known = self.known();
        let empty = &self.words.empty;
        let pace = self.pace(self.average());
        let time = clock(self.seconds());
        let mut told = Told {
            name: self.name.clone(),
            value: self.way(),
            short: if known { pace.clone() } else { empty.clone() },
            more: String::new(),
            detail: match known {
                true => format!("{}  ·  {time}  ·  {pace}", self.way()),
                false => empty.clone(),
            },
        };
        let news = if known { pace } else { empty.clone() };
        paint_news(c, &self.card, &self.places, (&mut told, &news), t, seen);
        if !known {
            return;
        }
        let split = self.splits[self.shown];
        let off = split.pace() - self.average();
        let sign = if off < -0.5 { "−" } else { "+" };
        let so_far: f32 = self.splits[..=self.shown].iter().map(|s| s.seconds).sum();
        let [to, climb, far] = &self.words.facts;
        let facts = [
            (format!("{sign}{}", clock(off.abs())), to.as_str()),
            (
                (self.words.climb)(split.height - self.before(self.shown)),
                climb.as_str(),
            ),
            (clock(so_far), far.as_str()),
        ];
        self.places.paint_facts(c, &self.card, &facts, t, seen);
    }

    /// Where the ground lies in a picture.
    fn ground(&self, r: Rect) -> Ground {
        let small = self.card.size() == GlanceSize::Small;
        let deep = Point::new(r.width * 0.05, r.height * if small { 0.1 } else { 0.085 });
        let edge = if small { 4. } else { 10. };
        Ground {
            left: r.x + edge,
            wide: r.width - edge * 2. - deep.x,
            deep,
        }
    }
    fn paint_ground(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let g = self.ground(r);
        let foot = if small { s.s1 } else { s.s6 };
        let base = r.bottom() - foot;
        let known = self.card.state().has_value();
        let fallback = [RunSplit::new(1., 0.); 5];
        let splits = if known && !self.splits.is_empty() {
            &self.splits[..]
        } else {
            &fallback[..]
        };
        // The heights fill the picture, and a flat run stays flat.
        let heights = splits.iter().map(|s| s.height).chain([self.start]);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for h in heights {
            (low, high) = (low.min(h), high.max(h));
        }
        let top = r.y + g.deep.y + if small { s.s2 } else { s.s8 };
        let room = base - top;
        let up = |h: f32| {
            let k = (h - low) / (high - low).max(24.);
            base - room * (0.34 + 0.66 * k)
        };
        let paces = || splits.iter().map(RunSplit::pace);
        let (fast, slow) = (paces().fold(f32::MAX, f32::min), paces().fold(0., f32::max));
        let all: f32 = splits.iter().map(|s| s.length).sum();
        let gap = if splits.len() > 14 { 1. } else { 2.5 };
        let near = self.now()[0];
        let mut x = g.left;
        let tops: Vec<_> = splits
            .iter()
            .map(|s| {
                let from = x;
                x += g.wide * s.length / all;
                (from, x - gap)
            })
            .collect();
        let mut marks = Vec::new();
        // Each front covers the side of the slab before it.
        for i in 0..splits.len() {
            let split = &splits[i];
            let (x0, x1) = tops[i];
            let close = if small || !known {
                0.
            } else {
                (1. - (i as f32 - near).abs()).clamp(0., 1.)
            };
            let rise = close * if large { 12. } else { 8. };
            let (y0, y1) = if known {
                (up(self.before(i)) - rise, up(split.height) - rise)
            } else {
                (base - room * 0.5, base - room * 0.5)
            };
            let k = part((slow - split.pace()) / (slow - fast).max(1.));
            let tone = if known {
                let pale = ink.of(1, [0.86, 0.42], 0.06);
                let strong = ink.of(1, [0.66, 0.74], 0.185);
                pale.mix(strong, k)
            } else {
                p.neutral_scale.step(4)
            };
            let tone = tone.mix(ink.white(), 0.08 * close);
            let dark = tone.mix(ink.night(), 0.34);
            let lit = tone.mix(ink.white(), if ink.dark { 0.24 } else { 0.5 });
            let foot = base - rise * 0.4;
            let (dx, dy) = (g.deep.x, -g.deep.y);
            let at = |x: f32, y: f32| Point::new(x, y);
            // The side in the shade, the front, and the top with the way on it.
            c.fill_polygon(
                &[
                    at(x1, y1),
                    at(x1 + dx, y1 + dy),
                    at(x1 + dx, foot + dy),
                    at(x1, foot),
                ],
                dark,
            );
            c.fill_polygon(&[at(x0, y0), at(x1, y1), at(x1, foot), at(x0, foot)], tone);
            c.fill_polygon(
                &[
                    at(x0, y0),
                    at(x0 + dx, y0 + dy),
                    at(x1 + dx, y1 + dy),
                    at(x1, y1),
                ],
                lit,
            );
            let mid = |x: f32, y: f32| at(x + dx * 0.5, y + dy * 0.5);
            let way = ink.night().with_alpha(0.55);
            c.draw_line(mid(x0, y0), mid(x1, y1), if small { 1.4 } else { 2.2 }, way);
            if known && close > 0. {
                let front = [
                    at(x0, y0),
                    at(x1, y1),
                    at(x1, foot),
                    at(x0, foot),
                    at(x0, y0),
                ];
                let o = Point::new((x0 + x1 + dx) * 0.5, y0.min(y1) + dy - s.s3);
                marks.push((front, clock(split.pace()), o, close));
            }
        }
        // The one that is lifted has a line around it, and its pace.
        for (front, words, o, close) in marks {
            crate::widgets::fields::draw_way(c, &front, 1.5, p.text.with_alpha(close));
            let font = (t.type_scale.copy, FontWeight::SemiBold);
            let half = crate::font::measure_text(&words, font.0, font.1).width * 0.5 + 2.;
            let o = Point::new(o.x.clamp(r.x + half, r.right() - half), o.y);
            let tone = self.card.state().ink(t).with_alpha(close * seen);
            label(c, o, &words, font, tone);
        }
        if small || !known {
            return;
        }
        // Every number that has room.
        let wide = g.wide / all;
        let each = (18. / wide).ceil().max(1.) as usize;
        for (i, (x0, x1)) in tops.iter().enumerate() {
            let here = i == self.shown;
            let hidden = i.abs_diff(self.shown) < each && each > 1;
            if (!here && ((i + 1) % each != 0 || hidden)) || splits[i].length < 0.35 {
                continue;
            }
            let weight = if here {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            };
            let tone = if here { p.text } else { p.muted };
            let o = Point::new((x0 + x1) * 0.5, r.bottom() - foot * 0.5 + s.s0_5);
            let font = (t.type_scale.meta, weight);
            label(c, o, &(i + 1).to_string(), font, tone.with_alpha(seen));
        }
        if self.controls.look(self.id, SLABS, ctx).focus {
            let round = CornerRadii::all(t.radii.control());
            let place = r.inset(Insets::all(t.focus_width + s.s0_5));
            c.draw_focus_ring(place, round, t.focus_width, 0., p.focus);
        }
    }
}
/// The left edge, the width, and the way to the back.
struct Ground {
    left: f32,
    wide: f32,
    deep: Point,
}
live_card!(RunSplits);
