//! The plates for a weight on the bar, and the sets that are left.
use super::daily_parts::{knob, label, sound};
use super::home_parts::{
    Act, Controls, Deed, Look, PICTURE, Story, Told, Wants, card_access, card_methods, ink_on,
    text, tick, well,
};
use super::live_parts::{
    Beat, Tones, choice_place, choices_height, eases, is_small, live_card, paint_news,
};
use super::time_parts::{fade, for_finger, oval};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*, widgets::draw_icon};

/// What a person did in a [`BarbellLoad`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarbellEvent {
    /// Chose another weight.
    Weight(f32),
    /// Finished a set, or took that back. A good moment to start a timer for the rest.
    Set(usize, bool),
}

/// The words of a [`BarbellLoad`].
#[derive(Clone, Debug)]
pub struct BarbellWords {
    /// What the weights are measured in.
    pub unit: String,
    /// The two buttons: less, and more.
    pub buttons: [String; 2],
    /// The plates of one side, such as "20 + 10".
    pub side: fn(&str) -> String,
    /// Nothing but the bar.
    pub empty: String,
    /// The set of now, the count of sets, and its repetitions.
    pub set: fn(usize, usize, u8) -> String,
    /// All sets are done.
    pub done: String,
}
impl Default for BarbellWords {
    fn default() -> Self {
        Self {
            unit: "kg".into(),
            buttons: ["Less weight", "More weight"].map(Into::into),
            side: |plates| format!("{plates} per side"),
            empty: "Empty bar".into(),
            set: |n, all, reps| format!("Set {n} of {all}, {reps} reps"),
            done: "All sets done".into(),
        }
    }
}

/// Which plates go on a bar for a weight. The card works them out, heavy ones first, and keeps
/// the sets.
///
/// ```
/// use rusty_gui::{BarbellEvent, BarbellLoad};
/// let mut squat = BarbellLoad::new("Back squat", 82.5).with_sets([5, 5, 5]);
/// // 20 for the bar, and on each side:
/// assert_eq!(squat.side(), [25., 5., 1.25]);
/// for event in squat.take_events() {
///     if let BarbellEvent::Set(_, true) = event {
///         // Start the timer for the rest.
///     }
/// }
/// ```
#[derive(Debug)]
pub struct BarbellLoad {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How far the plates have slid onto the bar.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    weight: f32,
    bar: f32,
    plates: Vec<f32>,
    sets: Vec<(u8, bool)>,
    /// Counts changes, so that the plates slide on again.
    slid: f32,
    events: Vec<BarbellEvent>,
    words: BarbellWords,
    places: Story,
}
const LESS: usize = 10;
const MORE: usize = 11;
const SETS: usize = 20;
/// Sets that have room.
const MOST: usize = 6;
/// No bar carries more.
const HEAVY: f32 = 999.;

impl BarbellLoad {
    const EASES: usize = 1;
    /// A name and the whole weight, with a bar of 20 and plates from 25 to 1.25.
    pub fn new(name: impl Into<String>, weight: f32) -> Self {
        let mut load = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            weight: 0.,
            bar: 20.,
            plates: vec![25., 20., 15., 10., 5., 2.5, 1.25],
            sets: Vec::new(),
            slid: 0.,
            events: Vec::new(),
            words: BarbellWords::default(),
            places: Story::default(),
        };
        load.set_weight(weight);
        load
    }
    /// Another bar, and the plates that are there, for one side each.
    #[must_use]
    pub fn with_bar(mut self, bar: f32, plates: impl IntoIterator<Item = f32>) -> Self {
        self.bar = sound(bar, 20.).clamp(0., HEAVY);
        self.plates = plates
            .into_iter()
            .filter(|p| *p > 0.05 && *p < HEAVY)
            .collect();
        self.plates.sort_by(|a, b| b.total_cmp(a));
        self.set_weight(self.weight);
        self
    }
    /// The repetitions of each set. Six have room.
    #[must_use]
    pub fn with_sets(mut self, reps: impl IntoIterator<Item = u8>) -> Self {
        self.sets = reps.into_iter().take(MOST).map(|n| (n, false)).collect();
        self
    }
    /// How many sets are done.
    #[must_use]
    pub fn with_done(mut self, count: usize) -> Self {
        for (i, set) in self.sets.iter_mut().enumerate() {
            set.1 = i < count;
        }
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: BarbellWords) -> Self {
        self.words = words;
        self
    }
    /// The whole weight, as near as the plates come to it.
    pub fn set_weight(&mut self, weight: f32) {
        let step = self.step();
        let side = (sound(weight, self.bar) - self.bar).clamp(0., HEAVY);
        let next = self.bar + (side / step).round() * step;
        if (next - self.weight).abs() > 0.01 {
            self.weight = next;
            self.slid += 1.;
        }
    }
    /// The whole weight.
    #[must_use]
    pub fn weight(&self) -> f32 {
        self.weight
    }
    /// The smallest change: the lightest plate on both sides.
    #[must_use]
    pub fn step(&self) -> f32 {
        self.plates.last().map_or(1., |p| p * 2.)
    }
    /// The plates of one side, from the inside.
    #[must_use]
    pub fn side(&self) -> Vec<f32> {
        let mut left = (self.weight - self.bar) * 0.5 + 0.01;
        let mut side = Vec::new();
        for plate in &self.plates {
            while left >= *plate {
                side.push(*plate);
                left -= plate;
            }
        }
        side
    }
    /// What a person did since the last call.
    pub fn take_events(&mut self) -> Vec<BarbellEvent> {
        std::mem::take(&mut self.events)
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.slid]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        if self.known() {
            self.total()
        } else {
            String::new()
        }
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else {
            return;
        };
        match key {
            LESS | MORE => {
                let before = self.weight;
                let by = if key == MORE {
                    self.step()
                } else {
                    -self.step()
                };
                self.set_weight(before + by);
                if self.weight != before {
                    self.events.push(BarbellEvent::Weight(self.weight));
                }
            }
            key => {
                let i = key - SETS;
                if let Some(set) = self.sets.get_mut(i) {
                    set.1 = !set.1;
                    self.events.push(BarbellEvent::Set(i, set.1));
                }
            }
        }
    }
    /// A weight without zeros at its end.
    fn number(v: f32) -> String {
        let words = format!("{v:.2}");
        words.trim_end_matches('0').trim_end_matches('.').into()
    }
    fn total(&self) -> String {
        if self.known() {
            format!("{} {}", Self::number(self.weight), self.words.unit)
        } else {
            "–".into()
        }
    }
    fn plates_line(&self) -> String {
        let side = self.side();
        if side.is_empty() {
            return self.words.empty.clone();
        }
        // "2 × 25 + 10", and not the same number again and again.
        let mut groups: Vec<(f32, usize)> = Vec::new();
        for plate in side {
            match groups.last_mut() {
                Some((same, n)) if *same == plate => *n += 1,
                _ => groups.push((plate, 1)),
            }
        }
        let group = |(plate, n): (f32, usize)| match n {
            1 => Self::number(plate),
            n => format!("{n} × {}", Self::number(plate)),
        };
        let words: Vec<_> = groups.into_iter().map(group).collect();
        (self.words.side)(&words.join(" + "))
    }
    fn set_line(&self) -> String {
        match self.sets.iter().position(|s| !s.1) {
            _ if self.sets.is_empty() => String::new(),
            Some(i) => (self.words.set)(i + 1, self.sets.len(), self.sets[i].0),
            None => self.words.done.clone(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let (total, plates, sets) = (self.total(), self.plates_line(), self.set_line());
        super::spoken([self.name.as_str(), &total, &plates, &sets])
    }

    /// The round buttons at both sides of the weight in Large.
    fn buttons(&self, r: Rect, t: &Theme) -> [Rect; 2] {
        let side = t.control_heights.md;
        let y = r.y + t.spacing.s2;
        let edge = t.spacing.s3;
        [r.x + edge, r.right() - edge - side].map(|x| Rect::new(x, y, side, side))
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let wants = Wants {
            bar: if self.sets.is_empty() {
                0.
            } else {
                choices_height(r.width, self.sets.len(), ctx)
            },
            ..Wants::default()
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        if self.card.size() != GlanceSize::Large {
            return;
        }
        let usable = self.usable();
        let places = self.buttons(self.places.place(PICTURE), t);
        let can = [self.weight > self.bar, self.weight < HEAVY];
        for (i, key) in [LESS, MORE].into_iter().enumerate() {
            let room = for_finger(places[i], ctx.control_height());
            let name = &self.words.buttons[i];
            self.controls
                .add(key, room, name, Deed::Press, usable && can[i]);
        }
        self.controls.next_row();
        for (i, (reps, done)) in self.sets.iter().enumerate() {
            let place = choice_place(self.places.bar, self.sets.len(), i, t);
            let name = (self.words.set)(i + 1, self.sets.len(), *reps);
            self.controls
                .add(SETS + i, place, name, Deed::Toggle(*done), usable);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        let large = self.card.size() == GlanceSize::Large;
        let head = if large {
            t.control_heights.md + t.spacing.s4
        } else {
            0.
        };
        let place = Rect::new(
            picture.x,
            picture.y + head,
            picture.width,
            picture.height - head,
        );
        let paint = |c: &mut Canvas<'_>, r: Rect| self.paint_bar(c, r, t);
        self.card.paint_picture(c, place, None, t, paint);
        if large {
            let places = self.buttons(picture, t);
            let font = (t.type_scale.display, FontWeight::SemiBold);
            let o = Point::new(picture.center().x, places[0].center().y);
            let tone = self.card.state().ink(t).with_alpha(seen);
            label(c, o, &self.total(), font, tone);
            let signs = [(LESS, IconName::Minus), (MORE, IconName::Plus)];
            for ((key, icon), r) in signs.into_iter().zip(places) {
                let look = self.controls.look(self.id, key, ctx);
                if self.controls.enabled(key) {
                    knob(c, (r.center(), r.width), look, Some(icon), t);
                } else {
                    let round = CornerRadii::all(r.width * 0.5);
                    c.stroke_rounded_rect(r, round, t.border_width(), t.palette.border);
                    let r = r.inset(Insets::all(r.width * 0.24));
                    draw_icon(c, r, icon, t.input_border_width(), t.palette.muted);
                }
            }
        }
        let line = self.plates_line();
        let mut told = Told {
            name: self.name.clone(),
            value: self.total(),
            short: self.name.clone(),
            more: String::new(),
            detail: line.clone(),
        };
        paint_news(c, &self.card, &self.places, (&mut told, &line), t, seen);
        for (i, (reps, done)) in self.sets.iter().enumerate() {
            if self.controls.has(SETS + i) {
                let look = self.controls.look(self.id, SETS + i, ctx);
                self.paint_set(c, (i, *reps, *done), look, t, seen);
            }
        }
    }
    fn paint_set(
        &self,
        c: &mut Canvas<'_>,
        (i, reps, done): (usize, u8, bool),
        look: Look,
        t: &Theme,
        seen: f32,
    ) {
        let (p, s) = (&t.palette, t.spacing);
        let r = self.controls.rect(SETS + i);
        let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
        let next = self.sets.iter().position(|s| !s.1) == Some(i);
        let tone = self
            .card
            .state()
            .tint(crate::theme_presets::data_color(t, 5), t);
        let fill = match look {
            Look { press: true, .. } => p.press,
            Look { hover: true, .. } if !done => p.hover,
            _ if done => tone,
            _ => well(t),
        };
        c.fill_rounded_rect(r, round, fill.with_alpha(seen));
        if next {
            let edge = p.text.with_alpha(0.55 * seen);
            c.stroke_rounded_rect(r, round, t.input_border_width(), edge);
        }
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        let ink = ink_on(fill, t).with_alpha(seen);
        if done {
            let side = s.s4 + s.s0_5;
            let place = super::daily_parts::around(r.center(), side);
            draw_icon(c, place, IconName::Check, t.focus_width, ink);
        } else {
            let font = (t.type_scale.copy_lg, FontWeight::SemiBold);
            text(c, t, r, &reps.to_string(), font, ink, 0.5);
        }
    }

    /// The color of a plate by its rank, and how high and thick it is against the biggest.
    fn plate(&self, plate: f32, ink: &Tones<'_>) -> (Color, f32, f32) {
        let rank = self.plates.iter().position(|p| *p == plate).unwrap_or(0);
        let color = match rank {
            0 => ink.of(7, [0.55, 0.56], 0.19),
            1 => ink.of(0, [0.5, 0.54], 0.17),
            2 => ink.of(3, [0.8, 0.78], 0.16),
            3 => ink.of(5, [0.56, 0.58], 0.15),
            4 => ink.steel(1.).mix(ink.white(), 0.6),
            5 => ink.night().mix(ink.steel(0.5), 0.35),
            _ => ink.steel(0.6),
        };
        let most = self.plates.first().copied().unwrap_or(1.).max(0.1);
        let k = (plate / most).clamp(0.02, 1.);
        (
            color,
            (0.3 + 0.7 * k.powf(0.55)).min(1.),
            0.34 + 0.66 * k.sqrt(),
        )
    }
    fn paint_bar(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let small = is_small(&self.card);
        let side = if self.known() {
            self.side()
        } else {
            Vec::new()
        };
        let y = r.center().y;
        let tall = r.height * 0.47;
        let (bar, sleeve) = (r.height * 0.045, r.height * 0.075);
        let start = r.x + r.width * if small { 0.24 } else { 0.27 };
        let end = r.right() - r.width * 0.07;
        // The plates share the sleeve when there are many of them.
        let shapes: Vec<_> = side.iter().map(|p| self.plate(*p, &ink)).collect();
        let thick = r.height * 0.15;
        let whole: f32 = shapes.iter().map(|s| s.2 * thick).sum();
        let turn = 0.26;
        let room = end - start - thick - tall * turn;
        let thick = thick * (room / whole.max(1.)).min(1.);
        let rod = |c: &mut Canvas<'_>, x: f32, to: f32, half: f32| {
            let stops = [
                (0., ink.steel(0.45)),
                (0.3, ink.steel(1.)),
                (0.62, ink.steel(0.5)),
                (1., ink.steel(0.12)),
            ];
            fade(c, Rect::new(x, y - half, to - x, half * 2.), 0., &stops);
        };
        // The shaft with its rough part, coming from the left.
        rod(c, r.x, start, bar);
        let line = ink.night().with_alpha(0.3);
        let mut x = r.x + 2.;
        while x < start - r.width * 0.07 {
            let a = Point::new(x, y - bar + 1.);
            c.draw_line(a, Point::new(x + bar * 1.2, y + bar - 1.), 0.8, line);
            x += 3.5;
        }
        rod(c, start, end, sleeve);
        let tip = ink.steel(0.72);
        oval(c, Point::new(end, y), sleeve * 0.42, 1. / 0.42, tip);
        oval(
            c,
            Point::new(end, y),
            sleeve * 0.2,
            1. / 0.42,
            ink.steel(0.3),
        );
        // The collar that the plates lean on.
        let collar = r.height * 0.12;
        let disc = |c: &mut Canvas<'_>, x: f32, wide: f32, half: f32, color: Color| {
            let (lit, deep) = (color.mix(ink.white(), 0.24), color.mix(ink.night(), 0.42));
            let rx = half * turn;
            // The far edge, the rim between, and the face with its groove.
            oval(c, Point::new(x, y), rx, 1. / turn, deep);
            let stops = [(0., lit), (0.22, color), (0.7, deep), (1., deep)];
            fade(c, Rect::new(x, y - half, wide, half * 2.), 0., &stops);
            let o = Point::new(x + wide, y);
            oval(c, o, rx, 1. / turn, color.mix(ink.night(), 0.1));
            oval(c, o, rx * 0.965, 1. / turn, color.mix(ink.white(), 0.1));
            o
        };
        disc(c, start, r.height * 0.05, collar, ink.steel(0.55));
        let glide = (self.now()[0] - self.slid + 1.).clamp(0., 1.);
        let mut x = start + r.height * 0.05;
        for (i, (color, high, wide)) in shapes.iter().enumerate() {
            let last = i + 1 == shapes.len();
            // The outermost plate slides on.
            let slide = if last { (1. - glide) * thick * 2.4 } else { 0. };
            let half = tall * high;
            let o = disc(c, x + slide, wide * thick, half, *color);
            let deep = color.mix(ink.night(), 0.3);
            if half > r.height * 0.18 {
                oval(c, o, half * turn * 0.76, 1. / turn, deep);
                oval(
                    c,
                    o,
                    half * turn * 0.72,
                    1. / turn,
                    color.mix(ink.white(), 0.04),
                );
            }
            let hub = (sleeve * 1.9).min(half * 0.7);
            oval(c, o, hub * turn, 1. / turn, ink.steel(0.85));
            oval(c, o, (hub - 2.) * turn, 1. / turn, ink.steel(0.5));
            x += wide * thick;
            // The sleeve goes on through the hole.
            rod(c, x + slide, end, sleeve);
            oval(c, Point::new(end, y), sleeve * 0.42, 1. / 0.42, tip);
            oval(
                c,
                Point::new(end, y),
                sleeve * 0.2,
                1. / 0.42,
                ink.steel(0.3),
            );
        }
        if !shapes.is_empty() {
            // A clamp holds them.
            let x = (x + thick * 0.35).min(end - thick * 0.6);
            let clamp = ink.night().mix(ink.steel(0.4), 0.25);
            disc(c, x, thick * 0.42, sleeve * 1.7, clamp);
            rod(c, x + thick * 0.42, end, sleeve);
            oval(c, Point::new(end, y), sleeve * 0.42, 1. / 0.42, tip);
            oval(
                c,
                Point::new(end, y),
                sleeve * 0.2,
                1. / 0.42,
                ink.steel(0.3),
            );
        }
    }
}
live_card!(BarbellLoad);
