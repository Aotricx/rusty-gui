//! Reordering, drop lifecycle and geometry.
use rusty_gui::{platform::headless::HeadlessHost, widgets::drag_list::*, *};

fn list() -> DragList {
    DragList::new(["a", "b", "c"].map(|id| {
        DragItem::new(id, id)
            .with_subtitle("Details")
            .with_badge("Ready")
    }))
}
fn key(key: Key, alt: bool) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers {
            alt,
            ..Default::default()
        },
    }
}
fn click(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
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
    }
}
#[test]
fn drag_focus_keyboard_and_geometry() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = HeadlessHost::new(list(), theme.clone(), 364, 300, 1., compact);
            let rows = h.layout().children;
            let a = rows[0].bounds.center();
            let b = rows[1].bounds.center();
            let c = rows[2].bounds.center();
            assert!(h.audit().is_empty());
            let idle = h.render().data;
            h.dispatch(&Event::PointerMove(b));
            assert_ne!(idle, h.render().data);
            h.dispatch(&click(a, true));
            assert_eq!(h.captured(), Some(h.widget.id()));
            assert!(!h.context().is_focus_visible(h.widget.id()));
            let pressed = h.render().data;
            h.dispatch(&Event::PointerMove(c));
            assert_ne!(pressed, h.render().data);
            assert!(h.audit().is_empty());
            h.dispatch(&click(c, false));
            assert_eq!(h.widget.take_reordered(), Some((0, 2)));
            assert_eq!(h.widget.take_reordered(), None);
            assert_eq!(h.widget.items()[2].id, "a");
            h.dispatch(&key(Key::ArrowUp, false));
            assert_eq!(h.widget.selected(), Some(1));
            h.dispatch(&key(Key::ArrowUp, true));
            assert_eq!(h.widget.take_reordered(), Some((1, 0)));
            assert_eq!(h.widget.items()[0].id, "c");
            h.dispatch(&key(Key::ArrowDown, true));
            assert_eq!(h.widget.take_reordered(), Some((0, 1)));
            h.dispatch(&key(Key::Tab, false));
            assert!(h.context().is_focus_visible(h.widget.id()));
            assert!(h.audit().is_empty());
            h.dispatch(&click(a, true));
            h.dispatch(&Event::PointerMove(c));
            h.dispatch(&key(Key::Escape, false));
            h.dispatch(&click(c, false));
            assert_eq!(h.widget.take_reordered(), None);
            h.widget.set_disabled(true);
            assert!(!h.dispatch(&click(a, true)).handled);
            assert!(!h.dispatch(&key(Key::ArrowDown, true)).handled);
            assert!(h.audit().is_empty());
        }
    }
}
#[test]
fn drop_lifecycle_and_browse() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = HeadlessHost::new(
                DropZone::new("Import").with_browse(true),
                theme.clone(),
                340,
                180,
                1.,
                compact,
            );
            let p = h.layout().bounds.center();
            let outside = Point::new(0., 0.);
            let drag = |phase, pos, payload| Event::FileDrop {
                phase,
                pos,
                payload,
            };
            let idle = h.render().data;
            assert!(h.dispatch(&drag(DragPhase::Enter, p, None)).handled);
            assert_ne!(idle, h.render().data);
            assert!(h.audit().is_empty());
            h.dispatch(&drag(DragPhase::Hover, outside, None));
            assert_eq!(idle, h.render().data);
            h.dispatch(&drag(DragPhase::Hover, p, None));
            assert!(h.widget.is_drag_over());
            h.dispatch(&drag(DragPhase::Leave, p, None));
            assert_eq!(idle, h.render().data);
            for payload in [
                DropPayload::Text("世界".into()),
                DropPayload::Files(vec!["a".into(), "b".into()]),
            ] {
                h.dispatch(&drag(DragPhase::Drop, outside, Some(payload.clone())));
                assert_eq!(h.widget.take_dropped(), None);
                h.dispatch(&drag(DragPhase::Drop, p, Some(payload.clone())));
                assert_eq!(h.widget.take_dropped(), Some(payload));
                assert_eq!(h.widget.take_dropped(), None);
                assert!(!h.widget.is_drag_over());
            }
            h.dispatch(&click(p, true));
            h.dispatch(&click(p, false));
            assert!(h.widget.take_browse_requested());
            assert!(!h.widget.take_browse_requested());
            h.dispatch(&key(Key::Enter, false));
            assert!(h.widget.take_browse_requested());
            h.widget.set_disabled(true);
            assert!(!h.dispatch(&drag(DragPhase::Enter, p, None)).handled);
            assert!(!h.dispatch(&click(p, true)).handled);
            assert!(h.audit().is_empty());
        }
    }
}

#[test]
fn secondary_press_selects_the_context_row_without_dragging() {
    let mut host = HeadlessHost::new(list(), Theme::default_dark(), 364, 300, 1., false);
    let rows = host.layout().children;
    let pos = rows[2].bounds.center();
    host.dispatch(&Event::PointerDown {
        pos,
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(host.widget.selected(), Some(2));
    assert_eq!(host.captured(), None);
    host.dispatch(&click(rows[0].bounds.center(), false));
    assert_eq!(host.widget.take_reordered(), None);
}

/// Keeps the drags and menu choices it receives.
struct Receiver(WidgetId, Vec<Event>);

impl Widget for Receiver {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(300., 200.))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.0, "Receiver", WidgetRole::Control, bounds)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        if !matches!(event, Event::FileDrop { .. } | Event::MenuAction(_)) {
            return EventResponse::IGNORED;
        }
        self.1.push(event.clone());
        EventResponse::HANDLED_REPAINT
    }
}

#[test]
fn files_and_menu_choices_reach_a_window_behind_another_program() {
    // The drag begins in the window of the other program, and so does a click on the tray icon.
    let receiver = Receiver(WidgetId::next(), Vec::new());
    let mut h = HeadlessHost::new(receiver, Theme::default_dark(), 300, 200, 1., false);
    h.dispatch(&Event::FocusLost);
    for phase in [DragPhase::Hover, DragPhase::Drop] {
        let event = Event::FileDrop {
            phase,
            pos: Point::new(20., 20.),
            payload: Some(DropPayload::Files(vec!["/a".into()])),
        };
        assert!(h.dispatch(&event).handled);
    }
    assert!(h.dispatch(&Event::MenuAction("quit".into())).handled);
    assert_eq!(h.widget.1.len(), 3);
    // Keys still belong to the other program.
    assert!(!h.dispatch(&key(Key::Enter, false)).handled);
}
