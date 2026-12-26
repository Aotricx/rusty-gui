//! Misspelled words while a person types, with a checker that knows a few words.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::spelling::{self, Checker};
use rusty_gui::{
    AccessAction, AccessRole, Event, EventResponse, Key, LayoutNode, Modifiers, MouseButton, Point,
    Rect, RichTextEditor, TextBox, TextEditor, TextKind, Theme, Widget, WidgetId, audit_tree,
};
use std::ops::Range;

/// Knows what it was told. Everything with `x` in it is misspelled.
struct Words(Vec<String>);
impl Checker for Words {
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let mut at = 0;
        for word in text.split(|c: char| !c.is_alphanumeric()) {
            if word.contains('x') && !self.0.iter().any(|w| w == word) {
                found.push(at..at + word.len());
            }
            at += word.len();
            at += text[at..].chars().next().map_or(0, char::len_utf8);
        }
        found
    }
    fn suggestions(&mut self, text: &str, word: Range<usize>) -> Vec<String> {
        let word = &text[word];
        if word == "xxx" {
            return Vec::new();
        }
        vec![word.replace('x', ""), word.replace('x', "s")]
    }
    fn learn(&mut self, word: &str) {
        self.0.push(word.into());
    }
    fn ignore(&mut self, word: &str) {
        self.learn(word);
    }
}

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    spelling::use_checker(Words(Vec::new()));
    let id = widget.id();
    let mut host = HeadlessHost::new(widget, Theme::default_light(), 360, 240, 2., false);
    host.focused = Some(id);
    host.layout();
    host
}
fn find(node: &LayoutNode, id: WidgetId) -> Option<&LayoutNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find(child, id))
}
/// The underlined words of the widget and where they show.
fn marked<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<(String, Point)> {
    let layout = host.layout();
    let node = find(&layout, host.widget.id()).expect("the field is there");
    let semantics = node.semantics.as_ref().expect("a field says what it is");
    let Some(rusty_gui::AccessValue::Text(value)) = &semantics.value else {
        panic!("a field has a text");
    };
    let word = |word: &spelling::Misspelling| {
        let place = word.parts[0].center();
        let place = Point::new(node.bounds.x + place.x, node.bounds.y + place.y);
        (value[word.range.clone()].to_owned(), place)
    };
    semantics.misspelled.iter().map(word).collect()
}
fn words<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<String> {
    marked(host).into_iter().map(|(word, _)| word).collect()
}
fn type_text<W: Widget>(host: &mut HeadlessHost<W>, text: &str) {
    for c in text.chars() {
        host.dispatch(&Event::TextInput(c.into()));
        host.layout();
    }
}
fn press<W: Widget>(host: &mut HeadlessHost<W>, key: Key, modifiers: Modifiers) -> EventResponse {
    let keypad = false;
    host.dispatch(&Event::KeyDown {
        key,
        modifiers,
        keypad,
    })
}
fn click<W: Widget>(host: &mut HeadlessHost<W>, pos: Point, button: MouseButton) {
    let modifiers = Modifiers::default();
    host.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    if button == MouseButton::Right {
        host.dispatch(&Event::ContextMenu { pos });
    }
    host.layout();
}
/// The rows of the open menu.
fn menu<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<(String, Point)> {
    let tree = host.accessibility_tree();
    let rows = tree
        .iter()
        .filter(|n| n.access_role == AccessRole::MenuItem);
    rows.map(|n| (n.label.clone(), n.bounds.center())).collect()
}
fn labels<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<String> {
    menu(host).into_iter().map(|(label, _)| label).collect()
}
fn choose<W: Widget>(host: &mut HeadlessHost<W>, label: &str) {
    let rows = menu(host);
    let row = rows.iter().find(|(name, _)| name == label);
    click(host, row.expect("the row is there").1, MouseButton::Left);
}
fn undo() -> (Key, Modifiers) {
    let mac = cfg!(target_os = "macos");
    let modifiers = Modifiers {
        meta: mac,
        ctrl: !mac,
        ..Modifiers::default()
    };
    (Key::Character('z'), modifiers)
}

#[test]
fn a_word_is_underlined_once_it_is_finished() {
    let mut h = host(TextEditor::new());
    type_text(&mut h, "one twxo");
    assert!(words(&mut h).is_empty(), "the word is still being typed");
    type_text(&mut h, " ");
    assert_eq!(words(&mut h), ["twxo"]);
    // Typing goes on without the line going away, also before the word.
    type_text(&mut h, "three");
    assert_eq!(words(&mut h), ["twxo"]);
    h.widget.set_caret(0);
    type_text(&mut h, "zero ");
    assert_eq!(words(&mut h), ["twxo"]);
    // Going back to a word does not hide it, changing it does.
    h.widget.set_caret("zero one twxo".len());
    assert_eq!(words(&mut h), ["twxo"]);
    press(&mut h, Key::Backspace, Modifiers::default());
    assert!(words(&mut h).is_empty());
}

#[test]
fn only_fields_with_sentences_are_checked() {
    let checked =
        |kind, text: &str| words(&mut host(TextBox::new().with_kind(kind).with_value(text)));
    assert_eq!(checked(TextKind::Prose, "a fixld"), ["fixld"]);
    assert_eq!(checked(TextKind::Message, "a fixld"), ["fixld"]);
    for kind in [
        TextKind::Plain,
        TextKind::Code,
        TextKind::Email,
        TextKind::Address,
    ] {
        assert!(checked(kind, "a fixld").is_empty(), "{kind:?}");
    }
    assert_eq!(
        words(&mut host(TextEditor::new().with_value("a fixld"))),
        ["fixld"]
    );
    let mut plain = host(TextBox::new().with_value("a fixld"));
    assert!(words(&mut plain).is_empty());
}

#[test]
fn code_in_a_message_stays_unmarked() {
    let text = "fixld\n```\nlet mxut = 1;\n```\n`mxut` and src/mxut.rs\nlaxt";
    let mut h = host(
        TextEditor::new()
            .with_kind(TextKind::Message)
            .with_value(text),
    );
    assert_eq!(words(&mut h), ["fixld", "laxt"]);
}

#[test]
fn a_page_of_filled_in_fields_is_calm_until_one_is_used() {
    let mut h = host(TextEditor::new().with_value("a fixld"));
    let mut calm = HeadlessHost::new(
        TextEditor::new().with_value("a fixld"),
        Theme::default_light(),
        360,
        240,
        1.,
        false,
    );
    assert!(words(&mut calm).is_empty());
    // One that was used keeps its lines when the person goes on.
    h.focused = None;
    assert_eq!(words(&mut h), ["fixld"]);
}

#[test]
fn a_right_click_corrects_the_word_and_undo_takes_it_back_at_once() {
    let mut h = host(TextEditor::new().with_value("one twxo three"));
    let (_, place) = marked(&mut h)[0];
    click(&mut h, place, MouseButton::Right);
    assert_eq!(labels(&mut h), ["two", "twso", "Learn word", "Ignore"]);
    assert_eq!(h.widget.selected_text(), "twxo");
    choose(&mut h, "two");
    assert_eq!(h.widget.value(), "one two three");
    assert!(labels(&mut h).is_empty() && words(&mut h).is_empty());
    let (key, modifiers) = undo();
    press(&mut h, key, modifiers);
    assert_eq!(h.widget.value(), "one twxo three");
}

#[test]
fn the_menu_works_with_the_keyboard_and_leaves_the_text_alone_when_it_closes() {
    let mut h = host(TextEditor::new().with_value("one twxo"));
    assert_eq!(words(&mut h), ["twxo"]);
    press(&mut h, Key::MENU, Modifiers::default());
    assert_eq!(labels(&mut h).len(), 4);
    let focused = h.accessibility_tree().focused().map(|n| n.label.clone());
    assert_eq!(
        focused.as_deref(),
        Some("two"),
        "a screen reader is in the menu"
    );
    press(&mut h, Key::Escape, Modifiers::default());
    assert!(labels(&mut h).is_empty());
    assert_eq!(h.widget.value(), "one twxo");
    // The field still has the keyboard.
    press(&mut h, Key::MENU, Modifiers::default());
    press(&mut h, Key::ArrowDown, Modifiers::default());
    press(&mut h, Key::Enter, Modifiers::default());
    h.layout();
    assert_eq!(h.widget.value(), "one twso");
    type_text(&mut h, "!");
    assert_eq!(h.widget.value(), "one twso!");
}

#[test]
fn the_menu_from_the_keyboard_leaves_the_word_in_sight() {
    // The box of a chat is at the lower edge of the window, so its menu goes up.
    for lines in [0, 8] {
        let text = "\n".repeat(lines) + "one twxo";
        let mut h = host(TextEditor::new().with_value(text));
        let (_, word) = marked(&mut h)[0].clone();
        press(&mut h, Key::MENU, Modifiers::default());
        let tree = h.accessibility_tree();
        let menu = tree.iter().find(|n| n.access_role == AccessRole::Menu);
        let menu = menu.expect("the menu is open").bounds;
        assert!(!menu.contains_half_open(word), "{menu:?} covers {word:?}");
    }
}

#[test]
fn a_learned_and_an_ignored_word_are_right_from_then_on() {
    for choice in ["Learn word", "Ignore"] {
        let mut h = host(TextEditor::new().with_value("twxo and xxx and twxo"));
        assert_eq!(words(&mut h), ["twxo", "xxx", "twxo"]);
        let (_, place) = marked(&mut h)[0];
        click(&mut h, place, MouseButton::Right);
        choose(&mut h, choice);
        assert_eq!(words(&mut h), ["xxx"]);
        let (_, place) = marked(&mut h)[0];
        click(&mut h, place, MouseButton::Right);
        assert_eq!(labels(&mut h)[0], "No suggestions");
        assert_eq!(h.widget.value(), "twxo and xxx and twxo");
    }
}

#[test]
fn a_right_click_beside_a_misspelled_word_is_for_the_application() {
    let mut h = host(TextEditor::new().with_value("one twxo"));
    let (_, place) = marked(&mut h)[0];
    click(
        &mut h,
        Point::new(place.x, place.y + 80.),
        MouseButton::Right,
    );
    assert!(labels(&mut h).is_empty());
}

#[test]
fn assistive_technology_opens_the_menu_and_presses_a_row() {
    let mut h = host(TextEditor::new().with_value("one twxo"));
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::ShowMenu);
    let tree = h.accessibility_tree();
    let row = tree.find_by_name("two").expect("the row is there");
    let row = row.id;
    h.perform_accessibility_action(row, &AccessAction::Press);
    assert_eq!(h.widget.value(), "one two");
}

#[test]
fn a_held_finger_on_the_word_opens_the_menu() {
    use rusty_gui::TouchPhase::{Ended, Started};
    let mut h = host(TextEditor::new().with_value("one twxo"));
    let (_, pos) = marked(&mut h)[0];
    h.render();
    let id = 1;
    h.dispatch(&Event::Touch {
        id,
        phase: Started,
        pos,
    });
    for _ in 0..60 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    h.dispatch(&Event::Touch {
        id,
        phase: Ended,
        pos,
    });
    assert_eq!(labels(&mut h).first().map(String::as_str), Some("two"));
}

#[test]
fn formatted_text_is_checked_except_its_code_and_links() {
    let text = "a fixld\n\n- `mxut` [exmpl](https://example.com) **laxt**\n\n```\nmxut\n```\n";
    let mut h = host(RichTextEditor::new().with_markdown(text));
    assert_eq!(words(&mut h), ["fixld", "laxt"]);
    let (_, place) = marked(&mut h)[1];
    click(&mut h, place, MouseButton::Right);
    choose(&mut h, "last");
    assert_eq!(words(&mut h), ["fixld"]);
    assert!(h.widget.doc().plain_text().contains(" last"));
    let (key, modifiers) = undo();
    press(&mut h, key, modifiers);
    assert_eq!(words(&mut h), ["fixld", "laxt"]);
}

#[test]
fn the_line_and_the_menu_look_right() {
    for (theme, name) in [
        (Theme::default_light(), "light"),
        (Theme::default_dark(), "dark"),
    ] {
        for compact in [false, true] {
            spelling::use_checker(Words(Vec::new()));
            let text =
                "The mexting is txmorrow at nine. Please bring the longx list\nand wrxte back.";
            let widget = TextEditor::new().with_label("Message").with_value(text);
            let id = widget.id();
            let mut h = HeadlessHost::new(widget, theme.clone(), 360, 240, 2., compact);
            h.focused = Some(id);
            assert!(words(&mut h).len() > 3);
            let plain = h.render();
            let (_, place) = marked(&mut h)[1];
            click(&mut h, place, MouseButton::Right);
            let findings = audit_tree(&h.layout(), Rect::new(0., 0., 360., 240.), compact);
            assert!(findings.is_empty(), "{findings:?}");
            let opened = h.render();
            if let Ok(folder) = std::env::var("SPELLING_SHOTS") {
                std::fs::create_dir_all(&folder).expect("makes the folder");
                let file = |what| format!("{folder}/{what}-{name}-{compact}.png");
                rusty_gui::png::write_png(file("line"), &plain).expect("writes");
                rusty_gui::png::write_png(file("menu"), &opened).expect("writes");
            }
        }
    }
}
