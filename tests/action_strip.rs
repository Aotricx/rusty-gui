//! Action strip keyboard traversal and half-open hit testing.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
fn key(key: Key) -> Event {
    Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    }
}
#[test]
fn interaction_and_layout() {
    for compact in [false, true] {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            let mut h = HeadlessHost::new(
                ActionStrip::new()
                    .action("edit", "Edit", Some(IconName::File), true)
                    .action("close", "Close", None, false),
                theme,
                360,
                110,
                2.,
                compact,
            );
            let tree = h.layout();
            assert_eq!(tree.children.len(), 2);
            assert!(h.audit().is_empty());
            let first = tree.children[0].bounds;
            let pos = first.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos: Point::new(first.right(), pos.y),
                button,
                modifiers,
            });
            assert!(h.widget.take_action().is_none());
            h.dispatch(&Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos,
                button,
                modifiers,
            });
            assert_eq!(h.widget.take_action().as_deref(), Some("edit"));
            assert!(!h.widget.keyboard);
            h.dispatch(&key(Key::Tab));
            h.dispatch(&key(Key::Enter));
            assert_eq!(h.widget.take_action().as_deref(), Some("close"));
            assert!(h.widget.keyboard);
            assert_eq!(tree.children[1].id, h.layout().children[1].id);
        }
    }
}

#[test]
fn tab_leaves_the_strip_at_either_end_and_keys_need_focus() {
    let theme = Theme::default_dark();
    let mut strip = ActionStrip::new()
        .action("edit", "Edit", None, true)
        .action("close", "Close", None, false);
    let outside = UiContext {
        theme: &theme,
        focused: Some(WidgetId::next()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let inside = UiContext {
        focused: Some(strip.id()),
        ..outside
    };
    strip.layout(Rect::new(0., 0., 320., 40.), &inside);
    assert_eq!(
        strip.handle_event(&key(Key::Enter), &outside),
        EventResponse::IGNORED
    );
    assert!(strip.take_action().is_none());
    assert!(strip.handle_event(&key(Key::Tab), &inside).handled);
    let past = strip.handle_event(&key(Key::Tab), &inside);
    assert!(past.release_focus && !past.handled);
    strip.layout(Rect::new(0., 0., 320., 40.), &inside);
    strip.handle_event(&Event::FocusLost, &outside);
    assert!(strip.focus.is_empty() && !strip.keyboard);
}

#[test]
fn a_column_moves_on_past_a_strip() {
    let theme = Theme::default_dark();
    let strip = ActionStrip::new().action("edit", "Edit", None, false);
    let mut column = Column::new().push(strip).push(Button::new("Next"));
    let c = UiContext {
        theme: &theme,
        focused: Some(column.id()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    column.layout(Rect::new(0., 0., 320., 200.), &c);
    for _ in 0..3 {
        // Into the strip, out of it to the button, then Enter on the button.
        column.handle_event(&key(Key::Tab), &c);
        column.layout(Rect::new(0., 0., 320., 200.), &c);
        column.handle_event(&key(Key::Tab), &c);
        column.layout(Rect::new(0., 0., 320., 200.), &c);
        assert!(column.handle_event(&key(Key::Enter), &c).handled);
        column.handle_event(&key(Key::Tab), &c);
    }
}

/// A button over a list whose first and last rows stand partly outside.
struct Rows(ActionStrip, String);
const VIEW: Rect = Rect {
    x: 0.,
    y: 48.,
    width: 300.,
    height: 100.,
};
impl Widget for Rows {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.0.start();
        self.0
            .add("top", "Top", Rect::new(0., 0., 300., 44.), None, false);
        self.0.scroll_in(Some(VIEW));
        for i in 0..4 {
            let row = Rect::new(0., 20. + i as f32 * 48., 300., 44.);
            self.0.add(&format!("row {i}"), "Row", row, None, true);
        }
        self.0.scroll_in(None);
        LayoutNode::new(WidgetId::next(), "Rows", WidgetRole::Container, r)
            .with_children(self.0.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        c.fill_rect(Rect::new(0., 0., 300., 200.), ctx.theme.palette.bg);
        self.0.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        if let Some(key) = self.0.event(e, &[]).filter(|k| !k.is_empty()) {
            self.1 = key;
        }
        EventResponse::HANDLED_REPAINT
    }
}

#[test]
fn rows_that_scroll_are_drawn_and_pressed_inside_their_view_only() {
    for compact in [false, true] {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            let (bg, lit) = (theme.palette.bg, theme.palette.selected);
            let rows = Rows(ActionStrip::new(), String::new());
            let mut h =
                HeadlessHost::new(rows, theme, 300, 200, 1., compact).with_padding(Insets::all(0.));
            let tree = h.layout();
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let list = &tree.children[1];
            assert_eq!(list.clip_policy, ClipPolicy::ScrollViewport);
            assert_eq!((list.bounds, list.children.len()), (VIEW, 4));
            let frame = h.render();
            for (y, color) in [(46, bg), (54, lit), (142, lit), (150, bg)] {
                assert_eq!(frame.pixel(290, y), color, "{y}");
            }
            for (y, key) in [(30., "top"), (50., "row 0"), (152., "")] {
                let (pos, button) = (Point::new(20., y), MouseButton::Left);
                let modifiers = Modifiers::default();
                h.widget.1.clear();
                h.dispatch(&Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                });
                h.dispatch(&Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                });
                assert_eq!(h.widget.1, key);
            }
        }
    }
}

#[test]
fn a_row_goes_from_left_to_right_whatever_was_placed_first() {
    let theme = Theme::default_dark();
    let c = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let mut strip = ActionStrip::new();
    strip.layout(Rect::new(0., 0., 320., 80.), &c);
    strip.start();
    for y in [0., 40.] {
        // The buttons take the end of the row, and the name gets what is left.
        let row = Rect::new(0., y, 320., 32.);
        let end = strip.tools(row, &[(&format!("add {y}"), "Add", IconName::Plus)]);
        let name = Rect::new(0., y, end, 32.);
        strip.add(&format!("name {y}"), "Name", name, None, false);
    }
    let read: Vec<_> = strip.nodes().iter().map(|n| n.label.clone()).collect();
    assert_eq!(read, ["Name", "Add", "Name", "Add"]);
    for key in ["name 0", "add 0", "name 40", "add 40"] {
        strip.event(&self::key(Key::Tab), &[]);
        assert_eq!(strip.focus, key);
    }
}

/// A person who had typed the message of a commit came to the button below it after everything else.
#[test]
fn tab_comes_to_a_field_where_it_stands() {
    let mut strip = ActionStrip::new();
    let place = |strip: &mut ActionStrip, commit: bool| {
        strip.start();
        strip.add(
            "refresh",
            "Refresh",
            Rect::new(0., 0., 400., 20.),
            None,
            false,
        );
        strip.add("file", "a.txt", Rect::new(0., 60., 100., 20.), None, false);
        if commit {
            strip.add(
                "commit",
                "Commit",
                Rect::new(0., 140., 60., 20.),
                None,
                false,
            );
        }
        strip.add("undo", "Undo", Rect::new(70., 140., 30., 20.), None, false);
        strip.add(
            "split",
            "Split",
            Rect::new(200., 30., 50., 20.),
            None,
            false,
        );
        strip.place_field("message", Rect::new(0., 90., 100., 40.));
        strip.place_field("diff", Rect::new(200., 60., 200., 100.));
        strip.place_field("find", Rect::new(0., 30., 100., 20.));
    };
    let fields = ["message", "diff", "find", "lost"];
    let tab = |strip: &mut ActionStrip| {
        strip.event(&key(Key::Tab), &fields);
        strip.focus.clone()
    };
    place(&mut strip, true);
    let way: Vec<_> = (0..9).map(|_| tab(&mut strip)).collect();
    let whole = [
        "refresh", "find", "file", "message", "commit", "undo", "split", "diff", "lost",
    ];
    assert_eq!(way, whole);
    // The button is gone with what it did. The one beside it would undo that.
    strip.focus = "commit".into();
    place(&mut strip, false);
    place(&mut strip, false);
    assert_eq!(tab(&mut strip), "message");
    assert_eq!(tab(&mut strip), "undo");
}

/// A screen that places a strip itself keeps its place on it while the person types in another
/// part of the window. The ring must not say that the keys still go there.
#[test]
fn the_ring_goes_while_the_keys_go_elsewhere_and_comes_back() {
    let theme = Theme::default_dark();
    let screen = WidgetId::next();
    let field = WidgetId::next();
    let away = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let here = UiContext {
        focused: Some(screen),
        ..away
    };
    let strip = || {
        let mut strip = ActionStrip::new();
        strip.start();
        strip.add("edit", "Edit", Rect::new(20., 20., 90., 32.), None, false);
        strip
    };
    let picture = |strip: &ActionStrip, ctx: &UiContext<'_>| {
        let mut pixmap = Pixmap::new(130, 72, 1.);
        ActionStrip::paint(strip, &mut Canvas::new(&mut pixmap), ctx);
        pixmap.data
    };
    let plain = picture(&strip(), &here);
    let mut strip = strip();
    strip.event(&key(Key::Tab), &[]);
    assert_eq!(strip.focus, "edit");
    assert!(picture(&strip, &here) != plain);
    assert!(picture(&strip, &away) == plain);
    assert_eq!(strip.local(&here, "edit", field).focused, Some(field));
    assert_eq!(strip.local(&away, "edit", field).focused, None);
    // The place is kept for when the keys come back.
    assert_eq!(strip.focus, "edit");
}
