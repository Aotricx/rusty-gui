//! vttest-style conformance: recorded byte streams (`tests/fixtures/terminal/*.vt`) replayed
//! into a terminal and compared with their expected grids (`*.grid`: `cols rows`, `@x y`
//! cursor, then one line per row). Every fixture is replayed whole and in odd-sized chunks.
use rusty_gui::terminal::TerminalState;
use std::fs;
use std::path::PathBuf;

#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn fixtures() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/terminal");
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "vt"))
        .collect();
    v.sort();
    v
}

#[test]
fn recorded_streams_produce_the_expected_grids() {
    let all = fixtures();
    assert!(all.len() >= 10, "fixtures missing");
    for path in all {
        let stream = fs::read(&path).unwrap();
        let expected = fs::read_to_string(path.with_extension("grid")).unwrap();
        let mut it = expected.lines();
        let size: Vec<usize> = it
            .next()
            .unwrap()
            .split(' ')
            .map(|n| n.parse().unwrap())
            .collect();
        let cursor: Vec<usize> = it.next().unwrap()[1..]
            .split(' ')
            .map(|n| n.parse().unwrap())
            .collect();
        let want: Vec<&str> = it.collect();
        for chunk in [stream.len().max(1), 1, 3, 7] {
            let mut t = TerminalState::new(size[0], size[1]);
            for part in stream.chunks(chunk) {
                t.feed_bytes(part);
            }
            let got: Vec<String> = (0..t.rows()).map(|r| t.line_text(r)).collect();
            assert_eq!(got, want, "{} (chunk {chunk})", path.display());
            assert_eq!(
                t.cursor(),
                (cursor[0], cursor[1]),
                "{} cursor (chunk {chunk})",
                path.display()
            );
        }
    }
}

#[test]
fn claude_code_style_session_negotiates_modes_and_replies() {
    let stream = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/terminal/claude_code_ink_redraw.vt"),
    )
    .unwrap();
    let mut t = TerminalState::new(30, 8);
    t.feed_bytes(&stream);
    assert!(t.modes().bracketed_paste && t.modes().focus_events);
    assert!(!t.is_synchronized());
    assert_eq!(String::from_utf8(t.take_responses()).unwrap(), "\x1b[?0u");
}
