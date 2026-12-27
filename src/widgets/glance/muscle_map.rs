//! A body from both sides, with every muscle in the color of the work it did.
use super::daily_parts::sound;
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, shape, tick, warm,
};
use super::live_parts::{Beat, Tones, eases, is_small, live_card, paint_news, part};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// The muscles of a [`MuscleMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Muscle {
    /// The shoulders, from both sides.
    Shoulders,
    /// The chest.
    Chest,
    /// The front of the upper arms.
    Biceps,
    /// The back of the upper arms.
    Triceps,
    /// The forearms, from both sides.
    Forearms,
    /// The belly.
    Abs,
    /// The sides of the belly.
    Obliques,
    /// Between the shoulder blades.
    UpperBack,
    /// The wide muscles of the back.
    Lats,
    /// The lower back.
    LowerBack,
    /// The seat.
    Glutes,
    /// The front of the thighs.
    Quads,
    /// The back of the thighs.
    Hamstrings,
    /// The calves, from both sides.
    Calves,
}
impl Muscle {
    /// All of them, from the shoulders down.
    pub const ALL: [Self; 14] = [
        Self::Shoulders,
        Self::Chest,
        Self::Biceps,
        Self::Triceps,
        Self::Forearms,
        Self::Abs,
        Self::Obliques,
        Self::UpperBack,
        Self::Lats,
        Self::LowerBack,
        Self::Glutes,
        Self::Quads,
        Self::Hamstrings,
        Self::Calves,
    ];
}

/// The words of a [`MuscleMap`].
#[derive(Clone, Debug)]
pub struct MuscleWords {
    /// The names in the order of [`Muscle::ALL`].
    pub muscles: [String; 14],
    /// The load in words, from nothing to much.
    pub loads: [String; 4],
    /// What the picture is for a screen reader.
    pub map: String,
}
impl Default for MuscleWords {
    fn default() -> Self {
        Self {
            muscles: [
                "Shoulders",
                "Chest",
                "Biceps",
                "Triceps",
                "Forearms",
                "Abs",
                "Obliques",
                "Upper back",
                "Lats",
                "Lower back",
                "Glutes",
                "Quads",
                "Hamstrings",
                "Calves",
            ]
            .map(Into::into),
            loads: ["Rested", "Light", "Worked", "Hard"].map(Into::into),
            map: "Muscle".into(),
        }
    }
}

/// What each muscle did, on a body from the front and from the back. The app says the load from
/// 0 to 1; the card draws it and gives no advice.
///
/// ```
/// use rusty_gui::{Muscle, MuscleMap};
/// let mut week = MuscleMap::new("This week")
///     .with_load(Muscle::Quads, 0.9, "Yesterday")
///     .with_load(Muscle::Glutes, 0.6, "Yesterday");
/// week.add_load(Muscle::Quads, 0.3);
/// assert_eq!(week.load(Muscle::Quads), 1.);
/// ```
#[derive(Debug)]
pub struct MuscleMap {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The load of each muscle.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    loads: [f32; 14],
    notes: [String; 14],
    shown: usize,
    before: Option<usize>,
    words: MuscleWords,
    places: Story,
}
const MAP: usize = 10;

/// Half of a body on a field of 100, from its middle to the right. The other half is its mirror.
const FRONT: [(usize, &str); 8] = [
    (
        0,
        "M7.7 17.4C11.8 17.4 14.6 20 14.8 24.4C14.8 26.6 14.2 28.2 13 29.6C11.8 27 10.4 24.5 8.5 \
         22.4C7.7 20.8 7.5 19 7.7 17.4Z",
    ),
    (
        1,
        "M0.6 20C3 18.7 5.4 18.2 6.8 18.6C7 21 8 23.2 9.6 25C10 27.8 8.6 30.4 5.7 31.2C3.4 31.6 \
         1.4 31 0.6 30Z",
    ),
    (
        2,
        "M12.7 30.6C14 29.6 15 27.8 15.4 26.2C16.7 28.8 17.3 32 17.1 35C16.9 37.6 15.8 39.2 14.7 \
         39.5C13.2 38.6 11.9 34.8 12.7 30.6Z",
    ),
    (
        4,
        "M14.4 40.7C15.7 40.4 17 39 17.6 36.9C19.2 39.8 20.2 44.2 19.9 48.8L17.7 49.7C16 46.9 \
         14.4 43.6 14.4 40.7Z",
    ),
    (
        5,
        "M0.5 31.8C2 32.5 3.8 32.5 5.1 32.1C5.5 36.2 5.3 42 3.9 47.2C2.9 49.8 1.5 51.4 0.5 52Z",
    ),
    (
        6,
        "M6 32C7.6 31.3 8.9 30.1 9.5 28.6C9.7 32.2 8.7 36 8.9 40C9.1 43 9.9 45.4 10.4 47.6C8.6 \
         47.4 6.4 48.2 5 49.2C6.2 44.2 6.5 37 6 32Z",
    ),
    (
        11,
        "M10.9 52.6C12.5 58 12.3 65.4 10 72.6C9 74.4 6.8 74.6 5.6 73.2C4.2 69 1.7 62.2 0.9 \
         57.6C3.8 55.4 7.7 53.4 10.9 52.6Z",
    ),
    (
        13,
        "M5.6 79.4C6.8 80.2 8.3 80.2 9.4 79.4C10.9 82.8 10.7 87.2 9.2 92.4H6.8C5.5 88 4.8 83 5.6 \
         79.4Z",
    ),
];
const BACK: [(usize, &str); 9] = [
    (0, FRONT[0].1),
    (
        7,
        "M0.4 13.6H2.6C2.9 15.8 4.4 16.8 7 17.6C6.6 20.6 3.4 25.6 0.4 31Z",
    ),
    (3, FRONT[2].1),
    (4, FRONT[3].1),
    (
        8,
        "M1.1 31.8C3.2 27.2 5.8 23 7.9 20.8C8.9 23.2 10.3 25.4 11.2 27.2C11 32.2 9.2 38.4 5.9 \
         42.2C3.9 40.4 1.7 36.4 1.1 31.8Z",
    ),
    (
        9,
        "M0.4 34.2C1.2 38.6 3 42 5.1 43.4C5.8 45.4 6.2 46.8 6.4 48.2C4.2 47.8 1.7 48.8 0.4 50.8Z",
    ),
    (
        10,
        "M0.4 52.2C2.1 49.7 5.6 48.9 9 49.9C11 51.8 11.5 55.6 10.4 58.8C7.3 61 2.7 60.8 0.4 59Z",
    ),
    (
        12,
        "M0.9 61C4.1 62.4 7.8 62 10.8 60.2C11.9 64.4 11 69.8 9.6 74.8C8.3 75.7 6.6 75.5 5.6 \
         74.6C3.7 70.2 1.6 65.4 0.9 61Z",
    ),
    (
        13,
        "M5.4 76.5C6.9 77.3 8.5 77.3 9.8 76.5C11.5 79.9 11.3 84.4 9.4 87.8C8.1 88.6 6.9 88.4 6 \
         87.6C4.8 84 4.5 79.9 5.4 76.5Z",
    ),
];
/// What is no muscle of the map: neck, hands, hips, knees and feet, in front and at the back.
const PLAIN: [&str; 2] = [
    "M0 12.6H2.6C2.8 15.2 4 16 7.2 17L6.6 18C4 17.8 1.6 18.8 0 19.4ZM17.9 50.6L20.1 49.7C21.5 \
     51.3 21.9 54.4 21 56.9C20.4 58.5 18.7 58.3 18.2 56.4C17.8 54.4 17.7 52.4 17.9 50.6ZM0.5 \
     53.2C1.7 52.4 3.9 50.2 5.6 49.9C7.8 48.9 9.9 48.8 10.5 49.2L10.8 51.6C7.4 52.6 3.2 54.4 0.5 \
     56.4ZM5.7 74.8C7 75.8 8.8 75.6 9.8 74.7C10.2 76.4 9.8 77.8 9.2 78.6H6.1C5.4 77.6 5.2 76.4 \
     5.7 74.8ZM6.6 93.4H9.4C10 95 12 96.4 12.2 97.8C12.2 98.8 8.3 99 6.8 98.6C6 97 6.2 95 6.6 \
     93.4Z",
    "M0 12.6H2.6V13H0ZM17.9 50.6L20.1 49.7C21.5 51.3 21.9 54.4 21 56.9C20.4 58.5 18.7 58.3 18.2 \
     56.4C17.8 54.4 17.7 52.4 17.9 50.6ZM9.9 29.8C9.7 33 9.2 36.6 9 40C9.1 43 9.9 45.8 10.4 \
     48.8C9.2 48.4 8.2 48.2 7.3 48.2C7 46 6.6 44.4 6.2 43C8.2 40.4 9.6 35.4 9.9 29.8ZM6.4 \
     89.2C7.2 89.6 8.1 89.6 9 89.2L8.8 94H6.6ZM6.2 94.8H9.4C10.5 96 11.1 97.4 10.5 98.6H6.2Z",
];
/// How far the two bodies stand from the middle, on the field.
const ASIDE: f32 = 27.;

impl MuscleMap {
    const EASES: usize = 14;
    /// A body that rested.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            loads: [0.; 14],
            notes: Default::default(),
            shown: 0,
            before: None,
            words: MuscleWords::default(),
            places: Story::default(),
        }
    }
    /// The load of a muscle from 0 to 1, and a note such as "2 days ago". The muscle with the
    /// most load is shown.
    #[must_use]
    pub fn with_load(mut self, muscle: Muscle, load: f32, note: impl Into<String>) -> Self {
        self.set_load(muscle, load, note);
        let most = |i: &usize| (self.loads[*i] * 1000.) as i32;
        self.shown = (0..14).rev().max_by_key(most).unwrap_or(0);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: MuscleWords) -> Self {
        self.words = words;
        self
    }
    /// The load of a muscle from 0 to 1, and a note such as "2 days ago".
    pub fn set_load(&mut self, muscle: Muscle, load: f32, note: impl Into<String>) {
        self.loads[muscle as usize] = part(load);
        self.notes[muscle as usize] = note.into();
    }
    /// More load, for example after a set.
    pub fn add_load(&mut self, muscle: Muscle, load: f32) {
        let i = muscle as usize;
        self.loads[i] = part(self.loads[i] + sound(load, 0.));
    }
    /// The load of a muscle.
    #[must_use]
    pub fn load(&self, muscle: Muscle) -> f32 {
        self.loads[muscle as usize]
    }
    /// The muscle that is shown.
    #[must_use]
    pub fn shown(&self) -> Muscle {
        Muscle::ALL[self.shown]
    }
    /// Shows another one.
    pub fn set_shown(&mut self, muscle: Muscle) {
        self.shown = muscle as usize;
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        self.loads
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Drag(_, pos) => {
                self.before.get_or_insert(self.shown);
                if let Some(i) = self.muscle_at(pos) {
                    self.shown = i;
                }
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => self.shown = self.before.take().unwrap_or(self.shown),
            Act::Step(_, n) => self.shown = (self.shown as i32 + n as i32).rem_euclid(14) as usize,
            Act::End(_, most) => self.shown = if most { 13 } else { 0 },
            Act::Set(_, to) => self.shown = (to - 1.).clamp(0., 13.).round() as usize,
            Act::Press(_) => {}
        }
    }
    /// The scale of the picture, and the middle of each body.
    fn bodies(r: Rect) -> (f32, [Point; 2]) {
        let step = (r.height / 100.).min(r.width / 100.);
        let y = r.y + (r.height - step * 100.) * 0.5;
        let at = |side: f32| Point::new(r.center().x + side * ASIDE * step, y);
        (step, [at(-1.), at(1.)])
    }
    /// The muscle nearest to a point.
    fn muscle_at(&self, pos: Point) -> Option<usize> {
        let (step, bodies) = Self::bodies(self.places.place(PICTURE));
        let side = usize::from(pos.x > self.places.place(PICTURE).center().x);
        let parts: &[(usize, &str)] = if side == 0 { &FRONT } else { &BACK };
        let o = bodies[side];
        let (x, y) = (((pos.x - o.x) / step).abs(), (pos.y - o.y) / step);
        let far = |path: &str| {
            let outline = shape(path, Point::new, 1.);
            let points = outline.iter().flatten();
            let (mut near, mut sum, mut count) = (f32::MAX, Point::ZERO, 0.);
            for p in points {
                near = near.min((p.x - x).hypot(p.y - y));
                (sum.x, sum.y, count) = (sum.x + p.x, sum.y + p.y, count + 1.);
            }
            let middle = (sum.x / count - x).hypot(sum.y / count - y);
            near.min(middle * 0.6)
        };
        let all = parts.iter().map(|(i, path)| (*i, far(path)));
        let best = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (best.1 < 8.).then_some(best.0)
    }
    fn load_words(&self, i: usize) -> &str {
        let step = match self.loads[i] {
            v if v < 0.08 => 0,
            v if v < 0.4 => 1,
            v if v < 0.75 => 2,
            _ => 3,
        };
        &self.words.loads[step]
    }
    fn detail(&self) -> String {
        let (load, note) = (self.load_words(self.shown), &self.notes[self.shown]);
        if note.is_empty() {
            load.to_owned()
        } else {
            format!("{load}  ·  {note}")
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let muscle = &self.words.muscles[self.shown];
        super::spoken([self.name.as_str(), muscle, self.load_words(self.shown)])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.places = Story::arrange_with(&mut self.card, r, ctx, Wants::default(), false);
        self.controls.start();
        if self.card.size() == GlanceSize::Large && self.known() {
            let words = super::spoken([self.words.muscles[self.shown].as_str(), &self.detail()]);
            let deed = Deed::Turn([self.shown as f64 + 1., 1., 14., 1.], words);
            let place = self.places.place(PICTURE);
            self.controls.add(MAP, place, &self.words.map, deed, true);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_body(c, self.card.drawn(PICTURE), ctx);
        let known = self.known();
        let muscle = &self.words.muscles[self.shown];
        let large = self.card.size() == GlanceSize::Large;
        let mut told = Told {
            name: if large && known {
                muscle.clone()
            } else {
                self.name.clone()
            },
            value: if known { muscle.clone() } else { "–".into() },
            short: self.load_words(self.shown).to_owned(),
            more: String::new(),
            detail: if known {
                self.detail()
            } else {
                self.name.clone()
            },
        };
        if known && self.card.size() == GlanceSize::Medium {
            told.name = self.load_words(self.shown).to_owned();
        }
        let news = &self.notes[self.shown];
        paint_news(c, &self.card, &self.places, (&mut told, news), t, seen);
    }

    fn paint_body(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let ink = Tones::new(t, &self.card);
        let (step, bodies) = Self::bodies(r);
        let loads = self.now();
        let plain = p.neutral_scale.step(if ink.dark { 4 } else { 3 });
        let rested = p.neutral_scale.step(if ink.dark { 6 } else { 5 });
        let look = self.controls.look(self.id, MAP, ctx);
        let marks = self.card.size() == GlanceSize::Large && self.known();
        for (side, o) in bodies.into_iter().enumerate() {
            let halves = |path: &str| -> Vec<Vec<Point>> {
                let half = |k: f32| {
                    let to = move |x: f32, y: f32| Point::new(o.x + x * k * step, o.y + y * step);
                    shape(path, to, step)
                };
                [half(1.), half(-1.)].concat()
            };
            for part in halves(PLAIN[side]) {
                c.fill_polygon(&part, plain);
            }
            let head = Point::new(o.x, o.y + 6.6 * step);
            super::time_parts::oval(c, head, 4.5 * step, 1.32, plain);
            let parts: &[(usize, &str)] = if side == 0 { &FRONT } else { &BACK };
            for (i, path) in parts {
                let load = loads[*i];
                let hot = ink.state.tint(warm(t, 0.1 + 0.9 * load), t);
                let tone = match (load, self.known()) {
                    (load, true) if load > 0.01 => rested.mix(hot, 0.35 + 0.65 * load),
                    _ => rested,
                };
                for part in halves(path) {
                    c.fill_polygon(&part, tone);
                }
                // The belly has its lines.
                if *i == 5 && !is_small(&self.card) {
                    for y in [36.6, 41.4, 46.2] {
                        let half = if y > 46. { 3.8 } else { 5.2 } * step;
                        let y = o.y + y * step;
                        let (a, b) = (Point::new(o.x - half, y), Point::new(o.x + half, y));
                        c.draw_line(a, b, 0.9 * step, p.surface);
                    }
                }
            }
            if !marks {
                continue;
            }
            for (_, path) in parts.iter().filter(|(i, _)| *i == self.shown) {
                for mut part in halves(path) {
                    if let Some(first) = part.first().copied() {
                        part.push(first);
                    }
                    let width = if look.focus {
                        t.focus_width
                    } else {
                        t.input_border_width()
                    };
                    let color = if look.focus { p.focus } else { p.text };
                    crate::widgets::fields::draw_way(c, &part, width, color);
                }
            }
        }
    }
}
live_card!(MuscleMap);
