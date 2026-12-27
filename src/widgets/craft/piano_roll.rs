use super::*;
use crate::input::CursorIcon;
use std::collections::{BTreeSet, VecDeque};

/// A note of a [`PianoRoll`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollNote {
    /// The key, counted as MIDI does: 60 is the C in the middle.
    pub pitch: u8,
    /// Where it begins, in beats.
    pub start: f64,
    /// How long it lasts, in beats.
    pub length: f64,
    /// How hard it is struck, from 0 to 1.
    pub strength: f32,
}
impl RollNote {
    /// A note struck with a medium hand.
    #[must_use]
    pub const fn new(pitch: u8, start: f64, length: f64) -> Self {
        Self {
            pitch,
            start,
            length,
            strength: 0.75,
        }
    }
    /// How hard it is struck, from 0 to 1.
    #[must_use]
    pub const fn with_strength(mut self, strength: f32) -> Self {
        self.strength = strength;
        self
    }
    /// Where it ends, in beats.
    #[must_use]
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
    fn sane(mut self) -> Self {
        let good = |v: f64, or: f64| if v.is_finite() { v.max(0.) } else { or };
        self.pitch = self.pitch.min(127);
        (self.start, self.length) = (good(self.start, 0.), good(self.length, 1.).max(0.01));
        self.strength = if self.strength.is_finite() {
            self.strength.clamp(0., 1.)
        } else {
            0.75
        };
        self
    }
}
/// What a person did on a [`PianoRoll`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RollChange {
    /// Wrote, moved or removed notes, or went a step back or forth.
    Edited,
    /// Wants to hear a key: which one and how hard.
    Heard(u8, f32),
    /// Went to another beat.
    Sought(f64),
    /// Pressed play or pause.
    Playing(bool),
}
/// The words of a [`PianoRoll`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollWords {
    /// The name of the whole.
    pub name: String,
    /// The tools: play, pause, new note, remove, back, again, octave down, octave up, away,
    /// closer.
    pub tools: [String; 10],
    /// The twelve keys of an octave, from C.
    pub keys: [String; 12],
    /// Where a note lies: `{key}` and `{beat}`.
    pub note: String,
    /// The right end of the chosen note.
    pub end: String,
    /// The line that is heard at the moment.
    pub position: String,
    /// How hard the chosen notes are struck.
    pub strength: String,
    /// The bar that moves the view.
    pub more: String,
}
impl Default for RollWords {
    fn default() -> Self {
        Self {
            name: "Notes".into(),
            tools: [
                "Play",
                "Pause",
                "Add note",
                "Remove note",
                "Undo",
                "Redo",
                "Lower keys",
                "Higher keys",
                "Zoom out",
                "Zoom in",
            ]
            .map(Into::into),
            keys: [
                "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
            ]
            .map(Into::into),
            note: "{key}, beat {beat}".into(),
            end: "End of the note".into(),
            position: "Position".into(),
            strength: "Strength".into(),
            more: "Part that is shown".into(),
        }
    }
}

type Notes = Vec<(u32, RollNote)>;
#[derive(Clone, Debug)]
struct Pull {
    from: Point,
    end: bool,
    moved: bool,
    before: Notes,
    chosen: BTreeSet<u32>,
    /// What the hand has: a note that was there, or one it just wrote.
    id: u32,
}

const PLAY: usize = 0;
const ADD: usize = 1;
const REMOVE: usize = 2;
const UNDO: usize = 3;
const REDO: usize = 4;
const LOWER: usize = 5;
const HIGHER: usize = 6;
const AWAY: usize = 7;
const CLOSER: usize = 8;
const POSITION: usize = 10;
const END: usize = 11;
const STRENGTH: usize = 12;
const MORE: usize = 13;
const KEY: usize = 100;
const NOTE: usize = 1000;
const DARK: [bool; 12] = [
    false, true, false, true, false, false, true, false, true, false, true, false,
];

/// Notes on a grid of keys and time, as in a music program: write them with a tap, pull them to
/// another key or beat, make them longer, and set how hard each is struck.
///
/// It makes no sound. While it plays, [`take_started`](Self::take_started) hands over the notes
/// that begin, and [`RollChange::Heard`] the keys a person tries. A thousand notes are as smooth
/// as ten.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut roll = PianoRoll::new([RollNote::new(60, 0., 1.), RollNote::new(64, 1., 1.)])
///     .with_length(8.)
///     .with_tempo(96.);
/// roll.choose_all();
/// roll.move_chosen(1., 12);
/// assert_eq!(roll.notes().next().map(|n| (n.pitch, n.start)), Some((72, 1.)));
/// assert!(roll.undo());
/// ```
pub struct PianoRoll {
    id: WidgetId,
    notes: Notes,
    steps: Steps<Notes>,
    words: RollWords,
    chosen: BTreeSet<u32>,
    next: u32,
    length: f64,
    bar: f64,
    grid: f64,
    tempo: f64,
    rows: u8,
    /// The lowest key in view.
    low: u8,
    scale: Option<(u8, Vec<u8>)>,
    color: usize,
    /// How long the next note is, as the last one that was made longer or shorter.
    last: f64,
    position: f64,
    playing: bool,
    started: Vec<RollNote>,
    view: Glide,
    controls: Controls,
    tools: Tools,
    pull: Option<Pull>,
    /// What was before the strengths were painted.
    painted: Option<Notes>,
    carry: Option<(f64, f32)>,
    changes: VecDeque<RollChange>,
    ruler: Rect,
    lane: Rect,
    force: Rect,
    strip: Rect,
    /// The notes in view, by their place in `notes`.
    seen: Vec<(usize, Rect)>,
}
impl PianoRoll {
    /// A roll with these notes.
    #[must_use]
    pub fn new(notes: impl IntoIterator<Item = RollNote>) -> Self {
        let mut roll = Self {
            id: WidgetId::next(),
            notes: Vec::new(),
            steps: Steps::new(),
            words: RollWords::default(),
            chosen: BTreeSet::new(),
            next: 0,
            length: 16.,
            bar: 4.,
            grid: 0.25,
            tempo: 120.,
            rows: 16,
            low: 55,
            scale: None,
            color: 0,
            last: 1.,
            position: 0.,
            playing: false,
            started: Vec::new(),
            view: Glide::new(400.),
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            painted: None,
            carry: None,
            changes: VecDeque::new(),
            ruler: Rect::ZERO,
            lane: Rect::ZERO,
            force: Rect::ZERO,
            strip: Rect::ZERO,
            seen: Vec::new(),
        };
        roll.set_notes(notes);
        roll
    }
    /// How many beats the piece has at least. It grows with its notes.
    #[must_use]
    pub fn with_length(mut self, beats: f64) -> Self {
        if beats.is_finite() && beats > 0. {
            self.length = beats;
        }
        self
    }
    /// How many beats make a bar, 4 when nothing is said.
    #[must_use]
    pub fn with_bar(mut self, beats: u32) -> Self {
        self.bar = f64::from(beats.max(1));
        self
    }
    /// What notes catch on, in beats: 0.25 is a sixteenth and what is used when nothing is said.
    /// 0 lets them lie anywhere.
    #[must_use]
    pub fn with_grid(mut self, beats: f64) -> Self {
        self.set_grid(beats);
        self
    }
    /// Beats in a minute, 120 when nothing is said.
    #[must_use]
    pub fn with_tempo(mut self, beats: f64) -> Self {
        self.set_tempo(beats);
        self
    }
    /// How many keys are in view, 16 when nothing is said.
    #[must_use]
    pub fn with_rows(mut self, rows: u8) -> Self {
        self.rows = rows.clamp(5, 88);
        self.look_at_notes();
        self
    }
    /// Marks the keys of a scale: its first key and the steps from there, such as
    /// `[0, 2, 4, 5, 7, 9, 11]` for major.
    #[must_use]
    pub fn with_scale(mut self, root: u8, steps: impl IntoIterator<Item = u8>) -> Self {
        self.scale = Some((root % 12, steps.into_iter().map(|s| s % 12).collect()));
        self
    }
    /// The data color of the notes.
    #[must_use]
    pub fn with_color(mut self, color: usize) -> Self {
        self.color = color;
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: RollWords) -> Self {
        self.words = words;
        self
    }
    /// What notes catch on from now on, in beats.
    pub fn set_grid(&mut self, beats: f64) {
        self.grid = if beats.is_finite() { beats.max(0.) } else { 0. };
    }
    /// Another tempo, in beats a minute.
    pub fn set_tempo(&mut self, beats: f64) {
        if beats.is_finite() && beats > 0. {
            self.tempo = beats;
        }
    }
    /// The notes in the order they were written.
    pub fn notes(&self) -> impl Iterator<Item = &RollNote> {
        self.notes.iter().map(|n| &n.1)
    }
    /// Other notes, as of another piece. There is nothing to take back then.
    pub fn set_notes(&mut self, notes: impl IntoIterator<Item = RollNote>) {
        self.notes.clear();
        for note in notes {
            self.notes.push((self.next, note.sane()));
            self.next += 1;
        }
        self.steps.clear();
        self.chosen.clear();
        self.pull = None;
        self.look_at_notes();
    }
    fn look_at_notes(&mut self) {
        let keys = || self.notes().map(|n| n.pitch);
        if let (Some(a), Some(b)) = (keys().min(), keys().max()) {
            let spare = i32::from(self.rows) - i32::from(b - a) - 1;
            let low = if spare >= 0 {
                i32::from(a) - (spare / 2)
            } else {
                i32::from(a)
            };
            self.low = low.clamp(0, 128 - i32::from(self.rows)) as u8;
        }
    }
    /// How many beats the piece has.
    #[must_use]
    pub fn length(&self) -> f64 {
        let end = self.notes().map(RollNote::end).fold(self.length, f64::max);
        (end / self.bar).ceil() * self.bar
    }
    /// The beat that is heard.
    #[must_use]
    pub fn position(&self) -> f64 {
        self.position
    }
    /// Goes to a beat.
    pub fn set_position(&mut self, beat: f64) {
        if beat.is_finite() {
            self.position = beat.clamp(0., self.length());
        }
    }
    /// Whether it plays.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// Runs on its own with the tempo and begins again at the end.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }
    /// The notes that began since the last time.
    pub fn take_started(&mut self) -> Vec<RollNote> {
        std::mem::take(&mut self.started)
    }
    /// The next thing a person did.
    pub fn take_change(&mut self) -> Option<RollChange> {
        self.changes.pop_front()
    }
    /// The notes that are chosen.
    pub fn chosen(&self) -> impl Iterator<Item = &RollNote> {
        let own = |n: &&(u32, RollNote)| self.chosen.contains(&n.0);
        self.notes.iter().filter(own).map(|n| &n.1)
    }
    /// Chooses every note.
    pub fn choose_all(&mut self) {
        self.chosen = self.notes.iter().map(|n| n.0).collect();
    }
    step_methods!(notes);

    fn restored(&mut self) {
        let there: BTreeSet<u32> = self.notes.iter().map(|n| n.0).collect();
        self.chosen.retain(|id| there.contains(id));
        (self.pull, self.painted) = (None, None);
        self.changes.push_back(RollChange::Edited);
    }
    fn edited(&mut self, before: Notes) -> bool {
        let changed = self.steps.keep(before, &self.notes);
        if changed {
            self.changes.push_back(RollChange::Edited);
        }
        changed
    }
    /// Removes the chosen notes.
    pub fn remove_chosen(&mut self) -> bool {
        let before = self.notes.clone();
        let gone = std::mem::take(&mut self.chosen);
        self.notes.retain(|n| !gone.contains(&n.0));
        self.edited(before)
    }
    /// Moves the chosen notes by beats and keys. None goes over an edge, so that a chord stays
    /// what it is.
    pub fn move_chosen(&mut self, beats: f64, keys: i32) -> bool {
        let before = self.notes.clone();
        self.shift(&before, beats, keys);
        self.edited(before)
    }
    fn shift(&mut self, from: &Notes, beats: f64, keys: i32) {
        let own = || from.iter().filter(|n| self.chosen.contains(&n.0));
        let first = own().map(|n| n.1.start).fold(f64::INFINITY, f64::min);
        let (low, high) = own().fold((127, 0), |(a, b), n| {
            (a.min(i32::from(n.1.pitch)), b.max(i32::from(n.1.pitch)))
        });
        if low > high {
            return;
        }
        let beats = beats.max(-first);
        let keys = keys.clamp(-low, 127 - high);
        for (now, was) in self.notes.iter_mut().zip(from) {
            if self.chosen.contains(&was.0) {
                now.1.start = was.1.start + beats;
                now.1.pitch = (i32::from(was.1.pitch) + keys) as u8;
            }
        }
    }
    fn stretch(&mut self, from: &Notes, beats: f64) {
        let least = if self.grid > 0. { self.grid } else { 0.05 };
        for (now, was) in self.notes.iter_mut().zip(from) {
            if self.chosen.contains(&was.0) {
                now.1.length = (was.1.length + beats).max(least.min(was.1.length));
            }
        }
        let id = self.pull.as_ref().map(|p| p.id);
        let id = id.or(self.chosen.first().copied());
        if let Some(n) = self.notes.iter().find(|n| Some(n.0) == id) {
            self.last = n.1.length;
        }
    }
    fn write(&mut self, pitch: u8, start: f64) -> u32 {
        let (id, strength) = (self.next, 0.75);
        self.next += 1;
        let note = RollNote {
            pitch,
            start: start.max(0.),
            length: self.last,
            strength,
        };
        self.notes.push((id, note));
        self.chosen = BTreeSet::from([id]);
        self.changes.push_back(RollChange::Heard(pitch, strength));
        id
    }
    fn caught(&self, beats: f64) -> f64 {
        if self.grid > 0. {
            (beats / self.grid).round() * self.grid
        } else {
            beats
        }
    }
    fn seek(&mut self, to: f64) {
        let to = to.clamp(0., self.length());
        if to != self.position {
            self.position = to;
            self.changes.retain(|c| !matches!(c, RollChange::Sought(_)));
            self.changes.push_back(RollChange::Sought(to));
        }
    }
    fn row_height(ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if ctx.compact { s.s6 } else { s.s5 }
    }
    fn y_of(&self, pitch: u8) -> f32 {
        let high = self.lane.height / f32::from(self.rows);
        self.lane.bottom() - (f32::from(pitch) - f32::from(self.low) + 1.) * high
    }
    fn pitch_at(&self, y: f32) -> u8 {
        let high = self.lane.height / f32::from(self.rows);
        let up = ((self.lane.bottom() - y) / high).floor() as i32;
        (i32::from(self.low) + up.clamp(0, i32::from(self.rows) - 1)).clamp(0, 127) as u8
    }
    fn look(&mut self, low: i32) {
        self.low = low.clamp(0, 128 - i32::from(self.rows)) as u8;
    }
    fn hear(&mut self, id: u32) {
        if let Some(n) = self.notes.iter().find(|n| n.0 == id) {
            let heard = RollChange::Heard(n.1.pitch, n.1.strength);
            self.changes.push_back(heard);
        }
    }
    fn drag(&mut self, at: Point) {
        let Some(mut pull) = self.pull.take() else {
            return;
        };
        let (dx, dy) = (at.x - pull.from.x, at.y - pull.from.y);
        pull.moved |= dx.hypot(dy) >= 4.;
        if pull.moved {
            let beats = f64::from(dx) / self.view.now.px;
            let own = pull.before.iter().find(|n| n.0 == pull.id).map(|n| n.1);
            let own = own.or_else(|| self.notes.iter().find(|n| n.0 == pull.id).map(|n| n.1));
            if let Some(own) = own {
                if pull.end {
                    let to = self.caught(own.end() + beats) - own.end();
                    let before = std::mem::take(&mut pull.before);
                    self.pull = Some(pull);
                    self.stretch(&before, to);
                    if let Some(p) = &mut self.pull {
                        p.before = before;
                    }
                    return;
                }
                let to = self.caught(own.start + beats) - own.start;
                let high = self.lane.height / f32::from(self.rows);
                let keys = -(dy / high).round() as i32;
                let was = self
                    .notes
                    .iter()
                    .find(|n| n.0 == pull.id)
                    .map(|n| n.1.pitch);
                self.shift(&pull.before, to, keys);
                let now = self
                    .notes
                    .iter()
                    .find(|n| n.0 == pull.id)
                    .map(|n| n.1.pitch);
                if was != now {
                    self.hear(pull.id);
                }
            }
        }
        self.pull = Some(pull);
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (lane, whole) = (self.lane, self.length());
        match act {
            Act::Press(PLAY) => {
                self.playing = !self.playing;
                self.changes.push_back(RollChange::Playing(self.playing));
            }
            Act::Press(ADD) => {
                let before = self.notes.clone();
                let pitch = self.chosen().next().map(|n| n.pitch);
                let pitch = pitch.unwrap_or(self.low + self.rows / 2);
                let start = self.caught(self.position);
                self.write(pitch, start);
                self.edited(before);
                self.controls.set_focus(Some(NOTE + self.notes.len() - 1));
                self.view.show(start, lane, whole, t);
            }
            Act::Press(REMOVE) => {
                self.remove_chosen();
            }
            Act::Press(UNDO) => {
                self.undo();
            }
            Act::Press(REDO) => {
                self.redo();
            }
            Act::Press(LOWER) => self.look(i32::from(self.low) - 12),
            Act::Press(HIGHER) => self.look(i32::from(self.low) + 12),
            Act::Press(key @ (AWAY | CLOSER)) => {
                let by = if key == CLOSER { 2. } else { 0.5 };
                self.view.zoom(by, lane.center().x, (lane, whole), Some(t));
            }
            Act::Press(key) if (KEY..NOTE).contains(&key) => {
                let heard = RollChange::Heard((key - KEY) as u8, 0.75);
                self.changes.push_back(heard);
            }
            Act::Drag(POSITION, at) => self.seek(self.caught(self.view.now.value(lane, at.x))),
            Act::Step(POSITION, by) => {
                self.seek(self.position + by * self.grid.max(0.25));
                self.view.show(self.position, lane, whole, t);
            }
            Act::End(POSITION, last) => {
                self.seek(if last { whole } else { 0. });
                self.view.show(self.position, lane, whole, t);
            }
            Act::Set(POSITION, v) => self.seek(v),
            Act::Drag(MORE, at) => {
                let (from, x) = *self.carry.get_or_insert((self.view.now.at, at.x));
                let by = f64::from(at.x - x) / f64::from(self.strip.width.max(1.)) * whole;
                self.view.way = None;
                self.view.now.at = from + by;
                self.view.settle(lane, whole);
            }
            Act::Drop(MORE) => self.carry = None,
            Act::Undo(MORE) => {
                if let Some((from, _)) = self.carry.take() {
                    self.view.now.at = from;
                }
            }
            Act::Step(MORE, by) => {
                let goal = self.view.goal();
                let at = goal.at + self.bar * by;
                self.view.go(Span { at, ..goal }, lane, whole, t);
            }
            Act::End(MORE, last) => {
                let at = if last { whole } else { 0. };
                let goal = self.view.goal();
                self.view.go(Span { at, ..goal }, lane, whole, t);
            }
            Act::Set(MORE, at) => {
                let goal = self.view.goal();
                self.view.go(Span { at, ..goal }, lane, whole, t);
            }
            Act::Drag(STRENGTH, at) => self.paint_strength(at),
            Act::Drop(STRENGTH) => {
                if let Some(before) = self.painted.take() {
                    self.edited(before);
                }
            }
            Act::Undo(STRENGTH) => {
                if let Some(before) = self.painted.take() {
                    self.notes = before;
                }
            }
            Act::Step(STRENGTH, by) => self.strike(|v| v + by as f32 * 0.05),
            Act::End(STRENGTH, last) => self.strike(|_| f32::from(u8::from(last))),
            Act::Set(STRENGTH, v) => self.strike(|_| v as f32),
            Act::Drag(key, at) => {
                if self.pull.is_none() {
                    let note = key.checked_sub(NOTE).and_then(|i| self.notes.get(i));
                    let id = note.map(|n| n.0).or(self.chosen.first().copied());
                    let Some(id) = id else { return };
                    let chosen = self.chosen.clone();
                    if !self.chosen.contains(&id) {
                        self.chosen = BTreeSet::from([id]);
                    }
                    self.pull = Some(Pull {
                        from: at,
                        end: key == END,
                        moved: false,
                        before: self.notes.clone(),
                        chosen,
                        id,
                    });
                    self.hear(id);
                }
                self.drag(at);
            }
            Act::Drop(_) => self.drop_pull(),
            Act::Undo(_) => {
                if let Some(pull) = self.pull.take() {
                    (self.notes, self.chosen) = (pull.before, pull.chosen);
                }
            }
            Act::Step(key, by) => {
                self.take(key);
                let (before, step) = (self.notes.clone(), self.grid.max(0.05));
                if key == END {
                    self.stretch(&before, step * by);
                } else {
                    self.shift(&before, step * by, 0);
                }
                self.edited(before);
            }
            Act::Set(key, v) => {
                self.take(key);
                let before = self.notes.clone();
                let own = self.chosen().next().copied();
                if let Some(own) = own {
                    if key == END {
                        self.stretch(&before, v - own.end());
                    } else {
                        self.shift(&before, v - own.start, 0);
                    }
                }
                self.edited(before);
            }
            _ => {}
        }
    }
    fn drop_pull(&mut self) {
        if let Some(pull) = self.pull.take() {
            self.edited(pull.before);
        }
    }
    fn take(&mut self, key: usize) {
        if let Some(n) = key.checked_sub(NOTE).and_then(|i| self.notes.get(i)) {
            if !self.chosen.contains(&n.0) {
                self.chosen = BTreeSet::from([n.0]);
            }
        }
    }
    fn strike(&mut self, f: impl Fn(f32) -> f32) {
        let before = self.notes.clone();
        for n in &mut self.notes {
            if self.chosen.contains(&n.0) {
                n.1.strength = f(n.1.strength).clamp(0., 1.);
            }
        }
        self.edited(before);
    }
    /// The notes under the pointer get the strength it shows. Of a chord all, or only what is
    /// chosen of it.
    fn paint_strength(&mut self, at: Point) {
        if self.painted.is_none() {
            self.painted = Some(self.notes.clone());
        }
        let r = self.force;
        let v = ((r.bottom() - at.y) / r.height.max(1.)).clamp(0.02, 1.);
        let near = |n: &RollNote| (self.view.now.x(self.lane, n.start) - at.x).abs();
        let Some(best) = self
            .seen
            .iter()
            .map(|s| near(&self.notes[s.0].1))
            .reduce(f32::min)
        else {
            return;
        };
        if best > 14. {
            return;
        }
        let hit: Vec<usize> = (0..self.notes.len())
            .filter(|i| near(&self.notes[*i].1) <= best + 0.5)
            .collect();
        let some = hit.iter().any(|i| self.chosen.contains(&self.notes[*i].0));
        for i in hit {
            if !some || self.chosen.contains(&self.notes[i].0) {
                self.notes[i].1.strength = v;
            }
        }
    }
    fn key(&mut self, e: &Event, ctx: &UiContext<'_>) -> bool {
        let Event::KeyDown { key, modifiers, .. } = *e else {
            return false;
        };
        if !ctx.is_focused(self.id) {
            return false;
        }
        if let Some(back) = undo_key(e) {
            return if back { self.undo() } else { self.redo() };
        }
        if modifiers.primary() {
            if matches!(key, Key::Character('a' | 'A')) {
                self.choose_all();
                return true;
            }
            return false;
        }
        if modifiers.ctrl || modifiers.meta {
            return false;
        }
        if matches!(key, Key::Delete | Key::Backspace) {
            let done = self.remove_chosen();
            self.controls.set_focus(None);
            return done;
        }
        let own = self.controls.focused().and_then(|k| k.checked_sub(NOTE));
        let Some(i) = own.filter(|i| *i < self.notes.len()) else {
            return false;
        };
        let Some((dx, dy)) = arrow(key) else {
            if matches!(key, Key::Enter | Key::Character(' ')) {
                self.chosen = BTreeSet::from([self.notes[i].0]);
                self.hear(self.notes[i].0);
                return true;
            }
            return false;
        };
        let step = if self.grid > 0. { self.grid } else { 0.25 };
        self.take(NOTE + i);
        if modifiers.shift {
            self.move_chosen(dx * step, -dy as i32);
            if dy != 0. {
                self.hear(self.notes[i].0);
            }
        } else if modifiers.alt {
            if dx != 0. {
                let before = self.notes.clone();
                self.stretch(&before, dx * step);
                self.edited(before);
            } else {
                self.strike(|v| v - dy as f32 * 0.05);
            }
        } else {
            // The next note in that direction. Sideways the time counts, upwards the key.
            let here = self.notes[i].1;
            let far = |n: &RollNote| {
                let (beats, keys) = (
                    n.start - here.start,
                    f64::from(here.pitch) - f64::from(n.pitch),
                );
                let (along, beside) = if dx != 0. {
                    (beats * dx, keys.abs() * 0.05)
                } else {
                    (keys * dy, beats.abs() * 0.5)
                };
                (along > 1e-6).then_some(along + beside)
            };
            let all = self.notes.iter().enumerate();
            let next = all.filter_map(|(i, n)| Some((i, far(&n.1)?)));
            if let Some((next, _)) = next.min_by(|a, b| a.1.total_cmp(&b.1)) {
                self.chosen = BTreeSet::from([self.notes[next].0]);
                self.controls.set_focus(Some(NOTE + next));
                self.hear(self.notes[next].0);
            }
        }
        if let Some(n) = self.controls.focused().and_then(|k| k.checked_sub(NOTE)) {
            if let Some(n) = self.notes.get(n).map(|n| n.1) {
                let (low, rows) = (i32::from(self.low), i32::from(self.rows));
                let pitch = i32::from(n.pitch);
                if pitch < low {
                    self.look(pitch);
                } else if pitch >= low + rows {
                    self.look(pitch - rows + 1);
                }
                let (lane, whole) = (self.lane, self.length());
                self.view.show(n.start, lane, whole, ctx.theme);
            }
        }
        true
    }
    /// Presses on the free grid write a note, and pulling on makes it longer.
    fn grid(&mut self, e: &Event) -> bool {
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.lane.contains_half_open(pos) && self.controls.at(pos).is_none() => {
                let chosen = self.chosen.clone();
                let before = self.notes.clone();
                let at = self.view.now.value(self.lane, pos.x);
                let start = if self.grid > 0. {
                    (at / self.grid).floor() * self.grid
                } else {
                    at
                };
                let id = self.write(self.pitch_at(pos.y), start);
                self.pull = Some(Pull {
                    from: pos,
                    end: true,
                    moved: false,
                    before,
                    chosen,
                    id,
                });
                self.controls.set_focus(Some(NOTE + self.notes.len() - 1));
                true
            }
            Event::PointerMove(pos) if self.fresh() => {
                let to = self.view.now.value(self.lane, pos.x);
                let far = self
                    .pull
                    .as_ref()
                    .is_some_and(|p| (pos.x - p.from.x).abs() >= 6.);
                let (grid, whole) = (self.grid, self.caught(to));
                if let (true, Some(n)) = (far, self.notes.last_mut()) {
                    n.1.length = (whole - n.1.start).max(grid.max(0.05));
                    self.last = n.1.length;
                }
                true
            }
            Event::PointerUp { pos, .. } if self.fresh() => {
                if pos == Point::new(-1., -1.) {
                    self.act_undo();
                } else {
                    self.drop_pull();
                }
                true
            }
            Event::FocusLost if self.fresh() => {
                self.act_undo();
                false
            }
            _ => false,
        }
    }
    fn act_undo(&mut self) {
        if let Some(pull) = self.pull.take() {
            (self.notes, self.chosen) = (pull.before, pull.chosen);
        }
    }
    /// A note is being written that was not there before.
    fn fresh(&self) -> bool {
        self.pull
            .as_ref()
            .is_some_and(|p| p.before.len() < self.notes.len())
    }
    fn run(&mut self, dt: f32) {
        let whole = self.length();
        let mut to = self.position + f64::from(dt) / 60_000. * self.tempo;
        let mut from = self.position;
        while to >= whole {
            self.begin(from, whole);
            (from, to) = (0., to - whole);
        }
        self.begin(from, to);
        self.position = to;
    }
    fn begin(&mut self, from: f64, to: f64) {
        let notes = self.notes.iter().map(|n| n.1);
        let new = notes.filter(|n| n.start >= from && n.start < to);
        self.started.extend(new);
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words.tools;
        let (play, sign) = if self.playing {
            (&w[1], IconName::Pause)
        } else {
            (&w[0], IconName::Play)
        };
        let icon = Glyph::Icon;
        let top = i32::from(self.low) + i32::from(self.rows);
        vec![
            Tool::new(PLAY, icon(sign), play, true),
            Tool::new(ADD, icon(IconName::Plus), &w[2], true).apart(),
            Tool::new(
                REMOVE,
                icon(IconName::Trash),
                &w[3],
                !self.chosen.is_empty(),
            ),
            Tool::new(UNDO, icon(IconName::Undo), &w[4], self.can_undo()).apart(),
            Tool::new(REDO, icon(IconName::Redo), &w[5], self.can_redo()),
            Tool::new(LOWER, icon(IconName::ArrowDown), &w[6], self.low > 0).apart(),
            Tool::new(HIGHER, icon(IconName::ArrowUp), &w[7], top < 128),
            Tool::new(AWAY, ZOOM_OUT, &w[8], true).apart(),
            Tool::new(CLOSER, ZOOM_IN, &w[9], true),
        ]
    }
    fn key_name(&self, pitch: u8) -> String {
        let octave = i32::from(pitch / 12) - 1;
        format!("{}{octave}", self.words.keys[usize::from(pitch % 12)])
    }
    fn paint_grid(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.lane;
        let high = r.height / f32::from(self.rows);
        c.fill_rect(r, p.surface);
        for n in 0..self.rows {
            let pitch = self.low.saturating_add(n);
            let y = self.y_of(pitch);
            let dim = match &self.scale {
                Some((root, steps)) => !steps.contains(&((pitch + 12 - root) % 12)),
                None => DARK[usize::from(pitch % 12)],
            };
            if dim {
                c.fill_rect(Rect::new(r.x, y, r.width, high), p.surface_sunken);
            }
            let ink = if pitch % 12 == 0 {
                p.border_strong
            } else {
                p.border_subtle
            };
            c.fill_rect(Rect::new(r.x, y + high - 1., r.width, 1.), ink);
        }
        let view = self.view.now;
        let steps = [
            self.grid.max(0.0625),
            0.25,
            0.5,
            1.,
            self.bar,
            self.bar * 4.,
            self.bar * 16.,
        ];
        let step = mark_step(f64::from(s.s2) / view.px, &steps);
        let size = t.type_scale.label;
        let words = mark_step(
            f64::from(s.s8 * 1.25) / view.px,
            &[
                1.,
                self.bar,
                self.bar * 2.,
                self.bar * 4.,
                self.bar * 8.,
                self.bar * 16.,
                self.bar * 64.,
            ],
        );
        for n in (view.at / step).floor() as i64.. {
            let v = n as f64 * step;
            let x = view.x(r, v).round();
            if x >= r.right() {
                break;
            }
            let on = |m: f64| (v / m - (v / m).round()).abs() < 1e-6;
            let ink = if on(self.bar) {
                p.border_strong
            } else if on(1.) {
                p.border
            } else {
                p.border_subtle
            };
            if x >= r.x {
                c.fill_rect(Rect::new(x, r.y, 1., r.height), ink);
                c.fill_rect(Rect::new(x, self.force.y, 1., self.force.height), ink);
            }
            if on(words) {
                let (bar, beat) = ((v / self.bar + 1e-6).floor(), v % self.bar);
                let text = if beat < 1e-6 {
                    format!("{}", bar + 1.)
                } else {
                    format!("{}.{}", bar + 1., beat + 1.)
                };
                let at = Rect::new(x + s.s1, self.ruler.y, s.s8 * 1.25, self.ruler.height);
                let ink = if beat < 1e-6 { p.text } else { p.muted };
                line_label(c, at, &text, size, FontWeight::Medium, ink, false);
            }
        }
    }
    fn paint_keys(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let (white, black) = (
            paper(t),
            p.neutral_scale.step(if t.mode == crate::ThemeMode::Dark {
                2
            } else {
                12
            }),
        );
        let playing = |pitch: u8| {
            self.playing
                && self.notes().any(|n| {
                    n.pitch == pitch && self.position >= n.start && self.position < n.end()
                })
        };
        let head = target(ctx).max(s.s8 + s.s2);
        let high = self.lane.height / f32::from(self.rows);
        for n in 0..self.rows {
            let pitch = self.low.saturating_add(n);
            let r = Rect::new(self.lane.x - head, self.y_of(pitch), head - 1., high);
            let look = self.controls.look(self.id, KEY + usize::from(pitch), ctx);
            let dark = DARK[usize::from(pitch % 12)];
            let mut fill = if dark { black } else { white };
            if playing(pitch) || look.press {
                fill = data_color(t, self.color);
            } else if look.hover {
                fill = fill.mix(data_color(t, self.color), 0.25);
            }
            let at = Rect::new(r.x, r.y, r.width, r.height - 1.);
            let mut round = CornerRadii::ZERO;
            (round.top_left, round.bottom_left) = (t.radii.xs, t.radii.xs);
            c.fill_rounded_rect(at, round, fill);
            c.stroke_rounded_rect(at, round, t.border_width(), p.border);
            if pitch % 12 == 0 {
                let words = Rect::new(at.x + s.s1_5, at.y, at.width - s.s1_5, at.height);
                let size = t.type_scale.label;
                line_label(
                    c,
                    words,
                    &self.key_name(pitch),
                    size,
                    FontWeight::Medium,
                    ink_on(fill, t),
                    false,
                );
            }
            ring(c, at, round, look, t);
        }
    }
    fn paint_notes(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let color = data_color(t, self.color);
        let size = t.type_scale.label;
        for &(i, r) in &self.seen {
            let (id, note) = self.notes[i];
            let on = self.chosen.contains(&id);
            let look = self.controls.look(self.id, NOTE + i, ctx);
            let round = CornerRadii::all(t.radii.xs.min(r.width * 0.5));
            let heard = self.playing && self.position >= note.start && self.position < note.end();
            let weak = 0.5 * (1. - note.strength);
            let mut fill = color.mix(p.surface, weak);
            if heard {
                fill = fill.mix(p.text, 0.25);
            } else if look.hover {
                fill = fill.mix(p.text, 0.1);
            }
            c.fill_rounded_rect(r, round, fill);
            let edge = if on { p.text } else { color.mix(p.text, 0.25) };
            let width = if on { t.focus_width } else { t.border_width() };
            c.stroke_rounded_rect(r, round, width, edge);
            if r.width > s.s8 && r.height >= s.s4 {
                let at = Rect::new(r.x.max(self.lane.x) + s.s1, r.y, r.width - s.s2, r.height);
                let words = self.key_name(note.pitch);
                line_label(
                    c,
                    at,
                    &words,
                    size,
                    FontWeight::Medium,
                    ink_on(fill, t),
                    false,
                );
            }
            ring(c, r, round, look, t);
        }
        if self.controls.has(END) {
            let look = self.controls.look(self.id, END, ctx);
            let own = self
                .seen
                .iter()
                .find(|s| self.chosen.contains(&self.notes[s.0].0));
            if let Some(&(_, r)) = own {
                let at = Rect::new(r.right() - s.s0_5, r.y + 1., s.s1_5, r.height - 2.);
                let round = CornerRadii::all(s.s0_5);
                c.fill_rounded_rect(at, round, p.text);
                ring(c, at, round, look, t);
            }
        }
        let r = self.force;
        for &(i, _) in &self.seen {
            let (id, note) = self.notes[i];
            let x = self.view.now.x(self.lane, note.start);
            let on = self.chosen.contains(&id);
            let ink = if on { p.text } else { color };
            let y = r.bottom() - (r.height - s.s1) * note.strength;
            c.fill_rect(Rect::new(x, y, s.s0_5, r.bottom() - y), ink);
            c.fill_circle(Point::new(x + s.s0_5 * 0.5, y), s.s1 * 0.75, ink);
        }
    }
}
impl Widget for PianoRoll {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 32.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        let rows = Self::row_height(ctx) * f32::from(self.rows);
        let high = tools
            + s.s2
            + target(ctx)
            + rows
            + s.s1
            + (s.s8 * 1.75).max(target(ctx))
            + s.s1
            + target(ctx);
        c.constrain(Size::new(wide, high))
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
        let head = target(ctx).max(s.s8 + s.s2);
        let (left, wide) = (r.x + head, (r.width - head).max(1.));
        self.ruler = Rect::new(left, tools.bottom() + s.s2, wide, target(ctx));
        let rows = Self::row_height(ctx) * f32::from(self.rows);
        self.lane = Rect::new(left, self.ruler.bottom(), wide, rows);
        self.force = Rect::new(
            left,
            self.lane.bottom() + s.s1,
            wide,
            (s.s8 * 1.75).max(target(ctx)),
        );
        self.strip = Rect::new(left, self.force.bottom() + s.s1, wide, target(ctx));
        let (lane, whole) = (self.lane, self.length());
        if self.view.fresh {
            // A phone begins with two bars and not with a whole piece as thin as hairs.
            let least = f64::from(s.s3) / self.grid.max(0.25);
            let all = Span::all(lane, whole);
            if all.px < least {
                self.view.fresh = false;
                self.view.now = Span { at: 0., px: least };
            }
        }
        self.view.settle(lane, whole);
        if self.playing && self.pull.is_none() && self.carry.is_none() && !self.view.active() {
            let x = self.view.now.x(lane, self.position);
            if x > lane.right() || x < lane.x {
                let to = Span {
                    at: self.position,
                    ..self.view.now
                };
                self.view.go(to, lane, whole, ctx.theme);
            }
        }
        let view = self.view.now;
        let beat = |v: f64| {
            let v = (v * 100.).round() / 100.;
            format!("{}", v + 1.)
        };
        let deed = Deed::Turn(
            [self.position, 0., whole, self.grid.max(0.25)],
            beat(self.position),
        );
        self.controls.add(
            POSITION,
            self.ruler,
            self.words.position.as_str(),
            deed,
            true,
        );
        self.controls.grip(self.ruler);
        self.seen.clear();
        let high = lane.height / f32::from(self.rows);
        let top = i32::from(self.low) + i32::from(self.rows);
        for (i, (_, n)) in self.notes.iter().enumerate() {
            let pitch = i32::from(n.pitch);
            if pitch < i32::from(self.low)
                || pitch >= top
                || n.end() <= view.at
                || n.start >= view.end(lane)
            {
                continue;
            }
            let (a, b) = (view.x(lane, n.start), view.x(lane, n.end()));
            let at = Rect::new(a, self.y_of(n.pitch), (b - a - 1.).max(2.), high - 1.);
            self.seen.push((i, at));
        }
        let least = target(ctx);
        let own = self
            .seen
            .iter()
            .find(|s| self.chosen.contains(&self.notes[s.0].0));
        if let (1, Some(&(i, at))) = (self.chosen.len(), own) {
            let n = self.notes[i].1;
            let zone = reach(Rect::new(at.right() - s.s1, at.y, least, at.height), least);
            if at.right() >= lane.x && at.right() <= lane.right() {
                let zone = kept(zone, lane);
                let deed = Deed::Turn(
                    [n.end(), n.start, whole.max(n.end()), self.grid.max(0.05)],
                    beat(n.end()),
                );
                self.controls
                    .add(END, zone, self.words.end.as_str(), deed, true);
                self.controls
                    .exact(Rect::new(at.right() - s.s1, at.y, s.s2 + s.s1, at.height));
                self.controls.grip(zone);
            }
        }
        for &(i, at) in &self.seen {
            let (id, n) = self.notes[i];
            let Some(shown) = at.intersection(&lane) else {
                continue;
            };
            let on = self.chosen.contains(&id);
            let name = self
                .words
                .note
                .replace("{key}", &self.key_name(n.pitch))
                .replace("{beat}", &beat(n.start));
            let deed = Deed::Turn([n.start, 0., whole, self.grid.max(0.05)], beat(n.start));
            let zone = kept(reach(shown, least), lane);
            self.controls.add(NOTE + i, zone, name, deed, true);
            self.controls.exact(shown);
            self.controls.among(on);
            if on {
                self.controls.grip(zone);
            }
        }
        self.controls.next_row();
        for n in (0..self.rows).rev() {
            let pitch = self.low.saturating_add(n);
            let at = Rect::new(r.x, self.y_of(pitch), head - 1., high);
            let (key, zone) = (KEY + usize::from(pitch), kept(reach(at, least), r));
            self.controls
                .add(key, zone, self.key_name(pitch), Deed::Cell(1), true);
            self.controls.exact(at);
        }
        let first = self.chosen().next().map(|n| f64::from(n.strength));
        let deed = Deed::Turn(
            [first.unwrap_or(0.), 0., 1., 0.05],
            format!("{:.0} %", first.unwrap_or(0.) * 100.),
        );
        self.controls.add(
            STRENGTH,
            self.force,
            self.words.strength.as_str(),
            deed,
            !self.notes.is_empty(),
        );
        let shown = f64::from(lane.width) / view.px;
        let deed = Deed::Turn(
            [view.at, 0., (whole - shown).max(0.), self.bar],
            beat(view.at),
        );
        if whole - shown > 1e-6 {
            self.controls
                .add(MORE, self.strip, self.words.more.as_str(), deed, true);
            self.controls.grip(self.strip);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        self.paint_keys(c, ctx);
        let all = Rect::new(
            self.lane.x,
            self.ruler.y,
            self.lane.width,
            self.force.bottom() - self.ruler.y,
        );
        c.push_clip(all);
        c.fill_rect(self.force, p.surface_sunken);
        self.paint_grid(c, ctx);
        c.push_clip(Rect::new(
            all.x,
            self.lane.y,
            all.width,
            self.force.bottom() - self.lane.y,
        ));
        self.paint_notes(c, ctx);
        c.pop_clip();
        let x = self.view.now.x(self.lane, self.position);
        let look = self.controls.look(self.id, POSITION, ctx);
        c.fill_rect(
            Rect::new(x - 0.75, self.ruler.bottom() - s.s1, 1.5, all.height),
            p.text,
        );
        let y = self.ruler.bottom();
        let head = [
            Point::new(x - s.s1_5, y - s.s2 - s.s0_5),
            Point::new(x + s.s1_5, y - s.s2 - s.s0_5),
            Point::new(x, y - s.s0_5),
        ];
        c.fill_polygon(&head, p.text);
        c.pop_clip();
        ring(c, self.ruler, CornerRadii::all(t.radii.xs), look, t);
        let look = self.controls.look(self.id, STRENGTH, ctx);
        ring(c, self.force, CornerRadii::ZERO, look, t);
        c.stroke_rounded_rect(self.lane, CornerRadii::ZERO, t.border_width(), p.border);
        let whole = self.length() * self.view.now.px;
        let slide = Slide {
            at: (self.view.now.at * self.view.now.px) as f32,
            room: self.lane.width,
            whole: whole as f32,
            held: None,
        };
        if slide.far() > 0.5 {
            slide.paint(c, self.strip, self.controls.look(self.id, MORE, ctx), t);
        }
    }
    fn wants_tick(&self) -> bool {
        self.playing || self.view.active()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let (lane, whole) = (self.lane, self.length());
        let inside = |p: Point| {
            let all = Rect::new(
                lane.x,
                self.ruler.y,
                lane.width,
                self.strip.bottom() - self.ruler.y,
            );
            all.contains_half_open(p)
        };
        let mut response = match *e {
            Event::Tick { dt_ms } => {
                let moves = self.wants_tick();
                self.view.tick(e, ctx.theme);
                if self.playing {
                    self.run(dt_ms);
                }
                EventResponse {
                    needs_repaint: moves,
                    ..EventResponse::IGNORED
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if inside(pos) => {
                if modifiers.primary() || modifiers.ctrl {
                    let by = (-f64::from(delta_y) * 0.01).exp2();
                    self.view.zoom(by, pos.x, (lane, whole), None);
                    DONE
                } else {
                    let dx = if modifiers.shift && delta_x == 0. {
                        delta_y
                    } else {
                        delta_x
                    };
                    let sideways = modifiers.shift || delta_x.abs() > delta_y.abs();
                    if sideways && self.view.pan(dx, lane, whole) {
                        DONE
                    } else {
                        EventResponse::IGNORED
                    }
                }
            }
            Event::Magnify { pos, delta } if inside(pos) => {
                let by = f64::from((1. + delta).max(0.1));
                self.view.zoom(by, pos.x, (lane, whole), None);
                DONE
            }
            Event::MultiClick { pos, count: 2, .. }
                if self.controls.at(pos).is_some_and(|k| k >= NOTE) && !self.fresh() =>
            {
                // A second press takes the note away again.
                self.pull = None;
                self.remove_chosen();
                DONE
            }
            Event::PointerDown { pos, modifiers, .. }
                if modifiers.shift && self.controls.at(pos).is_some_and(|k| k >= NOTE) =>
            {
                let key = self.controls.at(pos).unwrap_or(NOTE);
                if let Some(n) = self.notes.get(key - NOTE) {
                    if !self.chosen.remove(&n.0) {
                        self.chosen.insert(n.0);
                    }
                }
                self.controls.set_focus(Some(key));
                EventResponse {
                    request_focus: true,
                    ..DONE
                }
            }
            Event::KeyDown { .. } if self.key(e, ctx) => DONE,
            _ if self.grid(e) => EventResponse {
                request_focus: true,
                ..DONE
            },
            _ => {
                let (mut response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                if let Event::PointerMove(pos) = *e {
                    let end = self.pull.as_ref().map(|p| p.end);
                    if end.unwrap_or_else(|| self.controls.at(pos) == Some(END)) {
                        response.cursor = Some(CursorIcon::ResizeEW);
                    } else if end.is_none()
                        && lane.contains_half_open(pos)
                        && self.controls.at(pos).is_none()
                    {
                        response.cursor = Some(CursorIcon::Crosshair);
                    }
                }
                response
            }
        };
        response.request_tick |= self.wants_tick();
        response
    }
    craft_access!();
}
