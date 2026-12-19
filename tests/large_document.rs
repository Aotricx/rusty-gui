//! Large-document editing must stay logarithmic: these would time out with `String` storage.
use rusty_gui::text::{Edit, EditorState, Movement, Selection, TextBuffer};
use std::time::{Duration, Instant};

/// String storage needs ~6 s (release) for the buffer test; the rope needs ~0.25 s.
const LIMIT: Duration = if cfg!(debug_assertions) {
    Duration::from_secs(40)
} else {
    Duration::from_secs(2)
};

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn big_text(bytes: usize) -> String {
    let mut s = String::with_capacity(bytes + 64);
    let mut i = 0;
    while s.len() < bytes {
        s.push_str(&format!("line {i}: the quick brown fox é jumps over\n"));
        i += 1;
    }
    s
}

#[test]
fn five_megabyte_buffer_survives_ten_thousand_random_edits() {
    let text = big_text(5 * 1024 * 1024);
    let mut buf = TextBuffer::from_text(text.clone());
    let lines = buf.line_count();
    let mut model_len = text.len();
    let mut r = Rng(7);
    let t = Instant::now();
    for i in 0..10_000 {
        let at = buf.clamp_offset(r.below(model_len + 1));
        if i % 3 == 0 {
            let end = buf.clamp_offset((at + r.below(20)).min(model_len));
            model_len -= buf.remove_range(at..end).len();
        } else {
            buf.insert_str(at, "xyz\n");
            model_len += 4;
        }
        // Line and range queries stay cheap too.
        let row = buf.row_of(at.min(buf.len()));
        assert!(buf.line(row).len() <= buf.len());
    }
    eprintln!("buffer edits: {:?}", t.elapsed());
    assert!(buf.line_count() > lines / 2);
    assert_eq!(buf.len(), model_len);
    assert!(t.elapsed() < LIMIT, "10k edits took {:?}", t.elapsed());
}

#[test]
fn editor_typing_and_navigation_in_a_large_document_stay_local() {
    let text = big_text(5 * 1024 * 1024);
    let len = text.len();
    let mut ed = EditorState::multiline(text);
    ed.selection = Selection::caret(len / 2);
    let t = Instant::now();
    for i in 0..2_000 {
        ed.apply(Edit::Insert("a".into()), None);
        if i % 10 == 0 {
            ed.apply(Edit::Move(Movement::WordLeft), None);
            ed.apply(Edit::Move(Movement::Down), None);
            ed.apply(Edit::DeleteBackward, None);
        }
    }
    for _ in 0..200 {
        ed.apply(Edit::Undo, None);
    }
    eprintln!("editor ops: {:?}", t.elapsed());
    assert!(t.elapsed() < LIMIT, "editor ops took {:?}", t.elapsed());
}
