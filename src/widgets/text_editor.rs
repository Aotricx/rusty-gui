//! Wrapped multi-line editor and keyboard commands shared with single-line fields.

use crate::input::Os;
use crate::text::{Edit, Movement};
use crate::{Key, Modifiers};

/// Word-wrapped editor with vertical scrolling, selection and undo history.
///
/// Tab moves on to the next control, as in every form. For text that needs tab characters use
/// [`with_tab_characters`](super::textbox::TextField::with_tab_characters).
pub type TextEditor = super::textbox::TextField<true>;

/// The older editing keys of Windows and Linux as the shortcut that does the same: `Shift+Insert`
/// pastes, `Ctrl+Insert` copies, `Shift+Delete` cuts and `Ctrl+Y` does again. Any other press, and
/// every press on macOS, stays what it is.
pub(super) fn older_key(key: Key, m: Modifiers, os: Os) -> (Key, Modifiers) {
    if os == Os::MacOs || m.alt || m.meta || m.shift == m.ctrl {
        return (key, m);
    }
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    let shifted = Modifiers {
        shift: true,
        ..ctrl
    };
    match key {
        Key::INSERT if m.shift => (Key::Character('v'), ctrl),
        Key::INSERT => (Key::Character('c'), ctrl),
        Key::Delete if m.shift => (Key::Character('x'), ctrl),
        Key::Character('y' | 'Y') if m.ctrl => (Key::Character('z'), shifted),
        _ => (key, m),
    }
}

pub(super) fn command(key: Key, m: Modifiers, multiline: bool, page: usize) -> Option<Edit> {
    use Movement::*;
    let shortcut = m.meta || m.ctrl;
    // Words move with Option on macOS and with Control elsewhere (Alt too). A page in a browser
    // hears Command as both Control and Meta, and Command moves to the ends of the line.
    let by_word = m.alt || (!cfg!(target_os = "macos") && m.ctrl && !m.meta);
    let movement = match key {
        Key::ArrowLeft if by_word => WordLeft,
        Key::ArrowRight if by_word => WordRight,
        Key::ArrowLeft if shortcut => LineLeft,
        Key::ArrowRight if shortcut => LineRight,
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
    fn the_older_editing_keys_work_outside_macos() {
        let of = |shift, ctrl| Modifiers {
            shift,
            ctrl,
            ..Modifiers::default()
        };
        let (shift, ctrl) = (of(true, false), of(false, true));
        for (key, m, want) in [
            (Key::INSERT, shift, (Key::Character('v'), ctrl)),
            (Key::INSERT, ctrl, (Key::Character('c'), ctrl)),
            (Key::Delete, shift, (Key::Character('x'), ctrl)),
            (
                Key::Character('y'),
                ctrl,
                (Key::Character('z'), of(true, true)),
            ),
            (Key::Delete, ctrl, (Key::Delete, ctrl)),
            (Key::Character('Y'), shift, (Key::Character('Y'), shift)),
        ] {
            for os in [Os::Windows, Os::Linux] {
                assert_eq!(older_key(key, m, os), want, "{key:?} {m:?}");
            }
            assert_eq!(older_key(key, m, Os::MacOs), (key, m));
        }
    }

    #[test]
    fn arrows_move_by_the_platforms_units() {
        let none = Modifiers::default();
        let mac = cfg!(target_os = "macos");
        let edit = |key, m| command(key, m, false, 1);
        let ctrl = Modifiers { ctrl: true, ..none };
        let (left, right) = if mac {
            (Movement::LineLeft, Movement::LineRight)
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
        // A browser on a Mac says Command with both.
        for ctrl in [false, true] {
            let meta = Modifiers {
                meta: true,
                ctrl,
                ..none
            };
            assert_eq!(
                edit(Key::ArrowRight, meta),
                Some(Edit::Move(Movement::LineRight))
            );
        }
        assert_eq!(edit(Key::Home, ctrl), Some(Edit::Move(Movement::DocStart)));
    }
}
