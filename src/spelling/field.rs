//! What a text field underlines.
use super::{Misspelling, engine, words};
use crate::text::{TextBuffer, common_ends};
use crate::{Canvas, Point, Rect, Theme, WidgetId};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    ops::Range,
};

/// A paragraph in view.
pub(crate) struct Passage<'a> {
    /// Where it begins in the value of the field.
    pub start: usize,
    pub text: Cow<'a, str>,
    /// Parts that are no language, such as a link.
    pub skip: Vec<Range<usize>>,
}

/// The text of a field at this moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Typed {
    /// Another number for every other text.
    pub version: u64,
    /// The version before and the bytes that were replaced in it, when that is known.
    pub change: Option<(u64, Range<usize>)>,
    pub len: usize,
    /// The caret, or `None` while something is selected.
    pub caret: Option<usize>,
    /// The first and the last byte in view.
    pub view: Range<usize>,
}

impl Typed {
    pub fn of(buffer: &TextBuffer) -> Self {
        Self {
            version: buffer.version,
            change: buffer.change.clone(),
            len: buffer.len(),
            ..Self::default()
        }
    }
}

impl Typed {
    /// What became of `before`, for an editor that does not keep its text in one piece.
    pub fn after(version: u64, before: &str, text: &str) -> Self {
        let (start, tail) = common_ends(before, text);
        let end = before.len() - tail;
        Self {
            version: version + 1,
            change: Some((version, start..end)),
            len: text.len(),
            ..Self::default()
        }
    }
}

/// The misspelled words of one field. It begins with the first time the field has the keyboard, so
/// that a page of filled-in fields stays calm.
#[derive(Clone, Debug, Default)]
pub(crate) struct Spelling {
    begun: bool,
    news: u64,
    seen: Typed,
    /// The word at the caret is not finished.
    typing: bool,
    waits: bool,
    marks: Vec<Range<usize>>,
}

impl Spelling {
    /// Follows the text. `passages` gives the paragraphs in view and is asked only when something
    /// changed.
    pub fn follow<'a>(
        &mut self,
        id: WidgetId,
        focused: bool,
        now: Typed,
        passages: impl FnOnce() -> Vec<Passage<'a>>,
    ) {
        if !self.begun && !focused {
            return;
        }
        let first = !std::mem::replace(&mut self.begun, true);
        if !engine::answers() {
            *self = Self {
                begun: true,
                seen: now,
                news: engine::news(),
                ..Self::default()
            };
            return;
        }
        let news = engine::news();
        let edited = now.version != self.seen.version;
        if edited {
            self.carry(&now);
            self.typing = !first;
        } else if now.caret != self.seen.caret {
            self.typing = false;
        }
        let same = !first && !edited && news == self.news && now.view == self.seen.view;
        self.seen = now;
        self.news = news;
        if same {
            return;
        }
        let passages = passages();
        let mut places = Vec::new();
        let mut pieces = Vec::new();
        for passage in &passages {
            for piece in words::pieces(&passage.text) {
                // Of a paragraph that is longer than the view only what shows, too.
                let here = passage.start + piece.start..passage.start + piece.end;
                if here.end < self.seen.view.start || here.start > self.seen.view.end {
                    continue;
                }
                pieces.push(&passage.text[piece.clone()]);
                places.push((passage, piece.start));
            }
        }
        let known = engine::check(id, &pieces);
        self.waits = known.iter().any(Option::is_none);
        let before = std::mem::take(&mut self.marks);
        for (((passage, at), piece), known) in places.into_iter().zip(&pieces).zip(known) {
            let start = passage.start + at;
            let Some(known) = known else {
                // What was wrong before still is, until the answer comes.
                let here = start..start + piece.len();
                let old = before.iter();
                self.marks.extend(
                    old.filter(|m| m.start >= here.start && m.end <= here.end)
                        .cloned(),
                );
                continue;
            };
            let skipped = |m: &Range<usize>| {
                let (from, to) = (at + m.start, at + m.end);
                passage.skip.iter().any(|s| s.start < to && from < s.end)
            };
            let own = known.iter().filter(|m| !skipped(m));
            self.marks
                .extend(own.map(|m| start + m.start..start + m.end));
        }
    }

    /// Moves the marks with the text around a change.
    fn carry(&mut self, now: &Typed) {
        let change = now.change.as_ref();
        let Some((_, range)) = change.filter(|(from, _)| *from == self.seen.version) else {
            self.marks.clear();
            return;
        };
        let (before, after) = (self.seen.len, now.len);
        self.marks.retain_mut(|mark| {
            if mark.start > range.end {
                mark.start = mark.start + after - before;
                mark.end = mark.end + after - before;
                return true;
            }
            mark.end < range.start
        });
    }

    /// Whether an answer is on its way or a text was not followed yet.
    pub fn waits(&self, version: u64) -> bool {
        self.begun && engine::answers() && (self.waits || version != self.seen.version)
    }
    /// Whether an answer is on its way.
    pub fn is_asking(&self) -> bool {
        self.waits && engine::answers()
    }
    /// Whether something came since the last picture.
    pub fn has_news(&self) -> bool {
        self.begun && self.news != engine::news()
    }

    /// The words to underline: all but the one that is still being typed.
    pub fn shown(&self) -> impl Iterator<Item = &Range<usize>> {
        let caret = self.seen.caret.filter(|_| self.typing);
        self.marks
            .iter()
            .filter(move |m| caret.is_none_or(|at| at < m.start || at > m.end))
    }

    /// What the tree of elements says about the words in view. `parts` gives the places of a range
    /// in the window and `origin` is the corner of the field.
    pub fn told(
        &self,
        origin: Point,
        theme: &Theme,
        parts: impl Fn(&Range<usize>) -> Vec<Rect>,
    ) -> Vec<Misspelling> {
        let place = |r: Rect| Rect::new(r.x - origin.x, r.y - origin.y, r.width, r.height);
        let told: Vec<_> = self
            .shown()
            .map(|range| Misspelling {
                range: range.clone(),
                parts: parts(range).into_iter().map(place).collect(),
            })
            .filter(|word| !word.parts.is_empty())
            .collect();
        if !told.is_empty() {
            MARKED.set(true);
            THEME.with_borrow_mut(|asked| {
                if let Some(look) = asked {
                    look.get_or_insert_with(|| theme.clone());
                }
            });
        }
        told
    }
}

thread_local! {
    static THEME: RefCell<Option<Option<Theme>>> = const { RefCell::new(None) };
}
/// Runs `layout` and returns the look of a field with a misspelled word in it.
pub(crate) fn with_theme<R>(layout: impl FnOnce() -> R) -> (R, Option<Theme>) {
    let before = THEME.replace(Some(None));
    let result = layout();
    (result, THEME.replace(before).flatten())
}

thread_local! {
    static MARKED: Cell<bool> = const { Cell::new(false) };
}
/// Whether a field told of a misspelled word since [`forget_marked`].
pub(crate) fn any_marked() -> bool {
    MARKED.get()
}
pub(crate) fn forget_marked() {
    MARKED.set(false);
}

/// Whether a block between two lines of backticks is open at byte `at`.
pub(crate) fn fenced(text: &str, at: usize) -> bool {
    text[..at]
        .lines()
        .filter(|l| l.trim_start().starts_with("```"))
        .count()
        % 2
        == 1
}

/// Draws the dots below a misspelled word whose line has the box `line`.
pub(crate) fn underline(c: &mut Canvas<'_>, line: Rect, theme: &Theme) {
    let size = theme.focus_width * 0.75;
    let step = size * 2.;
    let y = line.bottom() - size;
    let count = (line.width / step).floor().max(1.);
    let from = line.x + (line.width - (count - 1.) * step) * 0.5;
    for i in 0..count as usize {
        let at = Point::new(from + i as f32 * step, y);
        c.fill_circle(at, size * 0.5, theme.palette.danger);
    }
}
