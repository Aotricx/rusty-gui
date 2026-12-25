//! Marked text goes to a middle click, as people on X11 are used to. Copying stays separate.
use std::cell::RefCell;
use std::rc::Rc;

use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::error::ClipboardError;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::richtext::markdown::ImageSyntax;
use rusty_gui::widgets::terminal::Terminal;
use rusty_gui::{
    CodeEditor, Event, Modifiers, MouseButton, Point, RichText, RichTextEditor, TextBox,
    TextEditor, TextSpan, Theme, Widget, syntax::Lang,
};

/// One desktop's clipboard, seen by several widgets.
#[derive(Clone, Default)]
struct Desktop(Rc<RefCell<MemoryClipboard>>);

impl Clipboard for Desktop {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(text)
    }
    fn offer_selection(&mut self, text: &str) {
        self.0.borrow_mut().offer_selection(text);
    }
    fn read_selection(&mut self) -> Option<String> {
        self.0.borrow_mut().read_selection()
    }
}

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut host = HeadlessHost::new(widget, Theme::default_light(), 400, 200, 1.0, false);
    host.layout();
    host
}

fn press<W: Widget>(host: &mut HeadlessHost<W>, button: MouseButton, from: Point, to: Point) {
    let modifiers = Modifiers::default();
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

/// Marks everything a widget shows with the pointer.
fn mark<W: Widget>(widget: W) {
    let mut host = host(widget);
    let bounds = host.layout().bounds;
    let from = Point::new(bounds.x + 1.0, bounds.y + 1.0);
    let to = Point::new(bounds.right() - 2.0, bounds.bottom() - 2.0);
    press(&mut host, MouseButton::Left, from, to);
}

/// Presses the middle button on a widget and returns it.
fn paste<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut host = host(widget);
    let at = host.layout().bounds.center();
    press(&mut host, MouseButton::Middle, at, at);
    host
}

fn terminal(clip: &Desktop) -> Terminal {
    Terminal::new().with_clipboard(clip.clone())
}

#[test]
fn text_marked_anywhere_is_pasted_with_the_middle_button() {
    let clip = Desktop::default();
    clip.clone().write_text("copied").expect("memory");
    let marked = || clip.clone().read_selection().unwrap_or_default();

    mark(RichText::new(vec![TextSpan::new("from a message")]).with_clipboard(clip.clone()));
    assert_eq!(marked(), "from a message");
    let field = paste(TextBox::new().with_clipboard(clip.clone()));
    assert_eq!(field.widget.value(), "from a message");
    assert!(field.focused.is_some(), "typing goes on there");

    mark(
        TextBox::new()
            .with_value("typed")
            .with_clipboard(clip.clone()),
    );
    assert_eq!(marked(), "typed");
    let mut shell = paste(terminal(&clip));
    assert_eq!(shell.widget.take_input(), b"typed");

    let mut screen = terminal(&clip);
    screen.feed_bytes(b"output");
    mark(screen);
    assert_eq!(marked().trim(), "output");
    let editor = paste(CodeEditor::new("", Lang::Plain).with_clipboard(clip.clone()));
    assert_eq!(editor.widget.text().trim(), "output");

    mark(CodeEditor::new("let a = 1;", Lang::Plain).with_clipboard(clip.clone()));
    assert_eq!(marked(), "let a = 1;");
    let note = paste(RichTextEditor::new().with_clipboard(clip.clone()));
    assert!(
        note.widget
            .markdown(ImageSyntax::Markdown)
            .contains("let a = 1;")
    );

    // What was copied is still there.
    assert_eq!(
        clip.clone().read_text().expect("memory").as_deref(),
        Some("copied")
    );
}

#[test]
fn one_line_stays_one_line_and_nothing_marked_changes_nothing() {
    let mut clip = Desktop::default();
    for (text, line, area) in [("", "ab", "ab"), ("x\ny", "x y", "x\ny")] {
        clip.offer_selection(text);
        let start = if text.is_empty() { "ab" } else { "" };
        let field = paste(
            TextBox::new()
                .with_value(start)
                .with_clipboard(clip.clone()),
        );
        assert_eq!(field.widget.value(), line);
        let field = paste(
            TextEditor::new()
                .with_value(start)
                .with_clipboard(clip.clone()),
        );
        assert_eq!(field.widget.value(), area);
    }
}
