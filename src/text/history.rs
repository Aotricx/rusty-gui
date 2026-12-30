//! Bounded undo/redo transaction history with sequential-typing coalescing.

use std::collections::VecDeque;

use crate::text::buffer::TextBuffer;
use crate::text::editor::Selection;
use crate::text::layout::Affinity;
use crate::text::segmentation::next_grapheme;

/// Default maximum number of undo transactions retained by [`History`].
pub const DEFAULT_MAX_HISTORY: usize = 256;

/// Category of an edit transaction used to decide whether adjacent edits coalesce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// Sequential character typing (eligible for coalescing when contiguous).
    Typing,
    /// Non-coalescing insertion (paste, multi-character insert, newline, IME commit).
    Insert,
    /// Deletion (backspace, forward delete, word delete, cut).
    Delete,
    /// Replacement of an explicit range or active selection.
    Replace,
}

/// A reversible edit delta recording both text mutations and selection state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    /// Starting byte offset where the edit took place.
    pub offset: usize,
    /// Substring removed at `offset..offset + removed.len()`.
    pub removed: String,
    /// Substring inserted at `offset` (occupying `offset..offset + inserted.len()`).
    pub inserted: String,
    /// Selection immediately prior to the edit.
    pub selection_before: Selection,
    /// Selection immediately after the edit.
    pub selection_after: Selection,
    /// Edit category governing coalescing behavior.
    pub kind: EditKind,
}

/// Bounded undo/redo history stack storing [`Transaction`] entries.
///
/// Ordinary sequential typing (`EditKind::Typing`) at contiguous caret positions is
/// coalesced into a single undo entry, and so are letters deleted one after another, as a
/// held key does. Paste, larger deletions, selection replacement, and edits separated by
/// cursor movement remain distinct undo steps.
#[derive(Debug, Clone)]
pub struct History {
    undo_stack: VecDeque<(Transaction, Affinity, Affinity)>,
    redo_stack: VecDeque<(Transaction, Affinity, Affinity)>,
    max_entries: usize,
    coalescing_open: bool,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    /// Creates an empty history with [`DEFAULT_MAX_HISTORY`] capacity.
    #[must_use]
    pub fn new() -> Self {
        Self::with_max_entries(DEFAULT_MAX_HISTORY)
    }

    /// Creates an empty history bounded to at most `max_entries` transactions.
    #[must_use]
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_entries,
            coalescing_open: false,
        }
    }

    /// Records a new edit transaction, clearing any redo history.
    pub fn push(&mut self, tx: Transaction) {
        self.push_at(tx, Affinity::Downstream, Affinity::Downstream);
    }

    /// The same byte can stand on either side of a word or a soft wrap.
    pub(crate) fn push_at(&mut self, mut tx: Transaction, before: Affinity, after: Affinity) {
        // A Hebrew or Arabic letter that only loses its last mark was written anew without it.
        // Only the mark is gone, and it joins what a held key removed before and after it.
        if tx.kind == EditKind::Delete && tx.removed.starts_with(&tx.inserted) {
            tx.offset += tx.inserted.len();
            tx.removed.drain(..tx.inserted.len());
            tx.inserted.clear();
        }
        self.redo_stack.clear();
        if self.max_entries == 0 {
            self.coalescing_open = false;
            return;
        }

        if self.coalescing_open {
            if let Some((last, _, end)) = self.undo_stack.back_mut() {
                if can_coalesce(last, &tx) {
                    last.inserted.push_str(&tx.inserted);
                    *end = after;
                    last.selection_after = tx.selection_after;
                    return;
                }
                if last.kind == EditKind::Delete && deletes_letter(&tx) {
                    if tx.offset + tx.removed.len() == last.offset {
                        last.offset = tx.offset;
                        last.removed.insert_str(0, &tx.removed);
                        *end = after;
                        last.selection_after = tx.selection_after;
                        return;
                    }
                    if tx.offset == last.offset {
                        last.removed.push_str(&tx.removed);
                        *end = after;
                        return;
                    }
                }
            }
        }

        let open_after = deletes_letter(&tx)
            || tx.kind == EditKind::Typing
                && tx.removed.is_empty()
                && !tx.inserted.contains('\n')
                && !tx.inserted.contains('\r');

        if self.undo_stack.len() >= self.max_entries {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back((tx, before, after));
        self.coalescing_open = open_after;
    }

    /// Reverts the most recent transaction on `buffer` and returns the restored pre-edit selection.
    pub fn undo(&mut self, buffer: &mut TextBuffer) -> Option<Selection> {
        self.undo_at(buffer).map(|(selection, _)| selection)
    }

    pub(super) fn undo_at(&mut self, buffer: &mut TextBuffer) -> Option<(Selection, Affinity)> {
        let (tx, before, after) = self.undo_stack.pop_back()?;
        self.coalescing_open = false;

        let end = tx.offset.saturating_add(tx.inserted.len());
        buffer.replace_range(tx.offset..end, &tx.removed);
        let restored = tx.selection_before;

        if self.redo_stack.len() >= self.max_entries && self.max_entries > 0 {
            self.redo_stack.pop_front();
        }
        if self.max_entries > 0 {
            self.redo_stack.push_back((tx, before, after));
        }
        Some((restored, before))
    }

    /// Re-applies the most recently undone transaction on `buffer` and returns the post-edit selection.
    pub fn redo(&mut self, buffer: &mut TextBuffer) -> Option<Selection> {
        self.redo_at(buffer).map(|(selection, _)| selection)
    }

    pub(super) fn redo_at(&mut self, buffer: &mut TextBuffer) -> Option<(Selection, Affinity)> {
        let (tx, before, after) = self.redo_stack.pop_back()?;
        self.coalescing_open = false;

        let end = tx.offset.saturating_add(tx.removed.len());
        buffer.replace_range(tx.offset..end, &tx.inserted);
        let restored = tx.selection_after;

        if self.undo_stack.len() >= self.max_entries && self.max_entries > 0 {
            self.undo_stack.pop_front();
        }
        if self.max_entries > 0 {
            self.undo_stack.push_back((tx, before, after));
        }
        Some((restored, after))
    }

    /// Prevents the next edit from coalescing into the top undo entry.
    pub fn break_coalescing(&mut self) {
        self.coalescing_open = false;
    }

    /// Returns `true` if at least one transaction can be undone.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if at least one transaction can be redone.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns the number of transactions currently on the undo stack.
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of transactions currently on the redo stack.
    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Clears both the undo and redo stacks.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.coalescing_open = false;
    }
}

/// Whether one press of Backspace or Delete at a caret made this edit.
fn deletes_letter(tx: &Transaction) -> bool {
    tx.kind == EditKind::Delete
        && tx.inserted.is_empty()
        && tx.selection_before.is_collapsed()
        && next_grapheme(&tx.removed, 0) == tx.removed.len()
}

fn can_coalesce(last: &Transaction, next: &Transaction) -> bool {
    last.kind == EditKind::Typing
        && next.kind == EditKind::Typing
        && last.removed.is_empty()
        && next.removed.is_empty()
        && last.selection_after.is_collapsed()
        && next.selection_before.is_collapsed()
        && next.offset == last.offset.saturating_add(last.inserted.len())
        && !next.inserted.contains('\n')
        && !next.inserted.contains('\r')
}
