//! Text in the editor: typing, selecting, and where it stands in its shape or on its arrow.
use super::*;
use crate::diagram::fonts::Letters;
use std::ops::Range;

/// Room between a shape and its text.
const PADDING: f64 = 5.;
/// Steps that can be taken back while one text is edited.
const STEPS: usize = 200;

#[derive(Clone, Debug)]
pub(super) struct TextEdit {
    pub id: String,
    /// In letters of the text as it was written, before lines were broken.
    pub caret: usize,
    /// The other end of what is selected.
    pub anchor: usize,
    pub preedit: Option<String>,
    /// Whether the pointer is selecting.
    pub selecting: bool,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
}
impl TextEdit {
    fn new(id: &str, caret: usize) -> Self {
        Self {
            id: id.to_owned(),
            caret,
            anchor: caret,
            preedit: None,
            selecting: false,
            undo: vec![],
            redo: vec![],
        }
    }
    pub fn range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
}

fn length(text: &str) -> usize {
    text.chars().count()
}
/// The byte at which letter `at` begins.
fn byte(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}
/// The next beginning or end of a word from `at`.
fn word_from(letters: &[char], at: usize, back: bool) -> usize {
    let is = |i: usize| letters[i].is_alphanumeric() || letters[i] == '_';
    let mut at = at;
    if back {
        while at > 0 && !is(at - 1) {
            at -= 1;
        }
        while at > 0 && is(at - 1) {
            at -= 1;
        }
    } else {
        while at < letters.len() && !is(at) {
            at += 1;
        }
        while at < letters.len() && is(at) {
            at += 1;
        }
    }
    at
}
/// The middle of a line or arrow, along its length, and how long it is.
pub(super) fn middle(e: &Element) -> (P, f64) {
    let far = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
    let total: f64 = e.points.windows(2).map(|w| far(w[0], w[1])).sum();
    let mut left = total / 2.;
    for w in e.points.windows(2) {
        let long = far(w[0], w[1]);
        if long >= left && long > 0. {
            let t = left / long;
            let at = (
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
            return ((e.x + at.0, e.y + at.1), total);
        }
        left -= long;
    }
    ((e.x, e.y), total)
}
/// The widest line and the highest text that fit into a shape.
fn inside(shape: &Element) -> (f64, f64) {
    let part = match shape.kind {
        ElementKind::Ellipse => std::f64::consts::FRAC_1_SQRT_2,
        ElementKind::Diamond => 0.5,
        _ => 1.,
    };
    (
        shape.width * part - 2. * PADDING,
        shape.height * part - 2. * PADDING,
    )
}

impl DiagramState {
    /// How wide a line of `e` may be. `None` for text that stands for itself and grows with what
    /// is typed.
    fn room(&self, e: &Element) -> Option<f64> {
        let letter = e.font_size;
        match e.container_id.as_ref().and_then(|c| self.scene.element(c)) {
            Some(c) if c.kind.is_linear() => Some((middle(c).1 * 0.7).max(letter * 8.)),
            Some(c) => Some(inside(c).0.max(letter)),
            // Excalidraw keeps the width of text whose side was pulled.
            None => {
                let fixed = ("autoResize", crate::ipc::JsonValue::Bool(false));
                e.extras
                    .iter()
                    .any(|(k, v)| (k.as_str(), v) == (fixed.0, &fixed.1))
                    .then_some(e.width)
            }
        }
    }
    fn lines(&self, e: &Element) -> Vec<Range<usize>> {
        Letters::of(e).lines(&e.original_text, self.room(e))
    }
    /// Breaks the lines of `e` and puts it in its place. The height its shape needs when that is
    /// more than it has.
    fn lay(&self, e: &mut Element) -> Option<f64> {
        let room = self.room(e);
        let letters = Letters::of(e);
        let all: Vec<char> = e.original_text.chars().collect();
        let lines: Vec<String> = letters
            .lines(&e.original_text, room)
            .into_iter()
            .map(|r| all[r].iter().collect())
            .collect();
        let w = lines.iter().map(|l| letters.width(l)).fold(0., f64::max);
        let h = lines.len() as f64 * e.font_size * e.line_height;
        e.text = lines.join("\n");
        let container = e.container_id.as_ref().and_then(|c| self.scene.element(c));
        let Some(c) = container else {
            let (right, mid) = (e.x + e.width, e.x + e.width / 2.);
            e.height = h;
            if room.is_none() {
                e.width = w;
                match e.text_align.as_str() {
                    "right" => e.x = right - w,
                    "center" => e.x = mid - w / 2.,
                    _ => {}
                }
            }
            return None;
        };
        (e.width, e.height) = (w, h);
        if c.kind.is_linear() {
            let ((x, y), _) = middle(c);
            (e.x, e.y, e.angle) = (x - w / 2., y - h / 2., 0.);
            return None;
        }
        let (wide, high) = inside(c);
        let off = |free: f64, side: i8| (free.max(0.) / 2.) * f64::from(side);
        let across = match e.text_align.as_str() {
            "left" => -1,
            "right" => 1,
            _ => 0,
        };
        let down = match e.vertical_align.as_str() {
            "top" => -1,
            "bottom" => 1,
            _ => 0,
        };
        let center = c.center();
        let spot = (
            center.0 + off(wide - w, across),
            center.1 + off(high - h, down),
        );
        let spot = rot(spot, center, c.angle);
        (e.x, e.y, e.angle) = (spot.0 - w / 2., spot.1 - h / 2., c.angle);
        (h > high + 0.01).then_some((h + 2. * PADDING) * c.height / (high + 2. * PADDING))
    }
    /// Lays the text `id` out again after it, its font or its shape changed. A shape grows with
    /// the text in it.
    pub(super) fn refit_text(&mut self, id: &str) {
        let Some(mut e) = self
            .scene
            .element(id)
            .filter(|e| e.kind == ElementKind::Text)
            .cloned()
        else {
            return;
        };
        if let Some(height) = self.lay(&mut e) {
            let shape = e.container_id.clone();
            if let Some(c) = shape.and_then(|c| self.scene.element_mut(&c)) {
                c.height = height;
                c.touch();
            }
            self.lay(&mut e);
        }
        if let Some(slot) = self.scene.element_mut(id) {
            *slot = e;
        }
    }
    /// The element whose text is edited as it is shown, with what an input method composes, and
    /// the place of the caret in it.
    pub(super) fn composed(&self) -> Option<(Cow<'_, Element>, usize)> {
        let t = self.text.as_ref()?;
        let e = self.scene.element(&t.id)?;
        let Some(pre) = &t.preedit else {
            return Some((Cow::Borrowed(e), t.caret));
        };
        let mut shown = e.clone();
        let at = byte(&shown.original_text, t.caret);
        shown.original_text.insert_str(at, pre);
        self.lay(&mut shown);
        Some((Cow::Owned(shown), t.caret + length(pre)))
    }
    /// Left end, top and width of the letters `range` of line `line`, before turning.
    fn stretch(&self, e: &Element, line: &Range<usize>, i: usize, range: Range<usize>) -> [f64; 3] {
        let letters = Letters::of(e);
        let all: Vec<char> = e.original_text.chars().collect();
        let part = |r: Range<usize>| -> String { all[r].iter().collect() };
        let clamp = |v: usize| v.clamp(line.start, line.end);
        let free = e.width - letters.width(&part(line.clone()));
        let x = match e.text_align.as_str() {
            "center" => free / 2.,
            "right" => free,
            _ => 0.,
        };
        let from = letters.width(&part(line.start..clamp(range.start)));
        let to = letters.width(&part(line.start..clamp(range.end)));
        let step = e.font_size * e.line_height;
        [e.x + x + from, e.y + i as f64 * step, to - from]
    }
    /// Both ends of the caret in the scene.
    pub(super) fn caret_ends(&self) -> Option<(P, P)> {
        let (e, caret) = self.composed()?;
        let lines = self.lines(&e);
        let i = lines.iter().rposition(|l| l.start <= caret).unwrap_or(0);
        let [x, y, _] = self.stretch(&e, lines.get(i)?, i, caret..caret);
        let step = e.font_size * e.line_height;
        let turn = |p: P| rot(p, e.center(), e.angle);
        Some((turn((x, y)), turn((x, y + step))))
    }
    /// The corners of what is selected in the text, line by line, in the scene.
    pub(super) fn text_marks(&self) -> Vec<[P; 4]> {
        let Some((e, range)) = self
            .text
            .as_ref()
            .filter(|t| t.preedit.is_none() && t.caret != t.anchor)
            .and_then(|t| Some((self.scene.element(&t.id)?, t.range())))
        else {
            return vec![];
        };
        let step = e.font_size * e.line_height;
        let marks = self.lines(e).into_iter().enumerate();
        marks
            .filter(|(_, l)| l.start <= range.end && l.end >= range.start)
            .map(|(i, l)| {
                let [x, y, w] = self.stretch(e, &l, i, range.clone());
                // An empty line that is selected shows a little of itself.
                let w = w.max(step * 0.2);
                [(x, y), (x + w, y), (x + w, y + step), (x, y + step)]
                    .map(|p| rot(p, e.center(), e.angle))
            })
            .collect()
    }
    /// The letter of the edited text at `p`, or `None` beside it.
    fn letter_at(&self, p: P, near: bool) -> Option<usize> {
        let e = self.scene.element(&self.text.as_ref()?.id)?;
        let q = rot(p, e.center(), -e.angle);
        let slack = 4. / self.zoom;
        let within = |v: f64, from: f64, size: f64| v >= from - slack && v <= from + size + slack;
        if near && !(within(q.0, e.x, e.width) && within(q.1, e.y, e.height)) {
            return None;
        }
        let lines = self.lines(e);
        let step = e.font_size * e.line_height;
        let i = ((q.1 - e.y) / step).floor().max(0.) as usize;
        let i = i.min(lines.len().saturating_sub(1));
        let line = lines.get(i)?.clone();
        let [x, _, _] = self.stretch(e, &line, i, line.start..line.start);
        let all: Vec<char> = e.original_text.chars().collect();
        let shown: String = all[line.clone()].iter().collect();
        Some(line.start + Letters::of(e).letter_at(&shown, q.0 - x))
    }
    /// Puts the caret where the text was pressed. `false` beside the text.
    pub(super) fn text_down(&mut self, p: P, extend: bool) -> bool {
        let Some(at) = self.letter_at(p, true) else {
            return false;
        };
        if let Some(t) = &mut self.text {
            t.caret = at;
            if !extend {
                t.anchor = at;
            }
            t.selecting = true;
        }
        self.caret_on = true;
        true
    }
    /// Selects up to `p` while the button is down.
    pub(super) fn text_drag(&mut self, p: P) -> bool {
        if !self.text.as_ref().is_some_and(|t| t.selecting) {
            return false;
        }
        let at = self.letter_at(p, false);
        if let (Some(t), Some(at)) = (&mut self.text, at) {
            t.caret = at;
        }
        true
    }
    /// Selects the word at `p`, or everything with a third press.
    pub(super) fn text_press_again(&mut self, p: P, all: bool) -> bool {
        let Some(at) = self.letter_at(p, true) else {
            return false;
        };
        let letters = self.edited_letters();
        if let Some(t) = &mut self.text {
            let is = |c: &char| c.is_alphanumeric() || *c == '_';
            let before = letters[..at].iter().rev().take_while(|c| is(c)).count();
            let after = letters[at..].iter().take_while(|c| is(c)).count();
            (t.anchor, t.caret) = if all {
                (0, letters.len())
            } else {
                (at - before, at + after)
            };
            t.selecting = false;
        }
        true
    }

    /// Begins text at `at`, or in the middle of `container`.
    pub(super) fn begin_text(&mut self, at: P, container: Option<String>) {
        self.checkpoint();
        let mut e = self.make_element(ElementKind::Text, at);
        e.fill_style = "solid".into();
        if let Some(c) = &container {
            e.container_id = Some(c.clone());
            e.text_align = "center".into();
            e.vertical_align = "middle".into();
        }
        let id = e.id.clone();
        let (_, h) = measure_text_block(&e);
        e.height = h;
        e.y -= h / 2.;
        self.scene.elements.push(e);
        if let Some(c) = container {
            if let Some(s) = self.scene.element_mut(&c) {
                s.bound_elements.push((id.clone(), "text".into()));
            }
            self.refit_text(&id);
        }
        self.text = Some(TextEdit::new(&id, 0));
        self.caret_on = true;
        self.tool = Tool::Select;
    }
    pub(super) fn edit_text_of(&mut self, id: &str) {
        let Some(caret) = self.scene.element(id).map(|e| length(&e.original_text)) else {
            return;
        };
        self.checkpoint();
        self.text = Some(TextEdit::new(id, caret));
        self.caret_on = true;
    }
    /// Edits the text of a shape or an arrow, or begins it. `false` for what cannot hold text.
    pub(super) fn label(&mut self, e: &Element) -> bool {
        let holds =
            e.kind.is_bindable() && e.kind != ElementKind::Image || e.kind == ElementKind::Arrow;
        if !holds {
            return false;
        }
        let bound = e.bound_elements.iter().find(|(_, t)| t == "text");
        match bound.map(|(id, _)| id.clone()) {
            Some(t) => self.edit_text_of(&t),
            None => {
                let at = if e.kind.is_linear() {
                    middle(e).0
                } else {
                    e.center()
                };
                self.begin_text(at, Some(e.id.clone()));
            }
        }
        true
    }
    /// Ends text editing: empty text is removed, otherwise the text is selected.
    pub fn commit_text(&mut self) {
        let Some(t) = self.text.take() else { return };
        let empty = self
            .scene
            .element(&t.id)
            .is_none_or(|e| e.text.trim().is_empty());
        if empty {
            let container = self
                .scene
                .element(&t.id)
                .and_then(|e| e.container_id.clone());
            self.scene.elements.retain(|e| e.id != t.id);
            if let Some(c) = container {
                if let Some(s) = self.scene.element_mut(&c) {
                    s.bound_elements.retain(|(b, _)| b != &t.id);
                }
            }
        } else if let Some(e) = self.scene.element(&t.id) {
            let target = e.container_id.clone().unwrap_or_else(|| t.id.clone());
            self.settle_frames(std::slice::from_ref(&target));
            self.set_selection(vec![target]);
        }
        self.finish();
    }

    fn edited_letters(&self) -> Vec<char> {
        let e = self.text.as_ref().and_then(|t| self.scene.element(&t.id));
        e.map_or_else(Vec::new, |e| e.original_text.chars().collect())
    }
    /// Replaces `range` of the edited text by `with` and puts the caret behind it.
    fn replace(&mut self, range: Range<usize>, with: &str) {
        let Some(t) = &mut self.text else { return };
        let Some(e) = self.scene.element_mut(&t.id) else {
            return;
        };
        t.undo.push((e.original_text.clone(), t.caret));
        if t.undo.len() > STEPS {
            t.undo.remove(0);
        }
        t.redo.clear();
        let bytes = byte(&e.original_text, range.start)..byte(&e.original_text, range.end);
        e.original_text.replace_range(bytes, with);
        t.caret = range.start + length(with);
        t.anchor = t.caret;
        t.preedit = None;
        e.touch();
        let id = t.id.clone();
        self.caret_on = true;
        self.refit_text(&id);
    }
    /// Takes back the last step in the edited text, or takes it again.
    fn text_step(&mut self, back: bool) {
        let Some(t) = &mut self.text else { return };
        let Some(e) = self.scene.element_mut(&t.id) else {
            return;
        };
        let (from, to) = if back {
            (&mut t.undo, &mut t.redo)
        } else {
            (&mut t.redo, &mut t.undo)
        };
        let Some((text, caret)) = from.pop() else {
            return;
        };
        to.push((std::mem::replace(&mut e.original_text, text), t.caret));
        (t.caret, t.anchor) = (caret, caret);
        e.touch();
        let id = t.id.clone();
        self.refit_text(&id);
    }
    pub(super) fn text_insert(&mut self, s: &str) {
        let clean: String = s
            .chars()
            .filter(|c| *c == '\n' || (!c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c)))
            .collect();
        let Some(range) = self.text.as_ref().map(TextEdit::range) else {
            return;
        };
        if !clean.is_empty() {
            self.replace(range, &clean);
        }
    }
    fn text_delete(&mut self, backward: bool, m: Modifiers) {
        let letters = self.edited_letters();
        let Some(t) = &self.text else { return };
        let mut range = t.range();
        if range.is_empty() {
            let to = self.text_target(
                if backward {
                    Key::ArrowLeft
                } else {
                    Key::ArrowRight
                },
                m,
                &letters,
            );
            range = range.start.min(to)..range.end.max(to);
        }
        if !range.is_empty() {
            self.replace(range, "");
        }
    }
    /// Where `key` takes the caret.
    fn text_target(&self, key: Key, m: Modifiers, letters: &[char]) -> usize {
        let Some(t) = &self.text else { return 0 };
        let Some(e) = self.scene.element(&t.id) else {
            return 0;
        };
        let lines = self.lines(e);
        let row = lines.iter().rposition(|l| l.start <= t.caret).unwrap_or(0);
        let Some(line) = lines.get(row) else { return 0 };
        let by_word = m.alt || m.ctrl && !m.meta;
        // Up and down keep their place across, whatever the letters are wide.
        let beside = |row: usize| {
            let x = self.stretch(e, line, lines.len(), t.caret..t.caret)[0];
            let Some(other) = lines.get(row) else {
                return t.caret;
            };
            let left = self.stretch(e, other, row, other.start..other.start)[0];
            let shown: String = letters[other.clone()].iter().collect();
            other.start + Letters::of(e).letter_at(&shown, x - left)
        };
        match key {
            Key::ArrowLeft if m.meta => line.start,
            Key::ArrowRight if m.meta => line.end,
            Key::ArrowLeft if by_word => word_from(letters, t.caret, true),
            Key::ArrowRight if by_word => word_from(letters, t.caret, false),
            Key::ArrowLeft => t.caret.saturating_sub(1),
            Key::ArrowRight => (t.caret + 1).min(letters.len()),
            Key::Home if is_cmd(m) => 0,
            Key::End if is_cmd(m) => letters.len(),
            Key::Home => line.start,
            Key::End => line.end,
            Key::ArrowUp if row == 0 || m.meta => 0,
            Key::ArrowUp => beside(row - 1),
            Key::ArrowDown if row + 1 >= lines.len() || m.meta => letters.len(),
            Key::ArrowDown => beside(row + 1),
            _ => t.caret,
        }
    }
    fn text_move(&mut self, key: Key, m: Modifiers) {
        let to = self.text_target(key, m, &self.edited_letters());
        let Some(t) = &mut self.text else { return };
        let range = t.range();
        let plain = !m.shift && !m.alt && !is_cmd(m) && !range.is_empty();
        t.caret = match key {
            // Without Shift, an arrow key leaves what was selected at that end.
            Key::ArrowLeft if plain => range.start,
            Key::ArrowRight if plain => range.end,
            _ => to,
        };
        if !m.shift {
            t.anchor = t.caret;
        }
        self.caret_on = true;
    }
    fn text_copy(&mut self) -> bool {
        let letters = self.edited_letters();
        let range = match &self.text {
            Some(t) if t.caret != t.anchor => t.range(),
            _ => return false,
        };
        let text: String = letters[range].iter().collect();
        self.clipboard.write_text(&text).is_ok()
    }
    pub(super) fn text_key(&mut self, key: Key, m: Modifiers) -> Handled {
        match key {
            Key::Escape => self.commit_text(),
            Key::Enter if is_cmd(m) => self.commit_text(),
            Key::Enter => self.text_insert("\n"),
            Key::Backspace => self.text_delete(true, m),
            Key::Delete => self.text_delete(false, m),
            Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End => self.text_move(key, m),
            Key::Character(c) if is_cmd(m) => match c.to_ascii_lowercase() {
                'a' => {
                    let all = self.edited_letters().len();
                    if let Some(t) = &mut self.text {
                        (t.anchor, t.caret) = (0, all);
                    }
                }
                'c' => {
                    self.text_copy();
                }
                'x' => {
                    if self.text_copy() {
                        self.text_delete(true, Modifiers::default());
                    }
                }
                'v' => {
                    if let Ok(Some(t)) = self.clipboard.read_text() {
                        self.text_insert(&t);
                    }
                }
                'z' => self.text_step(!m.shift),
                'y' => self.text_step(false),
                _ => return IGNORED,
            },
            // AppKit needs an unhandled character key to start or commit text.
            Key::Tab => {}
            _ => return IGNORED,
        }
        HANDLED
    }
}
