//! Finding a reader's place again in a newer version of a diff.

use super::model::{DiffModel, DisplayMap};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Lines on each side of a line that help tell it from identical ones.
const AROUND: usize = 6;

/// Most lines remembered for one screen.
pub(crate) const MOST_MARKS: usize = 96;

/// Where a reader was in a [`DiffView`](crate::DiffView): the lines on screen and how far each
/// was from the top, by content and number rather than by pixel.
///
/// Take one with [`DiffView::reading_position`](crate::DiffView::reading_position) and give it
/// back with [`DiffView::restore_position`](crate::DiffView::restore_position), on the same view
/// or on another. It holds fingerprints of the lines and not their text, and is only meaningful
/// inside the running program.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DiffPosition {
    pub(crate) file: Option<String>,
    /// The view was scrolled to its start, where it stays whatever arrives there.
    pub(crate) at_start: bool,
    pub(crate) scroll_x: f32,
    /// Lines near the top of the view, in order.
    pub(crate) screen: Vec<Mark>,
    /// The keyboard row and its neighbours, the row itself first.
    pub(crate) current: Vec<Mark>,
    /// The first hidden lines of each fold the reader opened.
    pub(crate) opened: Vec<Vec<Mark>>,
}

impl DiffPosition {
    /// The file the position belongs to, when the view was told with
    /// [`DiffView::show`](crate::DiffView::show).
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }
}

/// One remembered line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mark {
    /// Whether it is a line of the new side.
    pub(crate) new_side: bool,
    index: usize,
    number: usize,
    len: usize,
    hash: u64,
    /// Too common to recognise alone: empty, or only punctuation.
    weak: bool,
    /// Rows between the top of the view and the line; negative when it starts above.
    pub(crate) rows: f32,
}

fn fingerprint(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Mark {
    /// Remembers the line at `index` of one side, `rows` below the top of the view.
    pub(crate) fn of(model: &DiffModel, new_side: bool, index: usize, rows: f32) -> Self {
        let text = model.line(new_side, index);
        Self {
            new_side,
            index,
            number: model.number_of(new_side, index),
            len: text.len(),
            hash: fingerprint(text),
            weak: !text.chars().any(char::is_alphanumeric),
            rows,
        }
    }

    fn is(&self, text: &str) -> bool {
        text.len() == self.len && fingerprint(text) == self.hash
    }
}

/// Lines `index..` of the new side, to find the fold that hides them again.
pub(crate) fn marks_from(model: &DiffModel, index: usize) -> Vec<Mark> {
    (index..model.new_len().min(index.saturating_add(AROUND)))
        .map(|i| Mark::of(model, true, i, 0.))
        .collect()
}

/// Finds `marks[at]` in `model`. Identical lines are told apart by the marks around it, then by
/// how near they are to the old line number. A line that cannot be told apart is only guessed
/// at with `guess`.
fn find(model: &DiffModel, marks: &[Mark], at: usize, guess: bool) -> Option<usize> {
    let mark = &marks[at];
    let around: Vec<&Mark> = marks
        [at.saturating_sub(AROUND * 2)..marks.len().min(at + AROUND * 2 + 1)]
        .iter()
        .filter(|m| {
            m.new_side == mark.new_side
                && m.index != mark.index
                && m.index.abs_diff(mark.index) <= AROUND
        })
        .collect();
    let count = model.side_len(mark.new_side);
    let mut found = 0usize;
    let mut best: Option<(usize, usize, usize)> = None;
    for i in 0..count {
        if !mark.is(model.line(mark.new_side, i)) {
            continue;
        }
        found += 1;
        let agree: usize = around
            .iter()
            .filter(|m| {
                (i + m.index)
                    .checked_sub(mark.index)
                    .filter(|&j| j < count)
                    .is_some_and(|j| m.is(model.line(m.new_side, j)))
            })
            .map(|m| if m.weak { 1 } else { AROUND * 2 })
            .sum();
        let far = model.number_of(mark.new_side, i).abs_diff(mark.number);
        if best.is_none_or(|(a, f, _)| agree > a || (agree == a && far < f)) {
            best = Some((agree, far, i));
        }
    }
    let (agree, far, i) = best?;
    let sure = agree >= AROUND * 2 || (!mark.weak && (found == 1 || far == 0));
    (sure || (guess && !mark.weak)).then_some(i)
}

/// The first of `marks` that still exists, with where it is now.
pub(crate) fn surviving(model: &DiffModel, marks: &[Mark]) -> Option<(Mark, usize)> {
    [false, true].into_iter().find_map(|guess| {
        (0..marks.len()).find_map(|at| find(model, marks, at, guess).map(|i| (marks[at], i)))
    })
}

/// The row to put `marks` on, and how many rows below the top it goes: that of the first line
/// that still exists, else of the line that now has the first one's number.
pub(crate) fn row_for(model: &DiffModel, map: &DisplayMap, marks: &[Mark]) -> Option<(usize, f32)> {
    if let Some((mark, index)) = surviving(model, marks) {
        if let Some(row) = map.row_of(model, mark.new_side, index) {
            return Some((row, mark.rows));
        }
    }
    let mark = marks.first()?;
    let index = model.index_near(mark.new_side, mark.number)?;
    Some((map.row_of(model, mark.new_side, index)?, mark.rows))
}
