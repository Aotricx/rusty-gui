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
    let start = text.get(..range.start)?.encode_utf16().count();
    Some(start..start + text.get(range)?.encode_utf16().count())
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
    /// Abandon an active composition once, including on focus loss.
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
thread_local! {
    static PORTABLE: std::cell::RefCell<Option<Option<(crate::WidgetId, Document)>>> = const { std::cell::RefCell::new(None) };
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
}

/// The caret `query` answers with, and whether it stands in a field with a secret.
#[cfg(target_os = "linux")]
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
    if text.len() > 65536 {
        return;
    }
    PORTABLE.with_borrow_mut(|slot| {
        if let Some(out) = slot {
            *out = utf8_to_utf16(text, selection).map(|range| (id, (text.to_owned(), range)));
        }
    });
}

pub(crate) fn query_editor(query: impl FnOnce()) -> Option<(crate::WidgetId, Document)> {
    let prev = PORTABLE.replace(Some(None));
    query();
    PORTABLE.replace(prev).flatten()
}
