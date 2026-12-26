//! Text that moves under a pointer that rests on its press: a line is added above it, or a notice
//! opens. The person moved nothing, so nothing gets marked.
use rusty_gui::{
    clipboard::Clipboard,
    diff::{DiffModel, DiffOptions},
    platform::headless::HeadlessHost,
    prelude::*,
    syntax::Lang,
    widgets::{CodeEditor, DiffView, MarkdownView, RichTextEditor, Terminal},
};
use std::{cell::RefCell, rc::Rc};

/// What was marked with the pointer when it was let go.
#[derive(Clone, Default)]
struct Marked(Rc<RefCell<Vec<String>>>);
impl Clipboard for Marked {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }
    fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
        Ok(())
    }
    fn offer_selection(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }
}

/// Its child, moved by `by`.
struct Moves {
    child: Box<dyn Widget>,
    by: Point,
}
impl Widget for Moves {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let moved = Rect::new(r.x + self.by.x, r.y + self.by.y, r.width, r.height);
        self.child.layout(moved, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(e, ctx)
    }
}

const LINE: &str = "one two three four five six seven eight nine ten eleven twelve thirteen";

fn widgets(clip: &Marked) -> Vec<(&'static str, Box<dyn Widget>)> {
    let lines = [LINE; 12].join("\n");
    let pages = [LINE; 12].join("\n\n");
    // Beside each other the two texts have half the width each.
    let before = lines.replace("one", "zero");
    let diff = DiffModel::from_texts(&before, &lines, DiffOptions::default());
    let mut terminal = Terminal::new().with_clipboard(clip.clone());
    terminal.feed_bytes(lines.replace('\n', "\r\n").as_bytes());
    vec![
        (
            "label",
            Box::new(Text::new(&lines).with_clipboard(clip.clone())),
        ),
        (
            "field",
            Box::new(TextBox::new().with_value(LINE).with_clipboard(clip.clone())),
        ),
        (
            "text editor",
            Box::new(
                TextEditor::new()
                    .with_value(&lines)
                    .with_clipboard(clip.clone()),
            ),
        ),
        (
            "rich editor",
            Box::new(
                RichTextEditor::new()
                    .with_markdown(&pages)
                    .with_clipboard(clip.clone()),
            ),
        ),
        (
            "markdown",
            Box::new(MarkdownView::new(&pages).with_clipboard(clip.clone())),
        ),
        (
            "code editor",
            Box::new(CodeEditor::new(&lines, Lang::Plain).with_clipboard(clip.clone())),
        ),
        (
            "diff",
            Box::new(DiffView::new(diff).with_clipboard(clip.clone())),
        ),
        ("terminal", Box::new(terminal)),
    ]
}

/// Presses `count` times, moves the text and then the pointer, and tells what got marked.
fn marked(at: usize, count: u8, pointer: Point) -> (&'static str, Vec<String>) {
    let clip = Marked::default();
    let (name, child) = widgets(&clip).swap_remove(at);
    let moves = Moves {
        child,
        by: Point::new(0., 0.),
    };
    let mut h = HeadlessHost::new(moves, Theme::default_dark(), 700, 460, 2., false);
    h.layout();
    let pos = Point::new(300., 150.);
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let up = |pos| Event::PointerUp {
        pos,
        button,
        modifiers,
    };
    h.dispatch(&Event::PointerMove(pos));
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    if count > 1 {
        h.dispatch(&up(pos));
        h.dispatch(&Event::MultiClick {
            pos,
            button,
            count,
            modifiers,
        });
    }
    h.widget.by = Point::new(-60., -60.);
    h.layout();
    h.dispatch(&Event::Tick { dt_ms: 16. });
    let to = Point::new(pos.x + pointer.x, pos.y + pointer.y);
    h.dispatch(&Event::PointerMove(to));
    h.dispatch(&Event::Tick { dt_ms: 16. });
    h.dispatch(&up(to));
    let marked = clip.0.borrow().clone();
    (name, marked)
}

#[test]
fn text_that_moves_under_a_press_that_rests_is_not_marked() {
    let mut faults = Vec::new();
    for at in 0..widgets(&Marked::default()).len() {
        // A hand on a mouse is never quite still.
        let (name, text) = marked(at, 1, Point::new(1., 1.));
        if !text.is_empty() {
            faults.push(format!("{name}, one click: {text:?}"));
        }
        let (name, text) = marked(at, 2, Point::new(1., 1.));
        if text.iter().any(|t| t.trim().contains([' ', '\n'])) {
            faults.push(format!("{name}, two clicks: {text:?}"));
        }
        // A pointer that goes somewhere marks as ever.
        let (name, text) = marked(at, 1, Point::new(80., 0.));
        if text.iter().all(String::is_empty) {
            faults.push(format!("{name} marks nothing"));
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}
