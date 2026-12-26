//! What people type, as the web page and the phones send it, into every editor. The page is held to
//! the same table by `web_host.mjs`.
#![allow(clippy::expect_used)]
use rusty_gui::{
    ipc::{JsonValue, parse_json},
    platform::{headless::HeadlessHost, portable::PortableHost},
    *,
};

fn editors() -> [(&'static str, Box<dyn Widget>); 4] {
    [
        ("TextBox", Box::new(TextBox::new())),
        ("TextEditor", Box::new(TextEditor::new())),
        ("RichTextEditor", Box::new(RichTextEditor::new())),
        (
            "CodeEditor",
            Box::new(CodeEditor::new("", syntax::Lang::Plain)),
        ),
    ]
}

/// An editor above a second field.
struct Page(PortableHost<Column>, WidgetId, WidgetId);

impl Page {
    fn new(editor: Box<dyn Widget>) -> Self {
        let other = TextBox::new();
        let ids = (editor.id(), other.id());
        let page = Column::new().push(editor).push(other);
        let mut app = PortableHost::new(page, Theme::default_light());
        app.resize(390., 700., 3., true);
        app.event(15, 0., 0., 0., 0., 0);
        app.frame();
        let mut page = Self(app, ids.0, ids.1);
        page.tap(ids.0);
        page
    }
    fn send(&mut self, kind: i32, text: &str, [x, y, mods]: [f32; 3]) {
        let app = &mut self.0;
        app.buffer(text.len()).copy_from_slice(text.as_bytes());
        app.event(kind, x, y, 0., 0., mods as i32);
        app.frame();
    }
    fn node(&mut self, id: WidgetId) -> AccessibilityNode {
        let tree = self.0.host.accessibility_tree();
        tree.find(id).expect("the field").clone()
    }
    fn tap(&mut self, id: WidgetId) {
        let at = self.node(id).bounds.center();
        for kind in [2, 3] {
            self.send(kind, "", [at.x, at.y, 0.]);
        }
    }
    fn text(&mut self, id: WidgetId) -> String {
        match self.node(id).value {
            Some(AccessValue::Text(text)) => text,
            _ => String::new(),
        }
    }
}

#[test]
fn every_editor_ends_with_what_was_typed() {
    let table = parse_json(include_str!("fixtures/editing.json")).expect("the table");
    let mut wrong = vec![];
    for trace in table.as_array().expect("traces") {
        let part = |key| trace.get(key).and_then(JsonValue::as_str);
        let start = part("start").expect("a text");
        for (name, editor) in editors() {
            let mut page = Page::new(editor);
            let (editor, other) = (page.1, page.2);
            page.send(9, start, [0.; 3]);
            for step in trace.get("send").and_then(JsonValue::as_array).expect("it") {
                let number = |i| step.index(i).and_then(JsonValue::as_f64).unwrap_or(0.) as f32;
                let text = step.index(1).and_then(JsonValue::as_str).unwrap_or("");
                match step.index(0).and_then(JsonValue::as_str) {
                    Some("other") => page.tap(other),
                    Some(_) => page.tap(editor),
                    None => page.send(number(0) as i32, text, [number(2), number(3), number(4)]),
                }
            }
            let mut found = (page.text(editor), page.text(other), None);
            let at = trace.get("at").and_then(JsonValue::as_array);
            let at = at.map(|at| at.iter().filter_map(JsonValue::as_i64).collect::<Vec<_>>());
            if at.is_some() {
                let place = page.0.document().map(|d| d.1);
                found.2 = place.map(|r| vec![r.start as i64, r.end as i64]);
            }
            let (text, second) = (part("text").expect("a text"), part("other").unwrap_or(""));
            let expected = (text.to_owned(), second.to_owned(), at);
            if found != expected {
                let what = part("name").expect("a name");
                wrong.push(format!("{name}: {what}: {found:?}, not {expected:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Press and hold on a Mac, or a word converted again, composes in place of what stands there.
#[test]
fn a_composition_in_place_of_a_letter_never_shows_both() {
    let mut wrong = vec![];
    for (end, expected) in [
        (Event::FocusLost, "aéc"),
        (Event::Ime(ImeEvent::Cancel), "abc!"),
        (
            Event::Ime(ImeEvent::Commit {
                text: "é".into(),
                replacement: None,
            }),
            "aéc",
        ),
    ] {
        for (name, editor) in editors() {
            let id = editor.id();
            let mut h = HeadlessHost::new(editor, Theme::default_dark(), 300, 200, 1., false);
            h.focused = Some(id);
            h.layout();
            h.dispatch(&Event::TextInput("abc".into()));
            h.dispatch(&Event::Ime(ImeEvent::Start));
            h.dispatch(&Event::Ime(ImeEvent::Preedit {
                text: "é".into(),
                selection: None,
                replacement: Some(1..2),
            }));
            h.dispatch(&end);
            if expected.ends_with('!') {
                // The caret is back where it was.
                h.dispatch(&Event::TextInput("!".into()));
            }
            h.layout();
            let tree = h.accessibility_tree();
            let value = tree.find(id).and_then(|n| n.value.clone());
            if value != Some(AccessValue::Text(expected.into())) {
                wrong.push(format!("{name}: {end:?}: {value:?}, not {expected}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn cut_keeps_the_selection_when_the_clipboard_is_busy() {
    struct Busy;
    impl clipboard::Clipboard for Busy {
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError::Failed("busy".into()))
        }
    }
    let fields: [Box<dyn Widget>; 2] = [
        Box::new(CodeEditor::new("draft", syntax::Lang::Plain).with_clipboard(Busy)),
        Box::new(
            RichTextEditor::new()
                .with_markdown("draft")
                .with_clipboard(Busy),
        ),
    ];
    let mut values = Vec::new();
    for field in fields {
        let id = field.id();
        let mut h = HeadlessHost::new(field, Theme::default_dark(), 320, 200, 2., true);
        h.focused = Some(id);
        h.layout();
        for ch in ['a', 'x'] {
            h.dispatch(&Event::KeyDown {
                key: Key::Character(ch),
                modifiers: Modifiers {
                    meta: cfg!(target_os = "macos"),
                    ctrl: !cfg!(target_os = "macos"),
                    ..Default::default()
                },
                keypad: false,
            });
        }
        let tree = h.accessibility_tree();
        let node = tree.find(id).expect("the focused editor");
        values.push((node.value.clone(), node.text_selection.clone()));
    }
    let draft = Some(AccessValue::Text("draft".into()));
    assert_eq!(values, vec![(draft, Some(0..5)); 2]);
}

/// Whoever holds Backspace too long gets all of it back, and what was done before that too.
#[test]
fn undo_brings_back_everything_a_held_key_deleted() {
    let command = if cfg!(target_os = "macos") { 8. } else { 2. };
    let message = "a letter to Ada ".repeat(20);
    let message = message.trim_end();
    let mut wrong = vec![];
    for key in ["Backspace", "Delete"] {
        for (name, editor) in editors() {
            let mut page = Page::new(editor);
            let id = page.1;
            page.send(9, message, [0.; 3]);
            page.send(9, "!", [0.; 3]);
            // Home would stop at the start of the wrapped line.
            let back = if key == "Delete" {
                message.len() + 1
            } else {
                0
            };
            for _ in 0..back {
                page.send(7, "ArrowLeft", [0.; 3]);
            }
            for _ in 0..=message.len() {
                page.send(7, key, [0.; 3]);
            }
            assert_eq!(page.text(id), "");
            page.send(7, "z", [0., 0., command]);
            let back = page.text(id);
            // All of it, and not also what was typed before.
            if back != format!("{message}!") {
                wrong.push(format!("{name}, {key}: {} letters", back.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
