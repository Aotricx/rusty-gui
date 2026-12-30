//! Hebrew and Arabic in the widgets a person reads and types in: where the words stand, where the
//! caret goes, what is copied and what a screen reader hears.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../examples/gallery/languages.rs"]
#[allow(dead_code)]
mod languages;
#[path = "../examples/gallery/sheet.rs"]
#[allow(dead_code)]
mod sheet;

use rusty_gui::font::{self, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::richtext::ImageSyntax;
use rusty_gui::scene::Primitive;
use rusty_gui::syntax::Lang;
use rusty_gui::widgets::rich_editor::RichTextEditor;
use rusty_gui::{AccessValue, CodeEditor, MarkdownView, RichText, Terminal, TextSpan};

fn host<W: Widget>(widget: W, w: u32, h: u32) -> HeadlessHost<W> {
    let mut host = HeadlessHost::new(widget, Theme::default_dark(), w, h, 2., false)
        .with_padding(Insets::all(0.));
    host.layout();
    host
}
fn key<W: Widget>(host: &mut HeadlessHost<W>, key: Key, modifiers: Modifiers) {
    host.dispatch(&Event::KeyDown {
        key,
        modifiers,
        keypad: false,
    });
    host.layout();
}
fn write<W: Widget>(host: &mut HeadlessHost<W>, text: &str) {
    for c in text.chars() {
        host.dispatch(&Event::TextInput(c.into()));
        host.layout();
    }
}
fn press<W: Widget>(host: &mut HeadlessHost<W>, from: Point, to: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    host.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    if from != to {
        host.dispatch(&Event::PointerMove(to));
    }
    host.dispatch(&Event::PointerUp {
        pos: to,
        button,
        modifiers,
    });
    host.layout();
}
/// The words of one drawn text without the marks that only steer the order, and its place.
fn drawn<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<(String, Rect)> {
    let scene = host.record_scene();
    let texts = scene
        .commands
        .iter()
        .filter_map(|cmd| match &cmd.primitive {
            Primitive::TextRun(t) => {
                let at = scene.transform_offset(cmd.transform);
                let size = font::with_text_style(t.role, t.slant, || {
                    font::measure_text(&t.text, t.font_size, t.weight)
                });
                let words = t.text.chars().filter(|&c| !steers(c)).collect();
                let (x, y) = (t.origin.x + at.x, t.origin.y + at.y);
                Some((words, Rect::new(x, y, size.width, size.height)))
            }
            _ => None,
        });
    texts.collect()
}
/// Marks of direction and joining, which nobody should ever get with a text.
fn steers(c: char) -> bool {
    matches!(c, '\u{200C}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}
fn place(texts: &[(String, Rect)], words: &str) -> Rect {
    let found = texts.iter().find(|(text, _)| text.contains(words));
    found
        .unwrap_or_else(|| panic!("no {words:?} in {texts:?}"))
        .1
}

#[test]
fn a_field_turns_round_with_its_first_letter() {
    let mut h = host(TextBox::new().with_label("Name"), 300, 32);
    press(&mut h, Point::new(20., 16.), Point::new(20., 16.));
    let empty = h.widget.ime_cursor_rect(&h.context()).unwrap().x;
    assert!(empty < 30.);
    write(&mut h, "ש");
    let one = h.widget.ime_cursor_rect(&h.context()).unwrap().x;
    write(&mut h, "לום");
    let four = h.widget.ime_cursor_rect(&h.context()).unwrap().x;
    // The first letter stands on the right and the next ones go on to its left.
    assert!(one > 260. && four < one - 10., "{one} {four}");
    write(&mut h, " Ada");
    assert_eq!(h.widget.value(), "שלום Ada");
    let words = drawn(&mut h);
    assert!(place(&words, "Ada").right() <= place(&words, "שלום").x + 5.);
    // Left goes on to the left, which is backwards inside of a Latin word and forwards in Hebrew.
    key(&mut h, Key::Home, Modifiers::default());
    assert_eq!(h.widget.caret(), 0);
    key(&mut h, Key::ArrowLeft, Modifiers::default());
    assert_eq!(h.widget.caret(), 1);
    key(&mut h, Key::Backspace, Modifiers::default());
    assert_eq!(h.widget.value(), "לום Ada");
}

#[test]
fn a_long_text_in_a_field_shows_its_beginning_on_the_right_and_its_end_on_the_left() {
    let text = "אחת שתיים שלוש ארבע חמש שש שבע שמונה תשע עשר";
    let mut h = host(TextBox::new().with_label("Name").with_value(text), 160, 32);
    let first = place(&drawn(&mut h), "אחת");
    assert!(first.right() > 140. && first.right() <= 160., "{first:?}");
    press(&mut h, Point::new(80., 16.), Point::new(80., 16.));
    key(&mut h, Key::End, Modifiers::default());
    let caret = h.widget.ime_cursor_rect(&h.context()).unwrap();
    assert!((0. ..30.).contains(&caret.x), "{caret:?}");
    key(&mut h, Key::Home, Modifiers::default());
    let caret = h.widget.ime_cursor_rect(&h.context()).unwrap();
    assert!(caret.x > 130. && caret.x < 160., "{caret:?}");
}

#[test]
fn a_click_puts_the_caret_where_it_lands() {
    let mut h = host(
        TextBox::new().with_label("Name").with_value("שלום"),
        300,
        32,
    );
    let word = place(&drawn(&mut h), "שלום");
    let at = |x: f32| Point::new(x, 16.);
    press(&mut h, at(word.right() + 3.), at(word.right() + 3.));
    assert_eq!(h.widget.caret(), 0);
    press(&mut h, at(word.x - 20.), at(word.x - 20.));
    assert_eq!(h.widget.caret(), 4);
    // A drag over the right half takes the first letters.
    press(&mut h, at(word.right() + 3.), at(word.center().x));
    assert!("שלום".starts_with(h.widget.selected_text()));
    assert!(!h.widget.selected_text().is_empty());
}

#[test]
fn every_paragraph_of_an_editor_begins_on_its_own_side() {
    let mut editor = TextEditor::new().with_label("Letter");
    editor.set_value("first line\nשורה שנייה\nالسطر الثالث");
    let mut h = host(editor, 400, 120);
    let words = drawn(&mut h);
    assert!(place(&words, "first").x < 30.);
    assert!(place(&words, "שורה").right() > 370.);
    assert!(place(&words, "السطر").right() > 370.);
}

#[test]
fn a_selection_over_both_directions_copies_what_was_written() {
    let text = RichText::new([
        TextSpan::new("Say "),
        TextSpan::new("שלום לכולם").weight(FontWeight::Bold),
        TextSpan::new(" to all"),
    ]);
    let mut h = host(text, 400, 40);
    let range = 2.."Say שלום".len();
    h.widget.set_selection(range);
    h.focused = Some(h.widget.id());
    assert_eq!(h.widget.selected_text(), "y שלום");
    // It is seen in two parts, because the rest of the Hebrew stands between them.
    let wash = h.context().theme.palette.selected;
    let scene = h.record_scene();
    let parts = scene
        .commands
        .iter()
        .filter(|cmd| matches!(&cmd.primitive, Primitive::Quad(q) if q.fill == wash));
    assert_eq!(parts.count(), 2);
}

#[test]
fn markdown_puts_markers_bars_and_columns_on_the_right() {
    let source = "1. לחם\n2. חלב\n\n> ציטוט\n\n| פריט | מחיר |\n| --- | --- |\n| לחם טרי | 7 |\n\n- plain item";
    let mut h = host(MarkdownView::new(source), 400, 400);
    let words = drawn(&mut h);
    assert!(place(&words, "1").x > place(&words, "לחם").right());
    assert!(place(&words, "ציטוט").right() > 360.);
    assert!(place(&words, "פריט").x > place(&words, "מחיר").right());
    assert!(place(&words, "7").x < place(&words, "לחם טרי").x);
    // A list in English stays as it was.
    assert!(place(&words, "plain item").x < 60.);
}

#[test]
fn the_arrows_follow_the_eyes_in_the_document_editor() {
    let mut h = host(
        RichTextEditor::new().with_markdown("- שלום\n- end"),
        400,
        120,
    );
    let words = drawn(&mut h);
    let (hebrew, latin) = (place(&words, "שלום"), place(&words, "end"));
    assert!(hebrew.right() > 340. && latin.x < 60.);
    let start = Point::new(hebrew.right() - 1., hebrew.center().y);
    press(&mut h, start, start);
    key(&mut h, Key::ArrowLeft, Modifiers::default());
    write(&mut h, "X");
    let text = h.widget.markdown(ImageSyntax::Markdown);
    assert!(text.contains("שXלום"), "{text}");
}

#[test]
fn code_keeps_its_parts_in_place_around_hebrew() {
    let source = "let a = \"שלום\"; // הערה\n";
    let mut h = host(CodeEditor::new(source, Lang::Rust), 500, 80);
    let words = drawn(&mut h);
    let [text, note] = ["שלום", "הערה"].map(|w| place(&words, w));
    assert!(place(&words, "let").right() <= text.x);
    assert!(text.right() <= place(&words, "//").x && text.right() < note.x);
    // The left edge of the word is its end.
    let end = Point::new(text.x + 1., text.center().y);
    press(&mut h, end, end);
    write(&mut h, "!");
    assert_eq!(h.widget.text(), source.replace("שלום", "שלום!"));
}

#[test]
fn a_terminal_shows_words_in_reading_order_and_copies_what_the_program_wrote() {
    let mut terminal = Terminal::new();
    terminal.feed_bytes("name: שלום\r\n".as_bytes());
    let mut h = host(terminal, 400, 100);
    let words = drawn(&mut h);
    let letter = |c: &str| place(&words, c).x;
    assert!(letter("name") < letter("ם"));
    h.widget.select_all();
    assert!(h.widget.selected_text().starts_with("name: שלום"));
}

#[test]
fn a_screen_reader_gets_the_text_as_it_was_written() {
    for (name, make) in languages::SAMPLES {
        let mut h = host(sheet::Sample(make()), 560, 900);
        for node in h.accessibility_tree().iter() {
            let value = match &node.value {
                Some(AccessValue::Text(text)) => text.as_str(),
                _ => "",
            };
            for text in [node.label.as_str(), value] {
                // Persian writes the mark that keeps two letters apart itself.
                let marks = text.chars().filter(|&c| steers(c) && c != '\u{200C}');
                assert_eq!(marks.count(), 0, "{name}: {text:?}");
            }
        }
    }
    let mut h = host(
        TextBox::new()
            .with_label("Name")
            .with_value("שלום (Ada) 25"),
        300,
        32,
    );
    let tree = h.accessibility_tree();
    let field = tree.find_by_name("Name").unwrap();
    assert!(matches!(&field.value, Some(AccessValue::Text(t)) if t == "שלום (Ada) 25"));
}

#[test]
fn the_pages_are_sound_in_both_themes_and_densities() {
    for (name, make) in languages::SAMPLES {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let width = if compact { 390 } else { 560 };
                let widget = sheet::Sample(make());
                let mut h = HeadlessHost::new(widget, theme.clone(), width, 1000, 2., compact);
                let findings = h.audit();
                assert!(
                    findings.is_empty(),
                    "{name} compact {compact}: {findings:#?}"
                );
            }
        }
    }
}

#[test]
fn undo_redo_and_cancel_keep_the_caret_beside_the_last_hebrew_letter() {
    let mut h = host(TextBox::new().with_label("Greeting"), 320, 44);
    h.focused = Some(h.widget.id());
    write(&mut h, "Say שלום");
    let caret = |h: &HeadlessHost<TextBox>| h.widget.ime_cursor_rect(&h.context()).unwrap().x;
    let end = caret(&h);
    let undo = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    key(&mut h, Key::Character('z'), undo);
    assert_eq!(h.widget.value(), "");
    key(
        &mut h,
        Key::Character('z'),
        Modifiers {
            shift: true,
            ..undo
        },
    );
    assert_eq!(h.widget.value(), "Say שלום");
    assert_eq!(caret(&h), end);
    key(&mut h, Key::Backspace, Modifiers::default());
    key(&mut h, Key::Character('z'), undo);
    assert_eq!(caret(&h), end);
    h.dispatch(&Event::Ime(rusty_gui::ImeEvent::Preedit {
        text: "x".into(),
        selection: None,
        replacement: None,
    }));
    h.dispatch(&Event::Ime(rusty_gui::ImeEvent::Cancel));
    h.layout();
    assert_eq!(caret(&h), end);
}
