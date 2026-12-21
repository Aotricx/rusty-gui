//! Wrapped multi-line editor and keyboard commands shared with single-line fields.

use crate::text::{Edit, Movement};
use crate::{Key, Modifiers};

/// Word-wrapped editor with vertical scrolling, selection and undo history.
/// Use Tab to insert a tab, or Shift+Tab to move focus in a containing form.
pub type TextEditor = super::textbox::TextField<true>;

pub(super) fn command(key: Key, m: Modifiers, multiline: bool, page: usize) -> Option<Edit> {
    use Movement::*;
    let shortcut = m.meta || m.ctrl;
    // Words move with Option on macOS and with Control elsewhere (Alt too).
    let by_word = m.alt || (!cfg!(target_os = "macos") && m.ctrl);
    let movement = match key {
        Key::ArrowLeft if by_word => WordLeft,
        Key::ArrowRight if by_word => WordRight,
        Key::ArrowLeft if shortcut => LineStart,
        Key::ArrowRight if shortcut => LineEnd,
        Key::ArrowLeft => Left,
        Key::ArrowRight => Right,
        Key::Home if shortcut => DocStart,
        Key::End if shortcut => DocEnd,
        Key::Home => LineStart,
        Key::End => LineEnd,
        Key::Backspace if m.meta => return Some(Edit::DeleteToLineStart),
        Key::Delete if m.meta => return Some(Edit::DeleteToLineEnd),
        Key::Delete if m.alt || m.ctrl => return Some(Edit::DeleteWordForward),
        Key::Backspace if m.alt || m.ctrl => return Some(Edit::DeleteWordBackward),
        Key::Backspace => return Some(Edit::DeleteBackward),
        Key::Delete => return Some(Edit::DeleteForward),
        _ if !multiline => return None,
        Key::ArrowUp if shortcut => DocStart,
        Key::ArrowDown if shortcut => DocEnd,
        // AppKit function-key characters. Alt+arrows also work on hosts
        // that don't expose distinct logical Page Up / Page Down keys.
        Key::PageUp | Key::Character('\u{f72c}') => PageUp(page),
        Key::PageDown | Key::Character('\u{f72d}') => PageDown(page),
        Key::ArrowUp if m.alt => PageUp(page),
        Key::ArrowDown if m.alt => PageDown(page),
        Key::ArrowUp => Up,
        Key::ArrowDown => Down,
        Key::Enter => return Some(Edit::Insert("\n".into())),
        Key::Tab if !m.shift && !shortcut => return Some(Edit::Insert("\t".into())),
        _ => return None,
    };
    Some(if m.shift {
        Edit::Extend(movement)
    } else {
        Edit::Move(movement)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_move_by_the_platforms_units() {
        let none = Modifiers::default();
        let mac = cfg!(target_os = "macos");
        let edit = |key, m| command(key, m, false, 1);
        let ctrl = Modifiers { ctrl: true, ..none };
        let (left, right) = if mac {
            (Movement::LineStart, Movement::LineEnd)
        } else {
            (Movement::WordLeft, Movement::WordRight)
        };
        assert_eq!(edit(Key::ArrowLeft, ctrl), Some(Edit::Move(left)));
        assert_eq!(edit(Key::ArrowRight, ctrl), Some(Edit::Move(right)));
        let alt = Modifiers { alt: true, ..none };
        assert_eq!(
            edit(Key::ArrowLeft, alt),
            Some(Edit::Move(Movement::WordLeft))
        );
        let meta = Modifiers { meta: true, ..none };
        assert_eq!(
            edit(Key::ArrowRight, meta),
            Some(Edit::Move(Movement::LineEnd))
        );
        assert_eq!(edit(Key::Home, ctrl), Some(Edit::Move(Movement::DocStart)));
    }
}
