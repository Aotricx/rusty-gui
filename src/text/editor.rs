//! Shared single-line and multi-line text editing model (`EditorState`, `Selection`,
//! `Composition`, `Movement`, `Edit`) with pointer selection, IME composition, and clipboard ops.

use std::ops::Range;

use crate::ImeEvent;
use crate::clipboard::Clipboard;
use crate::error::ClipboardError;
use crate::geometry::Point;
use crate::text::bidi;
use crate::text::buffer::TextBuffer;
use crate::text::history::{EditKind, History, Transaction};
use crate::text::layout::{Affinity, TextLayout, TextPosition};
use crate::text::segmentation::{
    backspace, clamp_to_grapheme_boundary, first_break, grapheme_count, line_range_at,
    next_grapheme, next_word, prev_grapheme, prev_word, word_range_at,
};

/// Directional text selection represented by UTF-8 byte offsets.
///
/// `anchor` is the fixed end where the selection began, while `head` is the moving caret end.
/// When `head < anchor`, the selection is reversed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    /// Fixed starting byte offset of the selection.
    pub anchor: usize,
    /// Active caret byte offset of the selection.
    pub head: usize,
}

impl Selection {
    /// Creates a collapsed caret selection at `offset`.
    #[must_use]
    pub const fn caret(offset: usize) -> Self {
        Self {
            anchor: offset,
            head: offset,
        }
    }

    /// Creates a directional selection from `anchor` to `head`.
    #[must_use]
    pub const fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Returns the lower byte offset (`min(anchor, head)`).
    #[must_use]
    pub const fn start(&self) -> usize {
        if self.anchor <= self.head {
            self.anchor
        } else {
            self.head
        }
    }

    /// Returns the upper byte offset (`max(anchor, head)`).
    #[must_use]
    pub const fn end(&self) -> usize {
        if self.anchor >= self.head {
            self.anchor
        } else {
            self.head
        }
    }

    /// Returns the ordered byte range `start()..end()`.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    /// Returns the byte length of the selected range.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.end() - self.start()
    }

    /// Returns `true` if the selected range has zero length (`anchor == head`).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.is_collapsed()
    }

    /// Returns `true` if `anchor == head` (zero-length caret selection).
    #[must_use]
    pub const fn is_collapsed(&self) -> bool {
        self.anchor == self.head
    }

    /// Returns `true` if `head < anchor`.
    #[must_use]
    pub const fn is_reversed(&self) -> bool {
        self.head < self.anchor
    }

    /// Collapses the selection to a caret at [`Self::start`].
    #[must_use]
    pub const fn collapse_to_start(&self) -> Self {
        Self::caret(self.start())
    }

    /// Collapses the selection to a caret at [`Self::end`].
    #[must_use]
    pub const fn collapse_to_end(&self) -> Self {
        Self::caret(self.end())
    }
}

/// Active IME composition (preedit) range inside an [`EditorState`]'s text buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    /// UTF-8 byte range in the buffer currently occupied by the preedit string.
    pub range: Range<usize>,
    /// Optional highlighted sub-range within the preedit text (relative to `range.start`).
    pub selection: Option<Range<usize>>,
}

/// Caret and selection navigation movements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    /// Move one grapheme cluster to the left as the eyes see it: onward in text that runs from
    /// right to left.
    Left,
    /// Move one grapheme cluster to the right as the eyes see it.
    Right,
    /// Move one line up, preserving [`EditorState::preferred_x`].
    Up,
    /// Move one line down, preserving [`EditorState::preferred_x`].
    Down,
    /// Move to the start of the previous word, or to the end of the next one in a paragraph that
    /// runs from right to left.
    WordLeft,
    /// Move to the end of the next word, or to the start of the previous one in a paragraph that
    /// runs from right to left.
    WordRight,
    /// Move to the start of the current visual (or logical) line.
    LineStart,
    /// Move to the end of the current visual (or logical) line.
    LineEnd,
    /// Move to the left edge of the current line, which is its end in a paragraph that runs from
    /// right to left.
    LineLeft,
    /// Move to the right edge of the current line.
    LineRight,
    /// Move to the beginning of the document (`0`).
    DocStart,
    /// Move to the end of the document (`buffer.len()`).
    DocEnd,
    /// Move up by the given number of visual lines, preserving [`EditorState::preferred_x`].
    PageUp(usize),
    /// Move down by the given number of visual lines, preserving [`EditorState::preferred_x`].
    PageDown(usize),
}

/// Editing and selection commands handled by [`EditorState::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Insert text at the caret, replacing any active selection.
    Insert(String),
    /// Replace an explicit byte range with new text.
    Replace(Range<usize>, String),
    /// Delete the active selection or the previous grapheme cluster. Of a Hebrew or Arabic letter
    /// with marks only the last mark goes.
    DeleteBackward,
    /// Delete the active selection or the next grapheme cluster.
    DeleteForward,
    /// Delete the active selection or the word preceding the caret.
    DeleteWordBackward,
    /// Delete to the end of the next word.
    DeleteWordForward,
    /// Delete to the visual line start, or logical start without layout.
    DeleteToLineStart,
    /// Delete to the visual line end, or logical end without layout.
    DeleteToLineEnd,
    /// Move the caret without extending selection.
    Move(Movement),
    /// Move the selection head while keeping the anchor fixed (Shift+navigation).
    Extend(Movement),
    /// Select the entire document (`0..len`).
    SelectAll,
    /// Select the word around `byte_offset`.
    SelectWordAt(usize),
    /// Select the logical line containing `byte_offset` (or entire buffer in single-line mode).
    SelectLineAt(usize),
    /// Undo the most recent edit transaction.
    Undo,
    /// Redo the most recently undone edit transaction.
    Redo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Char,
    Word {
        anchor_start: usize,
        anchor_end: usize,
    },
    Line {
        anchor_start: usize,
        anchor_end: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompositionOrigin {
    affinity: Affinity,
    selection_before: Selection,
    replaced_text: String,
    offset: usize,
}

/// Shared single-line and multi-line text editor state.
#[derive(Debug, Clone)]
pub struct EditorState {
    /// Underlying text buffer with revision tracking.
    pub buffer: TextBuffer,
    /// Current directional selection (UTF-8 byte offsets).
    pub selection: Selection,
    /// Caret visual affinity at soft-wrap boundaries.
    pub affinity: Affinity,
    /// Preserved horizontal coordinate across consecutive vertical arrow/page movements.
    pub preferred_x: Option<f32>,
    /// Active IME preedit composition, if any.
    pub composition: Option<Composition>,
    /// Bounded undo/redo transaction history.
    pub history: History,
    /// Whether newlines are allowed (`false` strips `\r` and `\n`).
    pub multiline: bool,
    drag_mode: Option<DragMode>,
    composition_origin: Option<CompositionOrigin>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::new(false)
    }
}

impl EditorState {
    /// Creates an empty `EditorState` in single-line (`multiline = false`) or multi-line mode.
    #[must_use]
    pub fn new(multiline: bool) -> Self {
        Self {
            buffer: TextBuffer::new(),
            selection: Selection::caret(0),
            affinity: Affinity::Downstream,
            preferred_x: None,
            composition: None,
            history: History::new(),
            multiline,
            drag_mode: None,
            composition_origin: None,
        }
    }

    /// Creates a single-line `EditorState` initialized with `text` (newlines stripped)
    /// and the caret placed at the end.
    #[must_use]
    pub fn single_line(text: impl Into<String>) -> Self {
        let sanitized = sanitize_for_mode(&text.into(), false);
        let len = sanitized.len();
        Self {
            buffer: TextBuffer::from_text(sanitized),
            selection: Selection::caret(len),
            affinity: Affinity::Downstream,
            preferred_x: None,
            composition: None,
            history: History::new(),
            multiline: false,
            drag_mode: None,
            composition_origin: None,
        }
    }

    /// Creates a multi-line `EditorState` initialized with `text` and the caret placed at the end.
    #[must_use]
    pub fn multiline(text: impl Into<String>) -> Self {
        let text = text.into();
        let len = text.len();
        Self {
            buffer: TextBuffer::from_text(text),
            selection: Selection::caret(len),
            affinity: Affinity::Downstream,
            preferred_x: None,
            composition: None,
            history: History::new(),
            multiline: true,
            drag_mode: None,
            composition_origin: None,
        }
    }

    /// Returns the full buffer text.
    #[must_use]
    pub fn text(&self) -> &str {
        self.buffer.as_str()
    }

    /// Returns the currently selected text slice (empty if selection is collapsed).
    #[must_use]
    pub fn selected_text(&self) -> &str {
        let r = self.selection.range();
        let start = self.buffer.clamp_offset(r.start);
        let end = self.buffer.clamp_offset(r.end).max(start);
        &self.buffer.as_str()[start..end]
    }

    /// Returns the active caret's [`TextPosition`] (`head` + `affinity`).
    #[must_use]
    pub const fn caret_position(&self) -> TextPosition {
        TextPosition::new(self.selection.head, self.affinity)
    }

    /// Returns the committed document text and UTF-8 byte selection range, excluding any
    /// transient marked IME preedit text currently in the buffer.
    #[must_use]
    pub fn committed_document(&self) -> (std::borrow::Cow<'_, str>, Range<usize>) {
        let text = self.buffer.as_str();
        if let (Some(comp), Some(origin)) = (&self.composition, &self.composition_origin) {
            if let (Some(prefix), Some(suffix)) =
                (text.get(..comp.range.start), text.get(comp.range.end..))
            {
                let mut committed =
                    String::with_capacity(prefix.len() + origin.replaced_text.len() + suffix.len());
                committed.push_str(prefix);
                committed.push_str(&origin.replaced_text);
                committed.push_str(suffix);
                let sel = origin.selection_before.range();
                if committed.get(sel.clone()).is_some() {
                    return (std::borrow::Cow::Owned(committed), sel);
                }
            }
        }
        (std::borrow::Cow::Borrowed(text), self.selection.range())
    }

    /// Applies an [`Edit`] command, optionally using `layout` for visual line navigation
    /// and `preferred_x` tracking.
    ///
    /// Returns `true` if either the buffer or selection changed.
    pub fn apply(&mut self, edit: Edit, layout: Option<&TextLayout>) -> bool {
        self.clamp_selection();
        if self.composition.is_some() && matches!(edit, Edit::Undo | Edit::Redo) {
            self.cancel_composition();
            return true;
        }
        self.finish_preedit();
        match edit {
            Edit::Insert(text) => self.apply_insert(&text, None),
            Edit::Replace(range, text) => self.apply_replace(range, &text, EditKind::Replace),
            Edit::DeleteBackward => self.delete_backward(),
            Edit::DeleteForward => self.delete_to(|e, at| e.local_point(at, next_grapheme)),
            Edit::DeleteWordBackward => self.delete_to(|e, at| e.local_point(at, prev_word)),
            Edit::DeleteWordForward => self.delete_to(|e, at| e.local_point(at, next_word)),
            Edit::DeleteToLineStart => self.delete_to(|e, at| {
                e.compute_movement_target(at, Movement::LineStart, layout)
                    .byte
            }),
            Edit::DeleteToLineEnd => self.delete_to(|e, at| {
                e.compute_movement_target(at, Movement::LineEnd, layout)
                    .byte
            }),
            Edit::Move(movement) => self.apply_move(movement, false, layout),
            Edit::Extend(movement) => self.apply_move(movement, true, layout),
            Edit::SelectAll => {
                self.history.break_coalescing();
                self.preferred_x = None;
                let next = Selection::new(0, self.buffer.len());
                let changed = self.selection != next;
                self.selection = next;
                self.affinity = Affinity::Downstream;
                changed
            }
            Edit::SelectWordAt(offset) => {
                self.history.break_coalescing();
                self.preferred_x = None;
                let range = self.local_range(offset, word_range_at);
                let next = Selection::new(range.start, range.end);
                let changed = self.selection != next;
                self.selection = next;
                self.affinity = Affinity::Downstream;
                changed
            }
            Edit::SelectLineAt(offset) => {
                self.history.break_coalescing();
                self.preferred_x = None;
                let range = if self.multiline {
                    self.line_at(offset)
                } else {
                    0..self.buffer.len()
                };
                let next = Selection::new(range.start, range.end);
                let changed = self.selection != next;
                self.selection = next;
                self.affinity = Affinity::Downstream;
                changed
            }
            Edit::Undo => {
                if let Some((restored, affinity)) = self.history.undo_at(&mut self.buffer) {
                    self.selection = restored;
                    self.clamp_selection();
                    self.affinity = affinity;
                    self.preferred_x = None;
                    true
                } else {
                    false
                }
            }
            Edit::Redo => {
                if let Some((restored, affinity)) = self.history.redo_at(&mut self.buffer) {
                    self.selection = restored;
                    self.clamp_selection();
                    self.affinity = affinity;
                    self.preferred_x = None;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Handles a primary pointer press at `point` in `layout`-local coordinates.
    ///
    /// - `click_count == 1`: place caret (or extend selection when `extend` is `true`) and start char drag.
    /// - `click_count == 2`: select word under cursor and start word-granular drag.
    /// - `click_count >= 3`: select line (or entire buffer in single-line mode) and start line-granular drag.
    pub fn pointer_down(
        &mut self,
        point: Point,
        click_count: u8,
        extend: bool,
        layout: &TextLayout,
    ) {
        self.finish_preedit();
        self.clamp_selection();
        self.history.break_coalescing();
        self.preferred_x = None;
        let pos = layout.hit_test(point);

        match click_count {
            0 | 1 => {
                if extend {
                    self.selection.head = pos.byte;
                } else {
                    self.selection = Selection::caret(pos.byte);
                }
                self.affinity = pos.affinity;
                self.drag_mode = Some(DragMode::Char);
            }
            2 => {
                let word = self.local_range(pos.byte, word_range_at);
                self.selection = Selection::new(word.start, word.end);
                self.affinity = Affinity::Downstream;
                self.drag_mode = Some(DragMode::Word {
                    anchor_start: word.start,
                    anchor_end: word.end,
                });
            }
            _ => {
                let line = if self.multiline {
                    self.line_at(pos.byte)
                } else {
                    0..self.buffer.len()
                };
                self.selection = Selection::new(line.start, line.end);
                self.affinity = Affinity::Downstream;
                self.drag_mode = Some(DragMode::Line {
                    anchor_start: line.start,
                    anchor_end: line.end,
                });
            }
        }
    }

    /// Updates the active drag selection as the pointer moves to `point`.
    pub fn pointer_drag(&mut self, point: Point, layout: &TextLayout) {
        self.finish_preedit();
        self.clamp_selection();
        self.preferred_x = None;
        let pos = layout.hit_test(point);

        match self.drag_mode.unwrap_or(DragMode::Char) {
            DragMode::Char => {
                self.selection.head = pos.byte;
                self.affinity = pos.affinity;
            }
            DragMode::Word {
                anchor_start,
                anchor_end,
            } => {
                let word = self.local_range(pos.byte, word_range_at);
                if word.start < anchor_start {
                    self.selection = Selection::new(anchor_end, word.start);
                } else {
                    self.selection = Selection::new(anchor_start, word.end.max(anchor_end));
                }
                self.affinity = Affinity::Downstream;
            }
            DragMode::Line {
                anchor_start,
                anchor_end,
            } => {
                let line = if self.multiline {
                    self.line_at(pos.byte)
                } else {
                    0..self.buffer.len()
                };
                if line.start < anchor_start {
                    self.selection = Selection::new(anchor_end, line.start);
                } else {
                    self.selection = Selection::new(anchor_start, line.end.max(anchor_end));
                }
                self.affinity = Affinity::Downstream;
            }
        }
    }

    /// Ends the active pointer drag gesture.
    pub fn pointer_up(&mut self) {
        self.drag_mode = None;
    }

    /// Copies the currently selected text to `clipboard`.
    ///
    /// Returns `Ok(false)` without modifying `clipboard` when selection is collapsed.
    pub fn copy(&self, clipboard: &mut dyn Clipboard) -> Result<bool, ClipboardError> {
        if self.selection.is_collapsed() {
            return Ok(false);
        }
        clipboard.write_text(self.selected_text())?;
        Ok(true)
    }

    /// Copies the currently selected text to `clipboard` and deletes it as a distinct undo step.
    ///
    /// Returns `Ok(false)` when selection is collapsed.
    pub fn cut(&mut self, clipboard: &mut dyn Clipboard) -> Result<bool, ClipboardError> {
        self.clamp_selection();
        if self.selection.is_collapsed() {
            return Ok(false);
        }
        // The write may fail. Only turn marked text into a history entry once it succeeds.
        clipboard.write_text(self.selected_text())?;
        self.finish_preedit();
        let range = self.selection.range();
        let _ = self.apply_replace(range, "", EditKind::Delete);
        Ok(true)
    }

    /// Reads text from `clipboard` and inserts it at the caret (replacing any active selection)
    /// as a distinct non-coalesced undo transaction.
    pub fn paste(&mut self, clipboard: &mut dyn Clipboard) -> Result<bool, ClipboardError> {
        let Some(text) = clipboard.read_text()? else {
            return Ok(false);
        };
        Ok(self.paste_text(&text))
    }

    /// Inserts `text` as a distinct non-coalesced paste transaction.
    pub fn paste_text(&mut self, text: &str) -> bool {
        self.finish_preedit();
        self.clamp_selection();
        let kind = if self.selection.is_collapsed() {
            EditKind::Insert
        } else {
            EditKind::Replace
        };
        self.apply_insert(text, Some(kind))
    }

    /// Applies native marked-text events. Replacement offsets address the visible document.
    /// End accepts outstanding marked text. Cancel restores the original selection.
    pub fn handle_ime(&mut self, event: &ImeEvent) {
        self.pointer_up();
        match event {
            ImeEvent::Start => self.history.break_coalescing(),
            ImeEvent::Cancel => self.cancel_composition(),
            ImeEvent::End => self.finish_preedit(),
            ImeEvent::Preedit {
                text,
                selection,
                replacement,
            } => {
                self.prepare_replacement(replacement.clone());
                self.set_composition(text, selection.clone());
            }
            ImeEvent::Commit { text, replacement } => {
                self.prepare_replacement(replacement.clone());
                self.commit_composition(text);
            }
        }
    }

    fn prepare_replacement(&mut self, replacement: Option<Range<usize>>) {
        let Some(mut r) = replacement else { return };
        if let Some(mark) = &self.composition {
            if mark.range == r {
                return;
            }
            // Translate displayed offsets past the transient text before restoring it.
            if let Some(origin) = &self.composition_origin {
                let map = |b: usize, end: bool| {
                    if b < mark.range.start {
                        b
                    } else if b >= mark.range.end {
                        (b - mark.range.end)
                            .saturating_add(origin.offset + origin.replaced_text.len())
                    } else if end {
                        origin.offset + origin.replaced_text.len()
                    } else {
                        origin.offset
                    }
                };
                r = map(r.start, false)..map(r.end, true);
            }
            self.cancel_composition();
        }
        // Stage the replacement without first deleting the original bytes. The
        // following preedit or commit then advances the buffer by a single revision.
        let start = self.local_point(r.start, clamp_to_grapheme_boundary);
        let end = self
            .local_point(r.end, clamp_to_grapheme_boundary)
            .max(start);
        self.composition_origin = Some(CompositionOrigin {
            affinity: self.affinity,
            selection_before: self.selection,
            replaced_text: self.buffer.slice(start..end).into_owned(),
            offset: start,
        });
        self.composition = Some(Composition {
            range: start..end,
            selection: None,
        });
    }

    // Ordinary edits and pointer hits refer to the displayed document. Keep those bytes
    // stable and close the IME transaction before computing any new edit range.
    pub(crate) fn finish_preedit(&mut self) {
        if let Some(mark) = &self.composition {
            let text = self.buffer.slice(mark.range.clone()).into_owned();
            let selection = self.selection;
            self.commit_composition(&text);
            self.selection = selection;
        }
    }

    /// Starts or updates an IME preedit composition without pushing intermediate undo entries.
    pub fn set_composition(&mut self, preedit: &str, selection: Option<Range<usize>>) {
        self.clamp_selection();
        let sanitized = sanitize_for_mode(preedit, self.multiline);
        let relative = |byte| {
            let byte = clamp_to_grapheme_boundary(preedit, byte);
            if self.multiline {
                byte
            } else {
                sanitize_for_mode(&preedit[..byte], false).len()
            }
        };
        let selection = selection.map(|r| relative(r.start)..relative(r.end));
        let previous = self.composition.take();
        let range = previous
            .as_ref()
            .map_or_else(|| self.selection.range(), |c| c.range.clone());
        let start = range.start;
        let end = start + sanitized.len();
        let replaced = self.buffer.replace_range(range, &sanitized);
        if previous.is_none() {
            self.composition_origin = Some(CompositionOrigin {
                affinity: self.affinity,
                selection_before: self.selection,
                replaced_text: replaced,
                offset: start,
            });
        }
        self.selection = selection.as_ref().map_or(Selection::caret(end), |r| {
            Selection::new(start + r.start, start + r.end)
        });
        self.composition = Some(Composition {
            range: start..end,
            selection,
        });
        self.affinity = Affinity::Downstream;
        self.stay_with_letter_before();
        self.preferred_x = None;
    }

    /// Commits the active IME composition (or inserts `committed` if no composition was active)
    /// as a single undoable transaction.
    pub fn commit_composition(&mut self, committed: &str) {
        self.clamp_selection();
        let sanitized = sanitize_for_mode(committed, self.multiline);

        if let (Some(comp), Some(origin)) =
            (self.composition.take(), self.composition_origin.take())
        {
            let _ = self.buffer.replace_range(comp.range, &sanitized);
            let caret = origin.offset + sanitized.len();
            let sel_after = Selection::caret(caret);
            let kind = if origin.replaced_text.is_empty() {
                EditKind::Insert
            } else {
                EditKind::Replace
            };
            self.selection = sel_after;
            self.affinity = Affinity::Downstream;
            self.stay_with_letter_before();
            if !origin.replaced_text.is_empty() || !sanitized.is_empty() {
                self.history.push_at(
                    Transaction {
                        offset: origin.offset,
                        removed: origin.replaced_text,
                        inserted: sanitized,
                        selection_before: origin.selection_before,
                        selection_after: sel_after,
                        kind,
                    },
                    origin.affinity,
                    self.affinity,
                );
            }
            self.preferred_x = None;
        } else {
            let _ = self.paste_text(&sanitized);
        }
    }

    /// Cancels an active IME composition, restoring the buffer and selection to their pre-preedit state.
    pub fn cancel_composition(&mut self) {
        if let (Some(comp), Some(origin)) =
            (self.composition.take(), self.composition_origin.take())
        {
            let _ = self.buffer.replace_range(comp.range, &origin.replaced_text);
            self.selection = origin.selection_before;
            self.clamp_selection();
            self.affinity = origin.affinity;
            self.preferred_x = None;
        } else {
            self.composition = None;
            self.composition_origin = None;
        }
    }

    fn apply_insert(&mut self, text: &str, forced_kind: Option<EditKind>) -> bool {
        let sanitized = sanitize_for_mode(text, self.multiline);
        if sanitized.is_empty() && self.selection.is_collapsed() {
            return false;
        }
        let kind = match forced_kind {
            Some(k) => k,
            None => {
                if !self.selection.is_collapsed() {
                    EditKind::Replace
                } else if grapheme_count(&sanitized) == 1
                    && sanitized != "\n"
                    && sanitized != "\r\n"
                {
                    EditKind::Typing
                } else {
                    EditKind::Insert
                }
            }
        };
        let range = self.selection.range();
        self.apply_replace(range, &sanitized, kind)
    }

    fn apply_replace(&mut self, range: Range<usize>, replacement: &str, kind: EditKind) -> bool {
        let sanitized = sanitize_for_mode(replacement, self.multiline);
        let start = self.local_point(range.start, clamp_to_grapheme_boundary);
        let end = self
            .local_point(range.end, clamp_to_grapheme_boundary)
            .max(start);

        let sel_before = self.selection;
        let removed = self.buffer.replace_range(start..end, &sanitized);
        if removed == sanitized && sel_before == Selection::caret(start + sanitized.len()) {
            return false;
        }

        let sel_after = Selection::caret(start + sanitized.len());
        let before = self.affinity;
        self.selection = sel_after;
        self.affinity = Affinity::Downstream;
        if sel_after.head > start || sel_before.head > start {
            self.stay_with_letter_before();
        }
        self.history.push_at(
            Transaction {
                offset: start,
                removed,
                inserted: sanitized,
                selection_before: sel_before,
                selection_after: sel_after,
                kind,
            },
            before,
            self.affinity,
        );
        self.preferred_x = None;
        true
    }

    /// Whether the paragraph at `offset` runs from right to left.
    fn runs_left(&self, offset: usize) -> bool {
        if !self.buffer.may_run_left() {
            return false;
        }
        let line = self.line_at(offset);
        bidi::direction(&self.buffer.slice(line)).is_rtl()
    }

    /// Where two directions meet, the caret belongs to the letter that was typed or that is left
    /// before a deleted one. Elsewhere there is only one place for it.
    fn stay_with_letter_before(&mut self) {
        if !self.buffer.may_run_left() {
            return;
        }
        let line = self.line_at(self.selection.head);
        if bidi::has_rtl(&self.buffer.slice(line)) {
            self.affinity = Affinity::Upstream;
        }
    }

    fn delete_backward(&mut self) -> bool {
        let head = self.selection.head;
        if self.selection.is_collapsed() {
            let start = self.local_point(head, prev_grapheme);
            let rest = self.local_point(head, backspace);
            if rest > start {
                let rest = self.buffer.slice(start..rest).into_owned();
                return self.apply_replace(start..head, &rest, EditKind::Delete);
            }
        }
        self.delete_to(|e, at| e.local_point(at, prev_grapheme))
    }

    fn delete_to(&mut self, target: impl FnOnce(&mut Self, usize) -> usize) -> bool {
        let mut range = self.selection.range();
        if range.is_empty() {
            let head = self.selection.head;
            let target = target(self, head);
            if target == head {
                return false;
            }
            range = head.min(target)..head.max(target);
        }
        self.apply_replace(range, "", EditKind::Delete)
    }

    fn apply_move(
        &mut self,
        movement: Movement,
        extend: bool,
        layout: Option<&TextLayout>,
    ) -> bool {
        self.history.break_coalescing();
        let old_sel = self.selection;
        let old_aff = self.affinity;

        // Unshifted Left/Right collapse a non-empty selection to its start/end without stepping further.
        if !extend && !self.selection.is_collapsed() {
            if let Movement::Left | Movement::Right = movement {
                let pos = self.selection_edge(movement == Movement::Right, layout);
                self.selection = Selection::caret(pos.byte);
                self.affinity = pos.affinity;
                self.preferred_x = None;
                return self.selection != old_sel || self.affinity != old_aff;
            }
        }

        let is_vertical = matches!(
            movement,
            Movement::Up | Movement::Down | Movement::PageUp(_) | Movement::PageDown(_)
        );
        if !is_vertical {
            self.preferred_x = None;
        }

        let base_offset = if extend || self.selection.is_collapsed() {
            self.selection.head
        } else {
            match movement {
                Movement::Up | Movement::PageUp(_) => self.selection.start(),
                Movement::Down | Movement::PageDown(_) => self.selection.end(),
                _ => self.selection.head,
            }
        };

        let target = self.compute_movement_target(base_offset, movement, layout);

        if extend {
            self.selection.head = target.byte;
        } else {
            self.selection = Selection::caret(target.byte);
        }
        self.affinity = target.affinity;

        self.selection != old_sel || self.affinity != old_aff
    }

    /// The left or right end of the selection as the eyes see it.
    fn selection_edge(&self, right: bool, layout: Option<&TextLayout>) -> TextPosition {
        let range = self.selection.range();
        let mixed = self.buffer.may_run_left() && {
            let line = self.line_at(range.start);
            bidi::has_rtl(&self.buffer.slice(line.start..line.end.max(range.end)))
        };
        if !mixed {
            return TextPosition::at(if right { range.end } else { range.start });
        }
        let start = TextPosition::at(range.start);
        let end = TextPosition::new(range.end, Affinity::Upstream);
        let places = layout.map(|l| [l.caret_rect(start, 0.), l.caret_rect(end, 0.)]);
        let end_is_right = match places {
            Some([a, b]) if a.y == b.y => b.x >= a.x,
            _ => !self.runs_left(range.start),
        };
        if right == end_is_right { end } else { start }
    }

    fn compute_movement_target(
        &mut self,
        origin: usize,
        movement: Movement,
        layout: Option<&TextLayout>,
    ) -> TextPosition {
        let len = self.buffer.len();
        match movement {
            Movement::Left | Movement::Right => {
                let right = movement == Movement::Right;
                let from = TextPosition::new(origin, self.affinity);
                if let Some(target) = layout.and_then(|l| l.step(from, right)) {
                    return target;
                }
                let onward = right != (layout.is_none() && self.runs_left(origin));
                let step = if onward { next_grapheme } else { prev_grapheme };
                TextPosition::at(self.local_point(origin, step))
            }
            Movement::WordLeft | Movement::WordRight => {
                let rtl = self.runs_left(origin);
                if (movement == Movement::WordRight) == rtl {
                    TextPosition::at(self.local_point(origin, prev_word))
                } else {
                    let end = self.local_point(origin, next_word);
                    TextPosition::new(
                        end,
                        if rtl {
                            Affinity::Upstream
                        } else {
                            Affinity::Downstream
                        },
                    )
                }
            }
            Movement::LineLeft | Movement::LineRight => {
                let onward = (movement == Movement::LineRight) != self.runs_left(origin);
                let edge = if onward {
                    Movement::LineEnd
                } else {
                    Movement::LineStart
                };
                self.compute_movement_target(origin, edge, layout)
            }
            Movement::DocStart => TextPosition::at(0),
            Movement::DocEnd => TextPosition::at(len),
            Movement::LineStart => {
                if let Some(layout) = layout {
                    let line_idx =
                        layout.line_index_for_position(TextPosition::new(origin, self.affinity));
                    let start = layout.lines.get(line_idx).map_or(0, |l| l.range.start);
                    TextPosition::new(start, Affinity::Downstream)
                } else {
                    TextPosition::at(self.line_at(origin).start)
                }
            }
            Movement::LineEnd => {
                if let Some(layout) = layout {
                    let line_idx =
                        layout.line_index_for_position(TextPosition::new(origin, self.affinity));
                    if let Some(line) = layout.lines.get(line_idx) {
                        let aff = if line.is_soft_wrapped {
                            Affinity::Upstream
                        } else {
                            Affinity::Downstream
                        };
                        TextPosition::new(line.range.end, aff)
                    } else {
                        TextPosition::at(len)
                    }
                } else {
                    TextPosition::at(self.line_at(origin).end)
                }
            }
            Movement::Up => self.move_vertical(origin, -1, layout),
            Movement::Down => self.move_vertical(origin, 1, layout),
            Movement::PageUp(lines) => {
                let delta = -isize::try_from(lines.max(1)).unwrap_or(isize::MAX);
                self.move_vertical(origin, delta, layout)
            }
            Movement::PageDown(lines) => {
                let delta = isize::try_from(lines.max(1)).unwrap_or(isize::MAX);
                self.move_vertical(origin, delta, layout)
            }
        }
    }

    fn move_vertical(
        &mut self,
        origin: usize,
        delta_lines: isize,
        layout: Option<&TextLayout>,
    ) -> TextPosition {
        if let Some(layout) = layout {
            let cur_pos = TextPosition::new(origin, self.affinity);
            let cur_line = layout.line_index_for_position(cur_pos);
            let pref_x = match self.preferred_x {
                Some(x) => x,
                None => {
                    let x = layout.caret_rect(cur_pos, 1.0).x;
                    self.preferred_x = Some(x);
                    x
                }
            };

            let last_line = layout.lines.len().saturating_sub(1);
            if delta_lines < 0 && cur_line == 0 {
                return TextPosition::new(0, Affinity::Downstream);
            }
            if delta_lines > 0 && cur_line >= last_line {
                return TextPosition::new(self.buffer.len(), Affinity::Downstream);
            }

            let target_line_idx = if delta_lines < 0 {
                cur_line.saturating_sub(delta_lines.unsigned_abs())
            } else {
                cur_line.saturating_add(delta_lines as usize).min(last_line)
            };

            if let Some(target_line) = layout.lines.get(target_line_idx) {
                return layout.hit_test(Point::new(pref_x, target_line.bounds.center().y));
            }
            return cur_pos;
        }

        // Fallback vertical movement over logical lines when no `TextLayout` is supplied.
        // Work on a window of rows around `origin`, wide enough to reach the target line.
        let reach = delta_lines.unsigned_abs() + 1;
        let row = self.buffer.row_of(origin);
        let base = self.buffer.line_start(row.saturating_sub(reach));
        let window_end = self.buffer.line_end(row.saturating_add(reach));
        let window = self.buffer.slice(base..window_end);
        let text: &str = &window;
        let origin = origin.clamp(base, window_end) - base;
        let cur_range = line_range_at(text, origin);
        let target_col = grapheme_count(&text[cur_range.start..origin]);

        let mut logical_lines = Vec::new();
        let mut cursor = 0;
        loop {
            let r = line_range_at(text, cursor);
            let end = r.end;
            logical_lines.push(r);
            if end >= text.len() {
                break;
            }
            cursor = next_grapheme(text, end);
            if cursor >= text.len() {
                // Trailing newline creates an empty final line.
                logical_lines.push(text.len()..text.len());
                break;
            }
        }

        let cur_idx = logical_lines
            .iter()
            .position(|r| origin >= r.start && origin <= r.end)
            .unwrap_or(0);
        let last_idx = logical_lines.len().saturating_sub(1);

        if delta_lines < 0 && cur_idx == 0 {
            return TextPosition::at(0);
        }
        if delta_lines > 0 && cur_idx >= last_idx {
            return TextPosition::at(base + text.len());
        }

        let target_idx = if delta_lines < 0 {
            cur_idx.saturating_sub(delta_lines.unsigned_abs())
        } else {
            cur_idx.saturating_add(delta_lines as usize).min(last_idx)
        };
        let target_range = &logical_lines[target_idx];
        let mut byte = target_range.start;
        for _ in 0..target_col {
            if byte >= target_range.end {
                break;
            }
            byte = next_grapheme(text, byte).min(target_range.end);
        }
        TextPosition::at(base + byte)
    }

    fn clamp_selection(&mut self) {
        self.selection.anchor = self.local_point(self.selection.anchor, clamp_to_grapheme_boundary);
        self.selection.head = self.local_point(self.selection.head, clamp_to_grapheme_boundary);
    }

    /// The logical line around `offset`, by [`line_range_at`].
    fn line_at(&self, offset: usize) -> Range<usize> {
        let offset = offset.min(self.buffer.len());
        let row = self.buffer.row_of(offset);
        let start = self.buffer.line_start(row);
        // With the line feed, so that an offset between the two bytes of a line end is seen.
        let end = self.buffer.line_end(row).max(offset) + 1;
        let line = line_range_at(&self.buffer.slice(start..end), offset - start);
        start + line.start..start + line.end
    }

    /// Runs a segmentation function over the text around `offset`, and over more of it as long as
    /// the result touches an end that is not one of the document. The cost follows the words
    /// there, not the document and not the line, which can be a whole file by itself.
    fn local_range(&self, offset: usize, f: impl Fn(&str, usize) -> Range<usize>) -> Range<usize> {
        let len = self.buffer.len();
        let offset = offset.min(len);
        let mut reach = 64;
        loop {
            reach *= 4;
            let start = self.buffer.clamp_offset(offset.saturating_sub(reach));
            let end = self.buffer.clamp_offset(offset + reach);
            let window = self.buffer.slice(start..end);
            // Not from the middle of a letter with its marks, or of a pair of flags.
            let safe = if start == 0 {
                Some(0)
            } else {
                first_break(&window).filter(|at| start + at <= offset)
            };
            let Some(safe) = safe else { continue };
            let (start, window) = (start + safe, &window[safe..]);
            let r = f(window, offset - start);
            let touches = (r.start == 0 && start > 0) || (r.end >= window.len() && end < len);
            if !touches {
                return start + r.start..start + r.end;
            }
        }
    }

    fn local_point(&self, offset: usize, f: fn(&str, usize) -> usize) -> usize {
        let point = |text: &str, at| {
            let found = f(text, at);
            found..found
        };
        self.local_range(offset, point).start
    }
}

fn sanitize_for_mode(s: &str, multiline: bool) -> String {
    if multiline {
        s.to_string()
    } else {
        s.chars().filter(|&c| c != '\n' && c != '\r').collect()
    }
}
