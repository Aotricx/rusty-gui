//! Read-only selection and inline link activation.
use rusty_gui::{
    clipboard::Clipboard,
    platform::headless::HeadlessHost,
    widgets::{
        rich_text::{RichText, TextSpan},
        text::Text,
    },
    *,
};
use std::{cell::RefCell, rc::Rc};

struct Capture(Rc<RefCell<String>>);
impl Clipboard for Capture {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }
    fn write_text(&mut self, s: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = s.to_owned();
        Ok(())
    }
}
fn key(key: Key, meta: bool) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers {
            meta,
            ..Default::default()
        },
    }
}
fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn release(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn rich() -> RichText {
    RichText::new([
        TextSpan::new("Open guide").link(7),
        TextSpan::new(" about ").tone(Tone::Neutral),
        TextSpan::new("layout").code().weight(FontWeight::SemiBold),
        TextSpan::new(" and read the ").underline(),
        TextSpan::new("API reference").link(9),
    ])
}

#[test]
fn labels_and_inline_links_pass_all_probes_and_wrap() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(rich(), theme.clone(), 232, 300, 2., compact);
            assert!(h.audit().is_empty());
            assert!(h.widget.line_count() > 1);
            h.focused = Some(h.widget.id());
            let _ = h.render();
            let mut t = HeadlessHost::new(
                Text::new("A long string with e\u{301} and wrapping words")
                    .tone(Tone::Neutral)
                    .weight(FontWeight::Medium),
                theme.clone(),
                180,
                190,
                2.,
                compact,
            );
            assert!(t.audit().is_empty());
            assert!(t.widget.line_count() > 1);
            let _ = t.render();
        }
    }
}
#[test]
fn pointer_drag_from_link_copies_across_spans_without_activation() {
    let clip = Rc::new(RefCell::new(String::new()));
    let mut h = HeadlessHost::new(
        rich().with_clipboard(Capture(clip.clone())),
        Theme::default_light(),
        235,
        300,
        2.,
        false,
    );
    let r = h.layout().bounds;
    let a = Point::new(r.x + 1., r.y + 10.);
    let b = Point::new(r.right() - 1., r.bottom() - 1.);
    assert_eq!(
        h.dispatch(&Event::PointerMove(a)).cursor,
        Some(input::CursorIcon::Pointer)
    );
    assert!(h.dispatch(&press(a)).request_focus);
    h.dispatch(&Event::PointerMove(b));
    h.dispatch(&release(b));
    assert_eq!(h.widget.take_activated(), None);
    assert!(h.dispatch(&key(Key::Character('c'), true)).handled);
    assert_eq!(
        &*clip.borrow(),
        "Open guide about layout and read the API reference"
    );
    h.dispatch(&press(a));
    h.dispatch(&release(a));
    assert_eq!(h.widget.take_activated(), Some(7));
    assert!(h.dispatch(&key(Key::Tab, false)).handled);
    h.dispatch(&key(Key::Enter, false));
    assert_eq!(h.widget.take_activated(), Some(9));
    assert!(!h.dispatch(&key(Key::Tab, false)).handled);
    h.dispatch(&key(Key::ArrowLeft, false));
    h.dispatch(&key(Key::Character(' '), false));
    assert_eq!(h.widget.take_activated(), Some(7));
    h.dispatch(&Event::FocusLost);
    h.focused = None;
    assert!(!h.dispatch(&key(Key::Enter, false)).handled);
}
#[test]
fn ellipsis_is_display_only_and_plain_text_can_be_selected() {
    let clip = Rc::new(RefCell::new(String::new()));
    let original = "Sample 👩🏽‍💻 text for a long label";
    let mut h = HeadlessHost::new(
        Text::new(original)
            .ellipsis(true)
            .with_clipboard(Capture(clip.clone())),
        Theme::default_dark(),
        156,
        96,
        2.,
        false,
    );
    let r = h.layout().bounds;
    assert!(h.widget.display_text().ends_with('…'));
    assert_eq!(h.widget.line_count(), 1);
    h.dispatch(&press(Point::new(r.x, r.center().y)));
    let end = Point::new(r.x + 24., r.center().y);
    h.dispatch(&Event::PointerMove(end));
    h.dispatch(&release(end));
    assert!(!h.widget.selected_text().is_empty());
    h.dispatch(&key(Key::Character('a'), true));
    h.dispatch(&key(Key::Character('c'), true));
    assert_eq!(&*clip.borrow(), original);
}

#[test]
fn ellipsis_drag_maps_to_the_last_visible_source_cluster() {
    let mut h = HeadlessHost::new(
        Text::new("0123456789 xyz abcdefghijklmnopqrstuvwxyz").ellipsis(true),
        Theme::default_dark(),
        144,
        96,
        2.,
        false,
    );
    let r = h.layout().bounds;
    let end = Point::new(r.right() - 1., r.center().y);
    h.dispatch(&press(Point::new(r.x, r.center().y)));
    h.dispatch(&Event::PointerMove(end));
    h.dispatch(&release(end));
    assert_eq!(
        h.widget.selected_text(),
        h.widget.display_text().trim_end_matches('…')
    );
}

#[test]
fn span_ids_are_stable_across_layouts() {
    use rusty_gui::{
        Theme,
        platform::headless::HeadlessHost,
        widgets::{RichText, TextSpan},
    };
    let text = RichText::new([TextSpan::new("one "), TextSpan::new("two").link(1)]);
    let mut h = HeadlessHost::new(text, Theme::default_dark(), 300, 100, 1., false);
    let ids = |h: &mut HeadlessHost<RichText>| -> Vec<_> {
        h.layout().children.iter().map(|n| n.id).collect()
    };
    let first = ids(&mut h);
    assert!(!first.is_empty());
    assert_eq!(ids(&mut h), first);
}
