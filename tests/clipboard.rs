//! Integration tests for `Clipboard`, `MemoryClipboard`, `SystemClipboard`,
//! and cut/copy/paste round-trips through `EditorState`.

use rusty_gui::clipboard::{Clipboard, MemoryClipboard, SystemClipboard};
use rusty_gui::text::{Edit, EditorState, Selection};

#[test]
fn memory_clipboard_read_write_overwrite_and_clear() {
    let mut cb = MemoryClipboard::new();
    assert_eq!(cb.read_text().expect("read empty"), None);

    cb.write_text("first value").expect("write first");
    assert_eq!(
        cb.read_text().expect("read first"),
        Some("first value".to_string())
    );

    cb.write_text("second value 🚀").expect("overwrite");
    assert_eq!(
        cb.read_text().expect("read second"),
        Some("second value 🚀".to_string())
    );

    cb.clear();
    assert_eq!(cb.read_text().expect("read cleared"), None);
}

#[test]
fn editor_cut_copy_paste_round_trip_with_memory_clipboard() {
    let mut cb = MemoryClipboard::new();
    let mut editor = EditorState::multiline("hello world\nsecond line");

    // Copy with collapsed selection does nothing and does not clobber clipboard.
    editor.selection = Selection::caret(0);
    assert!(!editor.copy(&mut cb).expect("copy empty"));
    assert_eq!(cb.read_text().expect("still empty"), None);

    // Copy "world".
    editor.selection = Selection::new(6, 11);
    assert!(editor.copy(&mut cb).expect("copy selection"));
    assert_eq!(cb.read_text().expect("copied"), Some("world".to_string()));
    assert_eq!(editor.text(), "hello world\nsecond line");

    // Cut "second" (reversed selection).
    editor.selection = Selection::new(18, 12);
    assert!(editor.cut(&mut cb).expect("cut selection"));
    assert_eq!(cb.read_text().expect("cut"), Some("second".to_string()));
    assert_eq!(editor.text(), "hello world\n line");
    assert_eq!(editor.selection, Selection::caret(12));

    // Paste at start of buffer (replaces "hello").
    editor.selection = Selection::new(0, 5);
    assert!(editor.paste(&mut cb).expect("paste selection"));
    assert_eq!(editor.text(), "second world\n line");
    assert_eq!(editor.selection, Selection::caret(6));

    // Paste is a distinct undo step: Undo restores "hello" with its selection.
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "hello world\n line");
    assert_eq!(editor.selection, Selection::new(0, 5));

    // Second Undo restores the cut text and its reversed selection.
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "hello world\nsecond line");
    assert_eq!(editor.selection, Selection::new(18, 12));
}

#[test]
fn paste_into_single_line_editor_strips_newlines() {
    let mut cb = MemoryClipboard::with_text("line1\nline2\r\nline3");
    let mut editor = EditorState::single_line("prefix ");

    assert!(
        editor
            .paste(&mut cb)
            .expect("paste multiline into single line")
    );
    assert_eq!(editor.text(), "prefix line1line2line3");
}

#[test]
fn paste_never_coalesces_with_prior_typing_and_empty_paste_is_noop() {
    let mut empty_cb = MemoryClipboard::new();
    let mut editor = EditorState::single_line("");
    for ch in ["a", "b"] {
        editor.apply(Edit::Insert(ch.to_string()), None);
    }
    let rev_before = editor.buffer.revision();
    assert!(!editor.paste(&mut empty_cb).expect("paste empty"));
    assert_eq!(editor.buffer.revision(), rev_before);

    // Even a single-character paste remains a distinct undo transaction from prior typing.
    let mut cb = MemoryClipboard::with_text("c");
    assert_eq!(cb.as_deref(), Some("c"));
    assert!(editor.paste(&mut cb).expect("paste single char"));
    assert_eq!(editor.text(), "abc");
    assert_eq!(editor.history.undo_len(), 2);

    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "ab");
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "");
}

#[test]
fn system_clipboard_constructs_and_reads_safely() {
    let mut sys = SystemClipboard::new();
    // On macOS we only perform a non-destructive read so tests never clobber the user's clipboard.
    let _ = sys.read_text();

    #[cfg(not(target_os = "macos"))]
    {
        // The system clipboard is real on X11 and Windows; with no display it reports
        // `Unavailable` instead of pretending.
        match sys.write_text("fallback test") {
            Ok(()) => assert_eq!(
                sys.read_text().expect("read back"),
                Some("fallback test".to_string())
            ),
            Err(e) => assert!(
                matches!(e, rusty_gui::ClipboardError::Unavailable(_)),
                "{e:?}"
            ),
        }
    }
}
