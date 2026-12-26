//! Text interpretation shared by native hosts and deterministic tests.
use crate::{Event, ImeEvent, Key, Modifiers};
use std::ops::Range;

/// Filter native control and function-key codes without suppressing Option or dead keys.
#[must_use]
pub fn committed_text(mods: Modifiers, text: &str) -> Option<String> {
    if mods.meta || mods.ctrl {
        return None;
    }
    let printable: String = text
        .chars()
        .filter(|c| !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c))
        .collect();
    (!printable.is_empty()).then_some(printable)
}

/// Whether to offer this Command equivalent to the focused editor before the application menu.
#[must_use]
pub fn editing_shortcut(key: Key, mods: Modifiers) -> bool {
    mods.meta
        && !mods.alt
        && !mods.ctrl
        && matches!(key, Key::Character(c) if "acvxz".contains(c.to_ascii_lowercase()))
}

/// Convert UTF-16 code units to byte offsets, rejecting reversed ranges and split surrogate pairs.
#[must_use]
pub fn utf16_to_utf8(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    fn offset(s: &str, mut units: usize) -> Option<usize> {
        for (i, c) in s.char_indices() {
            if units == 0 {
                return Some(i);
            }
            units = units.checked_sub(c.len_utf16())?;
        }
        (units == 0).then_some(s.len())
    }
    let start = offset(text, range.start)?;
    Some(start..start + offset(&text[start..], range.end.checked_sub(range.start)?)?)
}

/// Convert a valid UTF-8 byte range to UTF-16 code units.
#[must_use]
pub fn utf8_to_utf16(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    // A whole document is counted at every key, so by its bytes: each character has one that does
    // not continue another, and those of four bytes are pairs.
    let units = |text: &str| -> usize {
        let count = |b: &u8| usize::from(*b & 0xC0 != 0x80) + usize::from(*b >= 0xF0);
        text.as_bytes().iter().map(count).sum()
    };
    let start = units(text.get(..range.start)?);
    Some(start..start + units(text.get(range)?))
}

/// Marked text belonging to one input context. Only native insertion callbacks commit text.
#[derive(Default, Debug)]
pub struct Composition {
    marked: Option<String>,
    selection: Option<Range<usize>>,
}

impl Composition {
    /// Current marked string, if any.
    pub fn marked(&self) -> Option<&str> {
        self.marked.as_deref()
    }
    /// Selection within the marked text, in UTF-16 units.
    pub fn selection(&self) -> Option<Range<usize>> {
        self.selection.clone()
    }
    /// Update preedit. The selection uses native UTF-16 units, the document replacement uses bytes.
    pub fn mark(
        &mut self,
        text: String,
        selection: Option<Range<usize>>,
        replacement: Option<Range<usize>>,
    ) -> Vec<Event> {
        if text.is_empty() {
            return self.cancel();
        }
        let mut events = Vec::with_capacity(2);
        if self.marked.is_none() {
            events.push(Event::Ime(ImeEvent::Start));
        }
        let bytes = selection.clone().and_then(|s| utf16_to_utf8(&text, s));
        self.selection = selection.filter(|_| bytes.is_some());
        self.marked = Some(text.clone());
        events.push(Event::Ime(ImeEvent::Preedit {
            text,
            selection: bytes,
            replacement,
        }));
        events
    }
    /// Deliver ordinary typing as TextInput and explicit replacements or marked commits as IME.
    pub fn insert(&mut self, text: String, replacement: Option<Range<usize>>) -> Vec<Event> {
        let active = self.marked.take().is_some();
        self.selection = None;
        if !active && replacement.is_none() {
            return vec![Event::TextInput(text)];
        }
        let mut events = vec![Event::Ime(ImeEvent::Commit { text, replacement })];
        if active {
            events.push(Event::Ime(ImeEvent::End));
        }
        events
    }
    /// AppKit unmarking accepts the current preedit without inserting it twice.
    pub fn unmark(&mut self) -> Vec<Event> {
        if let Some(text) = self.marked.clone() {
            self.insert(text, None)
        } else {
            Vec::new()
        }
    }
    /// Abandon an active composition once. Who goes elsewhere keeps the text: see [`Self::unmark`].
    pub fn cancel(&mut self) -> Vec<Event> {
        self.selection = None;
        if self.marked.take().is_some() {
            vec![Event::Ime(ImeEvent::Cancel)]
        } else {
            Vec::new()
        }
    }
}

type Document = (String, Range<usize>);

/// What a person types into a field, by which the keyboard of a phone chooses its keys and whether it
/// corrects words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextKind {
    /// Names, searches and other short text. Nothing is changed on its own.
    #[default]
    Plain,
    /// Sentences. The keyboard corrects words and begins them with a capital.
    Prose,
    /// Sentences in a field where Enter sends. The Return key of an on-screen keyboard, which has no
    /// Shift for it, begins a new line.
    Message,
    /// Code, commands and keys, which nothing may change or remember.
    Code,
    /// A password. Set by [`set_ime_secret`].
    Secret,
    /// An email address.
    Email,
    /// A web address.
    Address,
    /// Digits.
    Number,
    /// A code from a message, which the phone offers to fill in.
    OneTimeCode,
}

/// What the focused field shares with the keyboard of a phone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorPart {
    pub id: crate::WidgetId,
    /// The text around the caret, or all of it when it is short.
    pub text: String,
    /// The selection in `text`, in UTF-16 units.
    pub selection: Range<usize>,
    /// Where `text` begins in the document, in bytes.
    pub base: usize,
}

/// A keyboard reads some sentences around the caret, never a whole file.
const SHARED: usize = 8192;

/// The part of `text` around the selection that is shared. It begins at `before` as long as that is
/// near, so that typing doesn't move it.
fn shared_part(text: &str, sel: &Range<usize>, before: usize) -> Range<usize> {
    if text.len() <= SHARED {
        return 0..text.len();
    }
    let floor = |mut at: usize| {
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let near = before <= sel.start && sel.start - before < SHARED && text.is_char_boundary(before);
    let start = if near && (before == 0 || sel.start - before > SHARED / 16) {
        before
    } else {
        let at = floor(sel.start.saturating_sub(SHARED / 2));
        let line = text.as_bytes()[at..sel.start]
            .iter()
            .position(|b| *b == b'\n');
        if at == 0 {
            0
        } else {
            line.map_or(at, |n| at + n + 1)
        }
    };
    let last = floor(
        sel.end
            .min(sel.start.saturating_add(SHARED))
            .min(text.len()),
    );
    let rest = &text.as_bytes()[last..floor((last + SHARED / 2).min(text.len()))];
    // To the end of the line, which typing doesn't move out of the part either.
    let line = rest.iter().position(|b| *b == b'\n');
    start
        ..last
            + line.unwrap_or(if last + rest.len() == text.len() {
                rest.len()
            } else {
                0
            })
}

thread_local! {
    static PORTABLE: std::cell::RefCell<Option<Option<EditorPart>>> = const { std::cell::RefCell::new(None) };
    static BASE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static KIND: std::cell::Cell<Option<TextKind>> = const { std::cell::Cell::new(None) };
    static EDITOR: std::cell::Cell<Option<Option<crate::WidgetId>>> = const { std::cell::Cell::new(None) };
    static DOCUMENT: std::cell::RefCell<Option<Option<Document>>> = const { std::cell::RefCell::new(None) };
    static SECRET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Supply committed text and a UTF-8 selection while answering Widget::ime_cursor_rect.
/// Only the current native query can receive this data. Never supply secure field contents.
pub fn set_ime_document(text: &str, selection: Range<usize>) {
    DOCUMENT.with_borrow_mut(|slot| {
        if let Some(out) = slot {
            *out = text
                .get(selection.clone())
                .map(|_| (text.to_owned(), selection));
        }
    });
}

#[cfg(target_os = "macos")]
pub(crate) fn query_document(query: impl FnOnce()) -> Option<Document> {
    let prev = DOCUMENT.replace(Some(None));
    query();
    DOCUMENT.replace(prev).flatten()
}

/// Say while answering `Widget::ime_cursor_rect` that the field holds a secret. Input methods,
/// which remember words and show them beside the caret, are then kept out of it.
pub fn set_ime_secret() {
    SECRET.set(true);
    KIND.set(Some(TextKind::Secret));
}

/// Say while answering `Widget::ime_cursor_rect` what is typed here. The last word counts, so a
/// widget that stands around an editor says it after asking that editor. A field that neither says
/// it nor shares its text is treated as a secret on a phone.
pub fn set_ime_kind(kind: TextKind) {
    KIND.set(Some(kind));
}

/// The caret `query` answers with, and whether it stands in a field with a secret.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn query_caret(
    query: impl FnOnce() -> Option<crate::Rect>,
) -> Option<(crate::Rect, bool)> {
    SECRET.set(false);
    let caret = query();
    caret.map(|caret| (caret, SECRET.take()))
}

/// The text editor that would receive typing. `query` calls Widget::ime_cursor_rect.
pub(crate) fn focused_editor(query: impl FnOnce()) -> Option<crate::WidgetId> {
    let prev = EDITOR.replace(Some(None));
    query();
    EDITOR.replace(prev).flatten()
}

/// Name the editor answering Widget::ime_cursor_rect by its accessibility node. A widget that
/// stands in for the editor inside it does this last.
pub(crate) fn note_editor(id: crate::WidgetId) {
    if EDITOR.get().is_some() {
        EDITOR.set(Some(Some(id)));
    }
}

/// Supply text only while responding to the corresponding input query.
pub(crate) fn set_editor_document(id: crate::WidgetId, text: &str, selection: Range<usize>) {
    note_editor(id);
    set_ime_document(text, selection.clone());
    PORTABLE.with_borrow_mut(|slot| {
        let Some(out) = slot else { return };
        *out = text.get(selection.clone()).and_then(|_| {
            let part = shared_part(text, &selection, BASE.get());
            let to = |at: usize| at.clamp(part.start, part.end) - part.start;
            let shared = &text[part.clone()];
            Some(EditorPart {
                id,
                selection: utf8_to_utf16(shared, to(selection.start)..to(selection.end))?,
                text: shared.to_owned(),
                base: part.start,
            })
        });
    });
}

/// What the focused editor shares and what is typed there. `base` is where the part shared last
/// began.
pub(crate) fn query_editor(
    base: usize,
    query: impl FnOnce(),
) -> (Option<EditorPart>, Option<TextKind>) {
    let prev = PORTABLE.replace(Some(None));
    BASE.set(base);
    KIND.set(None);
    query();
    let part = PORTABLE.replace(prev).flatten();
    let kind = KIND.take().or(part.as_ref().map(|_| TextKind::Plain));
    (part, kind)
}

#[cfg(test)]
mod shared {
    use super::*;

    #[test]
    fn a_keyboard_reads_the_text_around_the_caret_of_a_long_file() {
        let mut text = "zażółć gęślą jaźń\n".repeat(20_000);
        let mut at = text.len() / 2 + 1;
        while !text.is_char_boundary(at) {
            at += 1;
        }
        let first = shared_part(&text, &(at..at), 0);
        assert!(first.len() < 2 * SHARED && first.start < at && first.end >= at);
        assert_eq!(text.as_bytes()[first.start - 1], b'\n');
        // Typing leaves the part where it is.
        text.insert_str(at, "word");
        let next = shared_part(&text, &(at + 4..at + 4), first.start);
        assert_eq!(next, first.start..first.end + 4);
        // Everything selected still gives a part.
        let all = shared_part(&text, &(0..text.len()), next.start);
        assert!(all.start == 0 && all.len() < 2 * SHARED && text.is_char_boundary(all.end));
    }
}
