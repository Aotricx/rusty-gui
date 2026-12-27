//! Choosing and copying text of a rendered page: with the pointer, the keyboard and a finger.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{
    ClipboardError,
    clipboard::Clipboard,
    platform::{headless::HeadlessHost, portable::TouchFeel},
    *,
};
use std::{cell::RefCell, rc::Rc};

const PAGE: &str = "# Notes

Good. Can you **write them** from the train? See [the draft](https://example.com/a).

- Messages arrive
- [x] Done
  1. Inner

| Name | Size |
|---|---|
| reef.png | 2 MB |

```sh
cargo test
\tls -l
```

The end.";

#[derive(Clone, Default)]
struct Board(Rc<RefCell<String>>);
impl Clipboard for Board {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(Some(self.0.borrow().clone()))
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = text.to_owned();
        Ok(())
    }
}
type Host = HeadlessHost<MarkdownView>;
fn host(compact: bool) -> (Host, Board) {
    let clip = Board::default();
    let view = MarkdownView::new(PAGE).with_clipboard(clip.clone());
    let mut host = HeadlessHost::new(view, Theme::default_light(), 420, 1200, 2., compact)
        .with_padding(Insets::all(0.));
    host.layout();
    (host, clip)
}
fn key(host: &mut Host, key: Key, modifiers: Modifiers) {
    host.dispatch(&Event::KeyDown {
        key,
        modifiers,
        keypad: false,
    });
}
fn shortcut() -> Modifiers {
    Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    }
}
fn button(host: &mut Host, down: bool, pos: Point, modifiers: Modifiers) {
    let button = MouseButton::Left;
    host.dispatch(&if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    });
}
fn twice(host: &mut Host, pos: Point, count: u8) {
    host.dispatch(&Event::MultiClick {
        pos,
        button: MouseButton::Left,
        count,
        modifiers: Modifiers::default(),
    });
}
/// Finds a word by asking what a double click takes there.
fn find(host: &mut Host, word: &str) -> Point {
    for y in (4..1200).step_by(8) {
        for x in (4..416).step_by(6) {
            let at = Point::new(x as f32, y as f32);
            twice(host, at, 2);
            if host.widget.selected_text() == Some(word) {
                return at;
            }
        }
    }
    panic!("{word} is nowhere");
}

#[test]
fn the_whole_page_is_copied_as_it_is_read() {
    let (mut host, clip) = host(false);
    button(
        &mut host,
        true,
        Point::new(200., 1190.),
        Modifiers::default(),
    );
    button(
        &mut host,
        false,
        Point::new(200., 1190.),
        Modifiers::default(),
    );
    key(&mut host, Key::Character('a'), shortcut());
    key(&mut host, Key::Character('c'), shortcut());
    let all = "Notes\n\nGood. Can you write them from the train? See the draft.\n\n\
        - Messages arrive\n- [x] Done\n  1. Inner\n\nName\tSize\nreef.png\t2 MB\n\n\
        cargo test\n\tls -l\n\nThe end.";
    assert_eq!(*clip.0.borrow(), all);
    // Escape lets go of the text first, and of the keyboard after it.
    key(&mut host, Key::Escape, Modifiers::default());
    assert_eq!(host.widget.selected_text(), None);
    assert!(host.focused.is_some());
}

#[test]
fn a_drag_goes_through_styles_paragraphs_and_code() {
    let (mut host, clip) = host(false);
    let from = find(&mut host, "write");
    let to = find(&mut host, "cargo");
    twice(&mut host, from, 2);
    assert_eq!(host.widget.selected_text(), Some("write"));
    button(&mut host, true, from, Modifiers::default());
    // Past the first letters of it.
    let to = Point::new(to.x + 48., to.y);
    host.dispatch(&Event::PointerMove(to));
    button(&mut host, false, to, Modifiers::default());
    let text = host.widget.selected_text().expect("a selection").to_owned();
    assert!(
        text.contains("them from the train? See the draft.\n\n- Messages"),
        "{text}"
    );
    assert!(
        text.ends_with("2 MB\n\nc") || text.contains("2 MB\n\nc"),
        "{text}"
    );
    // Shift moves the end that moved, by pointer and by key.
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let near = find(&mut host, "train");
    button(&mut host, true, from, Modifiers::default());
    button(&mut host, false, from, Modifiers::default());
    button(&mut host, true, near, shift);
    button(&mut host, false, near, shift);
    let before = host.widget.selected_text().expect("a selection").len();
    key(&mut host, Key::ArrowRight, shift);
    let after = host.widget.selected_text().expect("a selection").to_owned();
    assert_eq!(after.len(), before + 1);
    key(&mut host, Key::Character('c'), shortcut());
    assert_eq!(*clip.0.borrow(), after);
}

#[test]
fn a_click_still_follows_a_link_and_a_drag_over_it_does_not() {
    let (mut host, _) = host(false);
    let link = find(&mut host, "draft");
    button(&mut host, true, link, Modifiers::default());
    button(&mut host, false, link, Modifiers::default());
    let followed = host.widget.take_activated_link();
    assert_eq!(followed.as_deref(), Some("https://example.com/a"));
    button(&mut host, true, link, Modifiers::default());
    host.dispatch(&Event::PointerMove(Point::new(link.x - 20., link.y)));
    button(&mut host, false, link, Modifiers::default());
    assert_eq!(host.widget.take_activated_link(), None);
    assert!(host.widget.selected_text().is_some());
    // Three clicks take the line of the source.
    twice(&mut host, link, 3);
    let line = host.widget.selected_text().expect("a paragraph");
    assert!(
        line.starts_with("Good.") && line.ends_with("draft."),
        "{line}"
    );
}

#[test]
fn a_held_finger_takes_a_word_of_an_answer_and_its_handle_takes_more() {
    let answer = "Good. Can you write them from the train?\n\n- Three things";
    let user = "They did, all green.";
    let mut chat = Conversation::new();
    chat.push(Message::user(user));
    chat.push(Message::assistant(answer));
    let mut f = Finger::new(chat, TouchFeel::Ios);
    f.wait(20);
    for said in ["green", "write"] {
        let mut found = false;
        'all: for y in (10..590).step_by(10) {
            for x in (20..380).step_by(12) {
                f.down(x as f32, y as f32);
                f.wait(40);
                let info = f.app.touch_info(0);
                f.up();
                f.wait(2);
                let menu = info as i32 | f.app.touch_info(0) as i32;
                if menu & 1 != 0 {
                    f.app.event(24, 0., 0., 0., 0., 0);
                    if f.app.copied() == said.as_bytes() {
                        found = true;
                        break 'all;
                    }
                }
                f.wait(4);
            }
        }
        assert!(found, "no {said}");
    }
}

#[test]
fn link_preview_tracks_the_pointer_through_scrolling_and_reflow() {
    let page = "[Same](https://example.com/a)\n\n[Same](https://example.com/b)\n\n".to_owned()
        + &"Long paragraph. ".repeat(200);
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            let mut h = HeadlessHost::new(
                MarkdownView::new(&page),
                theme.clone(),
                width,
                290,
                2.,
                compact,
            );
            let layout = h.layout();
            let first = layout.children[0].bounds.center();
            let second = layout.children[1].bounds.center();
            h.dispatch(&Event::PointerMove(first));
            assert_eq!(h.widget.hovered_link(), Some("https://example.com/a"));
            h.dispatch(&Event::Scroll {
                pos: first,
                delta_x: 0.,
                delta_y: second.y - first.y,
                modifiers: Modifiers::default(),
            });
            assert_eq!(h.widget.hovered_link(), Some("https://example.com/b"));
            h.perform_accessibility_action(layout.children[0].id, &AccessAction::Focus);
            assert_eq!(h.widget.hovered_link(), Some("https://example.com/b"));
            h.dispatch(&Event::PointerMove(Point::new(-1., -1.)));
            assert_eq!(h.widget.hovered_link(), None);
            h.dispatch(&Event::PointerMove(first));
            h.dispatch(&Event::FocusLost);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert_eq!(h.widget.hovered_link(), None);
            assert!(h.widget.take_activated_link().is_none());
        }
    }
}

#[test]
fn wrapped_destination_moves_away_from_a_stationary_pointer() {
    let text = "[Read the north shore survey report with Ada Lovelace and Grace Hopper](https://example.com/map)\n\n[Bad](file:///etc/example)";
    let mut host = HeadlessHost::new(
        MarkdownView::new(text),
        Theme::default_light(),
        320,
        400,
        2.,
        true,
    );
    let first = host.layout().children[0].bounds;
    let lower = Point::new(first.x + 3., first.center().y + first.height);
    host.dispatch(&Event::PointerMove(lower));
    assert_eq!(host.widget.hovered_link(), Some("https://example.com/map"));
    host.width = 960;
    host.layout();
    assert_eq!(host.widget.hovered_link(), None);
    assert!(
        !host
            .accessibility_tree()
            .iter()
            .any(|n| n.description.as_deref() == Some("file:///etc/example"))
    );
}

/// Someone who listens heard the links of an answer and none of its words.
#[test]
fn a_reader_hears_the_words_around_the_links() {
    let text = "# Tides\n\nSee the [map](https://example.com/map).\n\n- low water at six";
    let mut host = HeadlessHost::new(
        MarkdownView::new(text),
        Theme::default_dark(),
        400,
        300,
        1.,
        false,
    );
    host.layout();
    let tree = host.accessibility_tree();
    let page = tree
        .iter()
        .find(|n| n.access_role == AccessRole::Document)
        .expect("the page");
    let said = format!("{:?}", page.value);
    for words in ["Tides", "See the map.", "low water at six"] {
        assert!(said.contains(words), "{words:?} in {said}");
    }
    assert!(
        tree.iter().any(|n| n.label == "map"),
        "the link is there too"
    );
}
