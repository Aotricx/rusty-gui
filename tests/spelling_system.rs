//! The spelling checker of this computer, where it has one with English words.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{AccessRole, Event, TextEditor, Theme, Widget, spelling};
use std::time::{Duration, Instant};

/// Asks again until `ready` has something, for a minute at most.
fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = ready() {
            return found;
        }
        assert!(Instant::now() < until, "the checker does not answer");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_system_finds_misspelled_words_and_suggests_the_right_one() {
    spelling::use_system_checker();
    let text = "Please recieve the ünique adress tomorrow.";
    let widget = TextEditor::new().with_value(text);
    let id = widget.id();
    let mut host = HeadlessHost::new(widget, Theme::default_light(), 480, 160, 1., false);
    host.focused = Some(id);
    host.layout();
    if !wait(spelling::is_available) {
        // Like a bare Linux: nothing is underlined, and nothing waits for ever.
        assert!(std::env::var_os("SPELLING_REQUIRED").is_none());
        eprintln!("not run: this computer has no dictionary");
        return;
    }
    let (word, bounds) = wait(|| {
        host.dispatch(&Event::Tick { dt_ms: 5. });
        let layout = host.layout();
        let words = layout.semantics.as_ref()?.misspelled.clone();
        let names: Vec<_> = words.iter().map(|w| &text[w.range.clone()]).collect();
        let found = names.contains(&"recieve") && names.contains(&"adress");
        assert!(!names.contains(&"Please") && !names.contains(&"tomorrow"));
        found.then(|| (words[0].clone(), layout.bounds))
    });
    let part = word.parts[0].center();
    let pos = rusty_gui::Point::new(bounds.x + part.x, bounds.y + part.y);
    host.dispatch(&Event::ContextMenu { pos });
    let rows = wait(|| {
        host.dispatch(&Event::Tick { dt_ms: 5. });
        let tree = host.accessibility_tree();
        let rows = tree
            .iter()
            .filter(|n| n.access_role == AccessRole::MenuItem);
        let rows: Vec<_> = rows.map(|n| n.label.clone()).collect();
        (!rows.is_empty()).then_some(rows)
    });
    assert!(rows.contains(&"receive".to_owned()), "{rows:?}");
}
