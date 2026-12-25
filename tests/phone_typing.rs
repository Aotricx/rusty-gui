//! What the keyboard of a phone does to a field: corrections, suggestions and a moved caret.
#![allow(clippy::expect_used)]
use rusty_gui::{platform::portable::PortableHost, *};

const TEXT: i32 = 9;
const COMMIT: i32 = 12;
const SELECT: i32 = 34;

fn host<W: Widget>(widget: W) -> PortableHost<W> {
    let mut app = PortableHost::new(widget, Theme::default_light());
    app.resize(390., 700., 3., true);
    app.frame();
    app.host.focused = Some(app.host.widget.id());
    app.event(15, 0., 0., 0., 0., 0);
    app.frame();
    app
}

fn send<W: Widget>(app: &mut PortableHost<W>, kind: i32, text: &str, range: Option<(f32, f32)>) {
    app.buffer(text.len()).copy_from_slice(text.as_bytes());
    let (from, to) = range.unwrap_or_default();
    app.event(kind, from, to, f32::from(range.is_some()), 0., 0);
}

fn text<W: Widget>(app: &mut PortableHost<W>) -> (String, std::ops::Range<usize>) {
    app.frame();
    let (text, range) = app.document().expect("a field to type in");
    (text.to_owned(), range)
}

#[test]
fn a_keyboard_corrects_the_word_that_was_typed() {
    let mut plain = host(TextEditor::new());
    let mut rich = host(RichTextEditor::new());
    macro_rules! corrects {
        ($app:expr) => {{
            let app = $app;
            // Everything between two frames, as when somebody types fast.
            send(app, TEXT, "🌗 ", None);
            for letter in ["t", "e", "h"] {
                send(app, TEXT, letter, None);
            }
            send(app, COMMIT, "the", Some((3., 6.)));
            send(app, TEXT, " ", None);
            assert_eq!(text(app), ("🌗 the ".into(), 7..7));
            // A tap on the space bar and a drag there moves the caret.
            app.event(SELECT, 3., 6., 0., 0., 0);
            assert_eq!(text(app).1, 3..6);
            send(app, TEXT, "a", None);
            assert_eq!(text(app), ("🌗 a ".into(), 4..4));
            // A keyboard takes up a word that stands there, and either leaves it or changes it.
            for (new, expected) in [(None, "🌗 a "), (Some("an"), "🌗 an ")] {
                app.event(SELECT, 3., 4., 0., 0., 0);
                app.event(10, 0., 0., 0., 0., 0);
                send(app, 11, "a", None);
                app.frame();
                match new {
                    Some(new) => {
                        send(app, 11, new, None);
                        send(app, COMMIT, new, None);
                    }
                    None => {
                        app.event(13, 0., 0., 0., 0., 0);
                    }
                }
                assert_eq!(text(app).0, expected);
            }
            // An answer that comes too late changes nothing.
            send(app, COMMIT, "x", Some((40., 60.)));
            assert_eq!(text(app).0, "🌗 an ");
        }};
    }
    corrects!(&mut plain);
    corrects!(&mut rich);
}

#[test]
fn a_keyboard_reaches_the_field_inside_another_widget_and_a_long_text() {
    let mut app = host(SearchField::new());
    send(&mut app, TEXT, "coastel", None);
    send(&mut app, COMMIT, "coastal", Some((0., 7.)));
    assert_eq!(app.host.widget.value(), "coastal");
    app.event(SELECT, 0., 7., 0., 0., 0);
    assert_eq!(text(&mut app).1, 0..7);

    let long = "a line of a long file\n".repeat(5000);
    let mut app = host(TextEditor::new().with_value(long.clone()));
    let (part, at) = text(&mut app);
    assert!(part.len() < 20_000 && at.start == part.len());
    app.event(SELECT, 0., 6., 0., 0., 0);
    send(&mut app, COMMIT, "A line", Some((0., 6.)));
    assert_eq!(app.host.widget.value().len(), long.len());
    assert_eq!(app.host.widget.value().matches("A line").count(), 1);
}

#[test]
fn a_field_says_what_is_typed_into_it() {
    macro_rules! kind {
        ($widget:expr, $kind:ident) => {{
            let mut app = host($widget);
            app.resize(390., 60., 3., true);
            app.frame();
            assert_eq!(app.text_kind(), Some(TextKind::$kind));
        }};
    }
    kind!(TextBox::new(), Plain);
    kind!(TextBox::new().with_kind(TextKind::Email), Email);
    kind!(TextEditor::new(), Prose);
    kind!(Composer::new(ComposerStyle::Command), Message);
    kind!(SecureInput::new("Key"), Secret);
    kind!(CodeInput::new(6), OneTimeCode);
    kind!(Terminal::new(), Code);
    kind!(CodeEditor::new("", syntax::Lang::Rust), Code);
}
