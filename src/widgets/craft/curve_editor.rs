use super::*;
use std::collections::VecDeque;

/// How a value goes from one [`CurveKey`] to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CurveShape {
    /// Starts and ends gently.
    #[default]
    Smooth,
    /// The same speed all the way.
    Straight,
    /// Starts gently.
    SlowStart,
    /// Ends gently.
    SlowEnd,
    /// Stays, and jumps at the next key.
    Hold,
    /// A curve of its own: the two handles as parts of the way, time and value each. Values can
    /// go beyond 0 and 1 for a swing.
    Own([f32; 4]),
}
impl CurveShape {
    /// The ones a person can choose, in this order.
    pub const ALL: [Self; 5] = [
        Self::Smooth,
        Self::Straight,
        Self::SlowStart,
        Self::SlowEnd,
        Self::Hold,
    ];
    fn handles(self) -> [f32; 4] {
        match self {
            Self::Smooth => [0.42, 0., 0.58, 1.],
            Self::Straight | Self::Hold => [1. / 3., 1. / 3., 2. / 3., 2. / 3.],
            Self::SlowStart => [0.5, 0., 0.9, 0.7],
            Self::SlowEnd => [0.1, 0.3, 0.5, 1.],
            Self::Own([a, b, c, d]) => {
                let good = |v: f32| if v.is_finite() { v } else { 0.5 };
                let time = |v: f32| good(v).clamp(0., 1.);
                let value = |v: f32| good(v).clamp(-2., 3.);
                [time(a), value(b), time(c), value(d)]
            }
        }
    }
    /// How far the value is on its way after `part` of the time.
    #[must_use]
    pub fn at(self, part: f32) -> f32 {
        let part = part.clamp(0., 1.);
        match self {
            Self::Hold => return f32::from(u8::from(part >= 1.)),
            Self::Straight => return part,
            _ => {}
        }
        let [ax, ay, bx, by] = self.handles();
        let bend = |a: f32, b: f32, k: f32| {
            let n = 1. - k;
            3. * n * n * k * a + 3. * n * k * k * b + k * k * k
        };
        // Time only goes forwards along the curve, so halves find the place.
        let (mut low, mut high) = (0., 1.);
        for _ in 0..22 {
            let k = (low + high) * 0.5;
            if bend(ax, bx, k) < part {
                low = k;
            } else {
                high = k;
            }
        }
        bend(ay, by, (low + high) * 0.5)
    }
}
/// A value at a moment of a [`CurveTrack`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveKey {
    /// When, in the unit of the editor, such as seconds.
    pub time: f32,
    /// How much.
    pub value: f32,
    /// How it goes on from here.
    pub shape: CurveShape,
}
impl CurveKey {
    /// A key with a gentle way to the next.
    #[must_use]
    pub const fn new(time: f32, value: f32) -> Self {
        Self {
            time,
            value,
            shape: CurveShape::Smooth,
        }
    }
    /// Another way to the next key.
    #[must_use]
    pub const fn with_shape(mut self, shape: CurveShape) -> Self {
        self.shape = shape;
        self
    }
}
/// One value that changes over time, such as how far left something is.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveTrack {
    name: String,
    keys: Vec<CurveKey>,
    least: f32,
    most: f32,
    color: Option<usize>,
}
impl CurveTrack {
    /// A value from 0 to 1 with these keys. Keys beyond that make room for themselves.
    #[must_use]
    pub fn new(name: impl Into<String>, keys: impl IntoIterator<Item = CurveKey>) -> Self {
        let mut track = Self {
            name: name.into(),
            keys: keys
                .into_iter()
                .filter(|k| k.time.is_finite() && k.value.is_finite())
                .collect(),
            least: 0.,
            most: 1.,
            color: None,
        };
        track.sort();
        for key in &track.keys {
            track.least = track.least.min(key.value);
            track.most = track.most.max(key.value);
        }
        track
    }
    /// Other ends of the value.
    #[must_use]
    pub fn with_range(mut self, least: f32, most: f32) -> Self {
        if least.is_finite() && most.is_finite() && most > least {
            (self.least, self.most) = (least, most);
        }
        self
    }
    /// A data color of the theme.
    #[must_use]
    pub fn with_color(mut self, color: usize) -> Self {
        self.color = Some(color);
        self
    }
    fn sort(&mut self) {
        self.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The keys from the first to the last.
    #[must_use]
    pub fn keys(&self) -> &[CurveKey] {
        &self.keys
    }
    /// The value at a moment. Before the first and after the last key it stays.
    #[must_use]
    pub fn sample(&self, time: f32) -> f32 {
        let Some(i) = self.keys.iter().rposition(|k| k.time <= time) else {
            return self.keys.first().map_or(self.least, |k| k.value);
        };
        let from = self.keys[i];
        let Some(to) = self.keys.get(i + 1) else {
            return from.value;
        };
        let part = (time - from.time) / (to.time - from.time).max(1e-6);
        from.value + (to.value - from.value) * from.shape.at(part)
    }
}

/// The words of a [`CurveEditor`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurveWords {
    /// The name of the whole.
    pub name: String,
    /// The tools: new key, remove key, back, again.
    pub tools: [String; 4],
    /// The shapes in the order of [`CurveShape::ALL`].
    pub shapes: [String; 5],
    /// A key: `{track}`, `{time}` and `{value}`.
    pub key: String,
    /// The two handles of the chosen key.
    pub handles: [String; 2],
    /// The line that is shown at the moment.
    pub position: String,
}
impl Default for CurveWords {
    fn default() -> Self {
        Self {
            name: "Movement".into(),
            tools: ["Add key", "Remove key", "Undo", "Redo"].map(Into::into),
            shapes: ["Smooth", "Straight", "Slow start", "Slow end", "Hold"].map(Into::into),
            key: "{track} at {time}: {value}".into(),
            handles: ["Handle after this key", "Handle before the next key"].map(Into::into),
            position: "Position".into(),
        }
    }
}

const ADD: usize = 0;
const REMOVE: usize = 1;
const UNDO: usize = 2;
const REDO: usize = 3;
/// What was before a hand came, which key was chosen, where the hand came down, the key it
/// holds, and whether it has moved.
type Pull = (Vec<CurveTrack>, Option<usize>, Point, CurveKey, bool);

const POSITION: usize = 5;
const HANDLE: usize = 6;
const TRACK: usize = 20;
const SHAPE: usize = 60;
const KEY: usize = 1000;

const SHAPES: [Glyph; 5] = [
    Glyph::Lines("M4 19C13 19 11 5 20 5"),
    Glyph::Lines("M4 19L20 5"),
    Glyph::Lines("M4 19C14 19 19 14 20 5"),
    Glyph::Lines("M4 19C5 10 10 5 20 5"),
    Glyph::Lines("M4 19H18V5H20"),
];
const KEY_SIGN: Glyph = Glyph::Lines("M10 6L16 12L10 18L4 12ZM19 3V9M16 6H22");

/// Values that change over time as curves: keys to pull, handles that bend the way between them,
/// ready shapes, and a line at the moment that is shown.
///
/// [`sample`](Self::sample) gives the value for any moment, so that the same curve moves whatever
/// your app draws.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut curves = CurveEditor::new(4., [CurveTrack::new(
///     "Height",
///     [CurveKey::new(0., 0.), CurveKey::new(4., 1.).with_shape(CurveShape::Hold)],
/// )]);
/// assert!((curves.sample(0, 2.) - 0.5).abs() < 0.001);
/// curves.add_key(0, 1.);
/// assert_eq!(curves.tracks()[0].keys().len(), 3);
/// ```
pub struct CurveEditor {
    id: WidgetId,
    tracks: Vec<CurveTrack>,
    steps: Steps<Vec<CurveTrack>>,
    words: CurveWords,
    length: f32,
    unit: String,
    high: f32,
    grid: f32,
    position: f32,
    active: usize,
    chosen: Option<usize>,
    controls: Controls,
    tools: Tools,
    pull: Option<Pull>,
    changes: VecDeque<Option<f32>>,
    field: Rect,
}
impl CurveEditor {
    /// An editor for a time from 0 to `length`.
    #[must_use]
    pub fn new(length: f32, tracks: impl IntoIterator<Item = CurveTrack>) -> Self {
        Self {
            id: WidgetId::next(),
            tracks: tracks.into_iter().collect(),
            steps: Steps::new(),
            words: CurveWords::default(),
            length: if length.is_finite() {
                length.max(0.01)
            } else {
                1.
            },
            unit: " s".into(),
            high: 220.,
            grid: 0.,
            position: 0.,
            active: 0,
            chosen: None,
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            changes: VecDeque::new(),
            field: Rect::ZERO,
        }
    }
    /// How high the field with the curves is, 220 when nothing is said.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = height.max(60.);
        self
    }
    /// What keys catch on, in the unit of time. They lie anywhere when nothing is said.
    #[must_use]
    pub fn with_grid(mut self, step: f32) -> Self {
        self.grid = if step.is_finite() { step.max(0.) } else { 0. };
        self
    }
    /// What stands behind a time, " s" when nothing is said.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: CurveWords) -> Self {
        self.words = words;
        self
    }
    /// The curves as they are.
    #[must_use]
    pub fn tracks(&self) -> &[CurveTrack] {
        &self.tracks
    }
    /// Other curves. There is nothing to take back then.
    pub fn set_tracks(&mut self, tracks: impl IntoIterator<Item = CurveTrack>) {
        self.tracks = tracks.into_iter().collect();
        self.steps.clear();
        (self.chosen, self.pull, self.active) = (None, None, 0);
    }
    /// The value of a curve at a moment.
    #[must_use]
    pub fn sample(&self, track: usize, time: f32) -> f32 {
        self.tracks.get(track).map_or(0., |t| t.sample(time))
    }
    /// The moment that is shown.
    #[must_use]
    pub fn position(&self) -> f32 {
        self.position
    }
    /// Shows another moment, as while it plays.
    pub fn set_position(&mut self, time: f32) {
        if time.is_finite() {
            self.position = time.clamp(0., self.length);
        }
    }
    /// Which curve is edited.
    #[must_use]
    pub fn active(&self) -> usize {
        self.active
    }
    /// Edits another curve.
    pub fn choose_track(&mut self, track: usize) {
        self.active = track.min(self.tracks.len().saturating_sub(1));
        self.chosen = None;
    }
    /// Chooses a key of the curve that is edited, or none.
    pub fn choose_key(&mut self, key: Option<usize>) {
        let count = self.tracks.get(self.active).map_or(0, |t| t.keys.len());
        self.chosen = key.filter(|k| *k < count);
    }
    /// The next thing a person did: `Some` with the moment they went to, or `None` after a change
    /// of a curve.
    pub fn take_change(&mut self) -> Option<Option<f32>> {
        self.changes.pop_front()
    }
    step_methods!(tracks);

    fn restored(&mut self) {
        self.pull = None;
        self.choose_key(self.chosen);
        self.told();
    }
    fn told(&mut self) {
        if self.changes.back() != Some(&None) {
            self.changes.push_back(None);
        }
    }
    fn edited(&mut self, before: Vec<CurveTrack>) {
        if self.steps.keep(before, &self.tracks) {
            self.told();
        }
    }
    /// Puts a key on a curve at a moment. The curve looks the same around it.
    pub fn add_key(&mut self, track: usize, time: f32) {
        let before = self.tracks.clone();
        let time = time.clamp(0., self.length);
        let Some(one) = self.tracks.get_mut(track).filter(|_| time.is_finite()) else {
            return;
        };
        let near = one.keys.iter().position(|k| (k.time - time).abs() < 1e-3);
        let i = near.unwrap_or_else(|| {
            let value = one.sample(time);
            let i = one.keys.partition_point(|k| k.time < time);
            let shape = i
                .checked_sub(1)
                .map_or(CurveShape::Smooth, |b| one.keys[b].shape);
            let shape = match shape {
                CurveShape::Own(_) => CurveShape::Smooth,
                other => other,
            };
            one.keys.insert(i, CurveKey { time, value, shape });
            i
        });
        (self.active, self.chosen) = (track, Some(i));
        self.edited(before);
    }
    /// Removes the chosen key.
    pub fn remove_key(&mut self) -> bool {
        let before = self.tracks.clone();
        let Some(i) = self.chosen.take() else {
            return false;
        };
        if let Some(track) = self.tracks.get_mut(self.active) {
            track.keys.remove(i);
        }
        self.controls.set_focus(None);
        self.edited(before);
        true
    }
    fn at(&self, track: &CurveTrack, time: f32, value: f32) -> Point {
        let r = self.field;
        let part = (value - track.least) / (track.most - track.least);
        Point::new(
            r.x + time / self.length * r.width,
            r.bottom() - part * r.height,
        )
    }
    fn caught(&self, time: f32) -> f32 {
        let time = if self.grid > 0. {
            (time / self.grid).round() * self.grid
        } else {
            (time * 100.).round() / 100.
        };
        time.clamp(0., self.length)
    }
    /// A key goes to another place, but not past its neighbors.
    fn put(&mut self, i: usize, time: f32, value: f32) {
        let time = self.caught(time);
        let length = self.length;
        let Some(track) = self.tracks.get_mut(self.active) else {
            return;
        };
        let gap = length * 0.002;
        let low = i.checked_sub(1).map_or(0., |b| track.keys[b].time + gap);
        let high = track.keys.get(i + 1).map_or(length, |k| k.time - gap);
        let value = value.clamp(track.least, track.most);
        if let Some(key) = track.keys.get_mut(i) {
            key.time = time.clamp(low, high.max(low));
            key.value = value;
        }
    }
    /// The two handles of the way that begins at the chosen key.
    fn bend(&self) -> Option<[Point; 4]> {
        let track = self.tracks.get(self.active)?;
        let i = self.chosen?;
        let (from, to) = (track.keys.get(i)?, track.keys.get(i + 1)?);
        if from.shape == CurveShape::Hold {
            return None;
        }
        let [ax, ay, bx, by] = from.shape.handles();
        let on = |x: f32, y: f32| {
            let time = from.time + (to.time - from.time) * x;
            self.at(track, time, from.value + (to.value - from.value) * y)
        };
        Some([on(0., 0.), on(ax, ay), on(bx, by), on(1., 1.)])
    }
    fn pull_handle(&mut self, n: usize, at: Point) {
        let (r, length, active) = (self.field, self.length, self.active);
        let (Some(i), Some(track)) = (self.chosen, self.tracks.get_mut(active)) else {
            return;
        };
        let Some(to) = track.keys.get(i + 1).copied() else {
            return;
        };
        let span = track.most - track.least;
        let least = track.least;
        let Some(from) = track.keys.get_mut(i) else {
            return;
        };
        let time = (at.x - r.x) / r.width.max(1.) * length;
        let value = least + (r.bottom() - at.y) / r.height.max(1.) * span;
        let x = (time - from.time) / (to.time - from.time).max(1e-6);
        let rise = to.value - from.value;
        // Between two equal values there is no part of the way to say. The bend stays flat.
        let y = if rise.abs() < span * 0.002 {
            n as f32
        } else {
            (value - from.value) / rise
        };
        let mut handles = from.shape.handles();
        handles[n * 2] = x.clamp(0., 1.);
        handles[n * 2 + 1] = y.clamp(-2., 3.);
        from.shape = CurveShape::Own(handles);
    }
    fn seek(&mut self, time: f32) {
        let time = time.clamp(0., self.length);
        if time != self.position {
            self.position = time;
            self.changes.retain(Option::is_none);
            self.changes.push_back(Some(time));
        }
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let before = || self.tracks.clone();
        match act {
            Act::Press(ADD) => {
                let (track, time) = (self.active, self.caught(self.position));
                self.add_key(track, time);
                self.controls.set_focus(self.chosen.map(|i| KEY + i));
            }
            Act::Press(REMOVE) => {
                self.remove_key();
            }
            Act::Press(UNDO) => {
                self.undo();
            }
            Act::Press(REDO) => {
                self.redo();
            }
            Act::Press(key) if (TRACK..SHAPE).contains(&key) => self.choose_track(key - TRACK),
            Act::Press(key) if (SHAPE..KEY).contains(&key) => {
                let before = before();
                let shape = CurveShape::ALL.get(key - SHAPE).copied();
                let track = self.tracks.get_mut(self.active);
                let own = track.and_then(|t| t.keys.get_mut(self.chosen?));
                if let (Some(shape), Some(own)) = (shape, own) {
                    own.shape = shape;
                }
                self.edited(before);
            }
            Act::Drag(POSITION, at) => {
                let time = (at.x - self.field.x) / self.field.width.max(1.) * self.length;
                self.seek(time);
            }
            Act::Step(POSITION, by) => self.seek(self.position + by as f32 * self.step()),
            Act::End(POSITION, last) => self.seek(if last { self.length } else { 0. }),
            Act::Set(POSITION, v) => self.seek(v as f32),
            Act::Drag(key, at) => {
                if self.pull.is_none() {
                    let was = self.chosen;
                    if key >= KEY {
                        self.chosen = Some(key - KEY);
                    }
                    let track = self.tracks.get(self.active);
                    let own = track.and_then(|t| t.keys.get(self.chosen?).copied());
                    let Some(own) = own else { return };
                    self.pull = Some((before(), was, at, own, false));
                    return;
                }
                let Some((_, _, from, own, moved)) = &mut self.pull else {
                    return;
                };
                let (dx, dy) = (at.x - from.x, at.y - from.y);
                *moved |= dx.hypot(dy) >= 3.;
                if !*moved {
                    return;
                }
                let own = *own;
                if key < KEY {
                    self.pull_handle(key - HANDLE, at);
                    return;
                }
                let r = self.field;
                let span = self.tracks[self.active].most - self.tracks[self.active].least;
                let time = own.time + dx / r.width.max(1.) * self.length;
                let value = own.value - dy / r.height.max(1.) * span;
                self.put(key - KEY, time, value);
            }
            Act::Drop(_) => {
                if let Some((before, ..)) = self.pull.take() {
                    self.edited(before);
                }
            }
            Act::Undo(_) => {
                if let Some((before, was, ..)) = self.pull.take() {
                    (self.tracks, self.chosen) = (before, was);
                }
            }
            Act::Step(key, by) if key >= KEY => self.nudge(key - KEY, 0., by as f32),
            Act::Set(key, v) if key >= KEY => {
                let before = before();
                let time = self.tracks[self.active].keys.get(key - KEY).map(|k| k.time);
                if let Some(time) = time {
                    self.put(key - KEY, time, v as f32);
                }
                self.edited(before);
            }
            Act::Step(key, by) => self.nudge_handle(key - HANDLE, by as f32 * 4., 0.),
            _ => {}
        }
    }
    fn step(&self) -> f32 {
        if self.grid > 0. {
            self.grid
        } else {
            self.length / 100.
        }
    }
    fn nudge(&mut self, i: usize, dx: f32, up: f32) {
        let before = self.tracks.clone();
        let step = self.step();
        let Some(track) = self.tracks.get(self.active) else {
            return;
        };
        let Some(key) = track.keys.get(i).copied() else {
            return;
        };
        let span = track.most - track.least;
        self.chosen = Some(i);
        self.put(i, key.time + dx * step, key.value + up * span * 0.02);
        self.edited(before);
    }
    fn nudge_handle(&mut self, n: usize, dx: f32, dy: f32) {
        let before = self.tracks.clone();
        if let Some(bend) = self.bend() {
            let o = bend[n + 1];
            self.pull_handle(n, Point::new(o.x + dx, o.y + dy));
        }
        self.edited(before);
    }
    fn time_said(&self, time: f32) -> String {
        format!("{:.2}{}", time, self.unit)
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words.tools;
        let icon = Glyph::Icon;
        let mut all = vec![
            Tool::new(ADD, KEY_SIGN, &w[0], !self.tracks.is_empty()),
            Tool::new(REMOVE, icon(IconName::Trash), &w[1], self.chosen.is_some()),
            Tool::new(UNDO, icon(IconName::Undo), &w[2], self.can_undo()).apart(),
            Tool::new(REDO, icon(IconName::Redo), &w[3], self.can_redo()),
        ];
        let track = self.tracks.get(self.active);
        let own = track.and_then(|t| Some((self.chosen?, t.keys.len())));
        let on = own.is_some_and(|(i, count)| i + 1 < count);
        let shape = track
            .and_then(|t| t.keys.get(self.chosen?))
            .map(|k| k.shape);
        for (i, sign) in SHAPES.into_iter().enumerate() {
            let one = Tool::new(SHAPE + i, sign, &self.words.shapes[i], on);
            let one = one.on(on && shape == Some(CurveShape::ALL[i]));
            all.push(if i == 0 { one.apart() } else { one });
        }
        all
    }
    /// The names of the curves, in as many lines as they need.
    fn chips(&self, wide: f32, ctx: &UiContext<'_>) -> Vec<Rect> {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        if self.tracks.len() < 2 {
            return Vec::new();
        }
        let (gap, high) = (if ctx.compact { s.touch_gap } else { s.s1 }, target(ctx));
        let (mut x, mut y) = (0., 0.);
        let mut all = Vec::new();
        for track in &self.tracks {
            let words = font::measure_text(&track.name, t.type_scale.label, FontWeight::Medium);
            let w = (words.width.ceil() + s.s3 * 2. + s.s4).clamp(high, wide);
            if x > 0. && x + w > wide {
                (x, y) = (0., y + high + gap);
            }
            all.push(Rect::new(x, y, w, high));
            x += w + gap;
        }
        all
    }
    fn paint_curves(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.field;
        let size = t.type_scale.label;
        for i in 0..=4 {
            let y = (r.y + r.height * i as f32 / 4.).round();
            let ink = if i == 0 || i == 4 {
                p.border
            } else {
                p.border_subtle
            };
            c.fill_rect(Rect::new(r.x, y, r.width, 1.), ink);
        }
        let step = mark_step(
            f64::from(s.s8 * 1.75 / r.width.max(1.) * self.length),
            &[0.1, 0.2, 0.5, 1., 2., 5., 10., 20., 30., 60.],
        ) as f32;
        for n in 0..=(self.length / step + 1e-3) as i32 {
            let time = n as f32 * step;
            let x = (r.x + time / self.length * r.width).round();
            c.fill_rect(Rect::new(x, r.y, 1., r.height), p.border_subtle);
            let words = format!("{}{}", (time * 100.).round() / 100., self.unit);
            let wide = font::measure_text(&words, size, FontWeight::Regular)
                .width
                .ceil()
                + 1.;
            let x = (x - wide * 0.5).clamp(r.x - s.s1_5, r.right() + s.s1_5 - wide);
            let at = Rect::new(x, r.bottom() + s.s2, wide, font::line_height(size));
            line_label(c, at, &words, size, FontWeight::Regular, p.muted, true);
        }
        let order = (0..self.tracks.len()).filter(|i| *i != self.active);
        for i in order.chain([self.active]) {
            let Some(track) = self.tracks.get(i) else {
                continue;
            };
            let on = i == self.active;
            let color = data_color(t, track.color.unwrap_or(i));
            let mut line = Vec::new();
            let mut x = 0.;
            while x <= r.width {
                let time = x / r.width.max(1.) * self.length;
                line.push(self.at(track, time, track.sample(time)));
                x += 2.;
            }
            // Steps of a held value stand upright.
            let mut sharp: Vec<Point> = Vec::with_capacity(line.len() + 8);
            for point in line {
                if let Some(last) = sharp.last().copied() {
                    if (point.y - last.y).abs() > s.s6 {
                        sharp.push(Point::new(point.x, last.y));
                    }
                }
                sharp.push(point);
            }
            let ink = if on {
                color
            } else {
                color.mix(p.surface, 0.55)
            };
            if on {
                let mut area = sharp.clone();
                area.extend([
                    Point::new(r.right(), r.bottom()),
                    Point::new(r.x, r.bottom()),
                ]);
                c.fill_polygon(&area, color.with_alpha(0.1));
            }
            trace(c, &sharp, if on { 2.25 } else { 1.5 }, ink);
        }
    }
    fn paint_keys(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let Some(track) = self.tracks.get(self.active) else {
            return;
        };
        let color = data_color(t, track.color.unwrap_or(self.active));
        if let Some([from, a, b, to]) = self.bend() {
            for (n, (root, at)) in [(from, a), (to, b)].into_iter().enumerate() {
                let look = self.controls.look(self.id, HANDLE + n, ctx);
                c.draw_line(root, at, 1.25, p.muted);
                let side = s.s2 + s.s0_5;
                let dot = around(at, side);
                let round = CornerRadii::all(side * 0.5);
                let fill = plate(look, p.surface_raised, t);
                c.fill_rounded_rect(dot, round, fill);
                c.stroke_rounded_rect(dot, round, 1.5, p.text);
                ring(c, dot, round, look, t);
            }
        }
        for (i, key) in track.keys.iter().enumerate() {
            let o = self.at(track, key.time, key.value);
            let on = self.chosen == Some(i);
            let look = self.controls.look(self.id, KEY + i, ctx);
            let far = if on || look.hover { s.s2 } else { s.s1_5 };
            let shape = |far: f32| {
                [
                    Point::new(o.x, o.y - far),
                    Point::new(o.x + far, o.y),
                    Point::new(o.x, o.y + far),
                    Point::new(o.x - far, o.y),
                ]
            };
            c.fill_polygon(&shape(far + 2.), p.surface);
            c.fill_polygon(&shape(far), if on { p.text } else { color });
            if on {
                c.fill_polygon(&shape(far * 0.45), p.bg);
            }
            ring(c, around(o, s.s5), CornerRadii::all(s.s1), look, t);
            if on {
                let words = format!("{}", (key.value * 100.).round() / 100.);
                let size = t.type_scale.label;
                let wide = font::measure_text(&words, size, FontWeight::SemiBold)
                    .width
                    .ceil();
                let high = font::line_height(size);
                let above = o.y - self.field.y > high + s.s4;
                let y = if above { o.y - s.s3 - high } else { o.y + s.s3 };
                let at = kept(
                    Rect::new(o.x - wide * 0.5 - s.s1_5, y, wide + s.s3, high),
                    self.field,
                );
                c.fill_rounded_rect(at, CornerRadii::all(t.radii.xs), p.text);
                line_label(c, at, &words, size, FontWeight::SemiBold, p.bg, true);
            }
        }
    }
}
impl Widget for CurveEditor {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 28.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        let chips = self
            .chips(wide, ctx)
            .last()
            .map_or(0., |r| r.bottom() + s.s2);
        let below = target(ctx).max(s.s8);
        c.constrain(Size::new(
            wide,
            tools + s.s2 + chips + s.s3 + self.high + below,
        ))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let list = self.tool_list();
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let mut top = tools.bottom() + s.s2;
        self.controls.next_row();
        for (i, at) in self.chips(r.width, ctx).into_iter().enumerate() {
            let at = Rect::new(r.x + at.x, top + at.y, at.width, at.height);
            let name = self.tracks[i].name.as_str();
            self.controls
                .add(TRACK + i, at, name, Deed::Pick(i == self.active), true);
        }
        if let Some(last) = self.chips(r.width, ctx).last() {
            top += last.bottom() + s.s2;
        }
        let below = target(ctx).max(s.s8);
        let field = Rect::new(
            r.x + s.s3,
            top + s.s3,
            r.width - s.s6,
            r.bottom() - below - top - s.s3,
        );
        self.field = Rect::new(field.x, field.y, field.width.max(1.), field.height.max(1.));
        let least = target(ctx);
        if let Some(bend) = self.bend() {
            for n in 0..2 {
                let at = kept(around(bend[n + 1], least), r);
                let name = self.words.handles[n].as_str();
                let deed = Deed::Turn([0., -1., 1., 0.1], String::new());
                self.controls.add(HANDLE + n, at, name, deed, true);
                self.controls.exact(around(bend[n + 1], s.s4));
                self.controls.grip(at);
            }
        }
        self.controls.next_row();
        if let Some(track) = self.tracks.get(self.active) {
            for (i, key) in track.keys.iter().enumerate() {
                let o = self.at(track, key.time, key.value);
                let at = kept(around(o, least), r);
                let value = format!("{:.2}", key.value);
                let name = self.words.key.replace("{track}", &track.name);
                let name = name.replace("{time}", &self.time_said(key.time));
                let name = name.replace("{value}", &value);
                let now = [
                    key.value,
                    track.least,
                    track.most,
                    (track.most - track.least) * 0.02,
                ];
                self.controls.add(
                    KEY + i,
                    at,
                    name,
                    Deed::Turn(now.map(f64::from), value),
                    true,
                );
                self.controls.exact(around(o, s.s5));
                self.controls.among(self.chosen == Some(i));
                self.controls.grip(at);
            }
        }
        let bar = Rect::new(self.field.x, r.bottom() - below, self.field.width, below);
        let now = [self.position, 0., self.length, self.step()].map(f64::from);
        let deed = Deed::Turn(now, self.time_said(self.position));
        self.controls
            .add(POSITION, bar, self.words.position.as_str(), deed, true);
        self.controls.grip(bar);
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        let size = t.type_scale.label;
        for (i, track) in self.tracks.iter().enumerate() {
            if !self.controls.has(TRACK + i) {
                continue;
            }
            let r = self.controls.rect(TRACK + i);
            let look = self.controls.look(self.id, TRACK + i, ctx);
            let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
            let on = i == self.active;
            let fill = if on {
                p.selected
            } else {
                plate(look, p.surface, t)
            };
            c.fill_rounded_rect(r, round, fill);
            let edge = if on { p.border_strong } else { p.border };
            c.stroke_rounded_rect(r, round, t.border_width(), edge);
            ring(c, r, round, look, t);
            let o = Point::new(r.x + s.s3 + s.s1, r.center().y);
            c.fill_circle(o, s.s1, data_color(t, track.color.unwrap_or(i)));
            let at = Rect::new(o.x + s.s2 + s.s0_5, r.y, r.right() - o.x - s.s4, r.height);
            let ink = if on { p.text } else { p.muted };
            line_label(c, at, &track.name, size, FontWeight::Medium, ink, false);
        }
        let ground = self.field.inflate(s.s3);
        let ground = Rect::new(ground.x, ground.y, ground.width, ground.height - s.s2);
        well(c, ground, t);
        c.push_clip(Rect::new(
            ground.x,
            ground.y,
            ground.width,
            ground.height + s.s8 * 2.,
        ));
        self.paint_curves(c, ctx);
        c.pop_clip();
        let x = self.field.x + self.position / self.length * self.field.width;
        let look = self.controls.look(self.id, POSITION, ctx);
        c.fill_rect(
            Rect::new(x - 0.75, ground.y, 1.5, ground.height + s.s1),
            p.text,
        );
        for (i, track) in self.tracks.iter().enumerate() {
            let o = self.at(track, self.position, track.sample(self.position));
            let color = data_color(t, track.color.unwrap_or(i));
            c.fill_circle(o, s.s1 + 1.5, p.surface);
            c.fill_circle(o, s.s1, color);
        }
        let y = ground.bottom() + s.s1;
        let head = [
            Point::new(x, y - s.s1),
            Point::new(x + s.s1_5, y + s.s1),
            Point::new(x - s.s1_5, y + s.s1),
        ];
        c.fill_polygon(&head, p.text);
        let bar = self.controls.rect(POSITION);
        ring(c, bar, CornerRadii::all(t.radii.xs), look, t);
        self.paint_keys(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        match *e {
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if let Some(back) = undo_key(e) {
                    let done = if back { self.undo() } else { self.redo() };
                    return if done { DONE } else { EventResponse::IGNORED };
                }
                if modifiers.primary() || modifiers.ctrl || modifiers.meta {
                    return EventResponse::IGNORED;
                }
                if matches!(key, Key::Delete | Key::Backspace) && self.remove_key() {
                    return DONE;
                }
                let on = self.controls.focused();
                if let Some(i) = on.and_then(|k| k.checked_sub(KEY)) {
                    if matches!(key, Key::Enter | Key::Character(' ')) {
                        self.choose_key(Some(i));
                        return DONE;
                    }
                    if let Some((dx, dy)) = arrow(key) {
                        let count = self.tracks.get(self.active).map_or(0, |t| t.keys.len());
                        if modifiers.shift || dy != 0. {
                            self.nudge(i, dx as f32, -dy as f32);
                        } else if let Some(to) = i.checked_add_signed(dx as isize) {
                            if to < count {
                                self.chosen = Some(to);
                                self.controls.set_focus(Some(KEY + to));
                            }
                        }
                        return DONE;
                    }
                }
                if let Some(n) = on.filter(|k| (HANDLE..HANDLE + 2).contains(k)) {
                    if let Some((dx, dy)) = arrow(key) {
                        self.nudge_handle(n - HANDLE, dx as f32 * 4., dy as f32 * 4.);
                        return DONE;
                    }
                }
            }
            // A double press on the free field puts a key on the curve there.
            Event::MultiClick { pos, count: 2, .. }
                if self.field.contains_half_open(pos) && self.controls.at(pos).is_none() =>
            {
                let time = (pos.x - self.field.x) / self.field.width.max(1.) * self.length;
                self.add_key(self.active, self.caught(time));
                return DONE;
            }
            _ => {}
        }
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}
